//! Keep a finished native reply until its delivery commits. The file is
//! independent of SQLite so a busy writer cannot prevent saving the text.
use super::*;
use std::{fs, io::Write};

pub const MAX_BYTES: usize = 65536;

pub struct Answer {
    path: PathBuf,
    room: String,
    job: String,
}

pub(super) fn waiting(db: &Connection, room: &str, job: &str) -> Result<bool> {
    Ok(db
        .prepare(
            "SELECT 1 FROM jobs j JOIN reviews ON j.review=id
         JOIN deliveries d USING(job) JOIN native_runs USING(job)
         WHERE j.job=? AND j.review=? AND j.state='reserved' AND d.state='started'
         AND deadline>unixepoch() AND phase IN ('open','blind')",
        )?
        .exists(params![job, room])?)
}

impl Answer {
    pub fn report(&self, error: &anyhow::Error) {
        eprintln!("Answer kept in {}: {error}", self.path.display());
    }

    pub fn store(home: &Path, room: &str, job: &str, text: &str) -> Result<Self> {
        valid(text)?;
        let room = Uuid::parse_str(room)?.to_string();
        let job = Uuid::parse_str(job)?.to_string();
        let path = home.join(format!("answer-{room}-{job}.txt"));
        let mut file = tempfile::NamedTempFile::new_in(home)?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist_noclobber(&path)?;
        #[cfg(unix)]
        fs::File::open(home)?.sync_all()?;
        Ok(Self { path, room, job })
    }

    /// `ended`: the client and its session are already cleaned up, so the seat is free.
    pub fn book(&self, db: &mut Connection, ended: bool) -> Result<Option<Value>> {
        let attempt = |db: &mut Connection| -> Result<Option<Value>> {
            if !waiting(db, &self.room, &self.job)? {
                return Ok(None);
            }
            let text = fs::read_to_string(&self.path)?;
            // The worker still owns the client until cleanup. On restart
            // delivery recovery finishes workers with a recorded answer.
            let answer = Action::Answer {
                job: self.job.clone(),
                text,
            };
            let caller = if ended {
                Caller::Worker
            } else {
                Caller::WorkerWithCleanup
            };
            apply_room(db, answer, caller, None, None).map(Some)
        };
        let mut result = attempt(db);
        for _ in 0..10 {
            if !result
                .as_ref()
                .is_err_and(|e| e.downcast_ref().is_some_and(locked))
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            result = attempt(db);
        }
        // Stop or withdrawal can win between the read and the write lock.
        if result.is_err() && !waiting(db, &self.room, &self.job)? {
            result = Ok(None);
        }
        let reply = result?;
        // Keep the text while the owner still has to settle this delivery. After a
        // restart past the deadline the turn is still reserved until recovery runs.
        if reply.is_none()
            && db
                .prepare("SELECT 1 FROM jobs WHERE job=? AND state IN ('reserved','uncertain')")?
                .exists([&self.job])?
        {
            return Ok(None);
        }
        // An interruption can have booked and removed it already.
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(reply),
        }
    }
}

pub fn locked(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

fn stored(home: &Path) -> Result<Vec<Answer>> {
    let mut answers = Vec::new();
    for entry in fs::read_dir(home)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some((room, job)) = name
            .to_str()
            .and_then(|s| s.strip_prefix("answer-"))
            .and_then(|s| s.strip_suffix(".txt"))
            .and_then(|s| s.split_at_checked(36))
        else {
            continue;
        };
        let Some(job) = job.strip_prefix('-') else {
            continue;
        };
        if Uuid::parse_str(room).is_ok()
            && Uuid::parse_str(job).is_ok()
            && entry.file_type()?.is_file()
        {
            answers.push(Answer {
                path: entry.path(),
                room: room.to_owned(),
                job: job.to_owned(),
            });
        }
    }
    Ok(answers)
}

/// Book what has already arrived before the owner ends the open turns of this room.
/// Its client may still be saving the session.
pub(super) fn settle(db: &mut Connection, room: &str) {
    let home = db.path().and_then(|p| Path::new(p).parent());
    let Some(Ok(answers)) = home.map(stored) else {
        return;
    };
    for answer in answers.iter().filter(|a| a.room == room) {
        if let Err(error) = answer.book(db, false) {
            answer.report(&error);
        }
    }
}

/// Run under the engine lock before delivery recovery marks interrupted jobs uncertain.
pub fn recover(home: &Path, db: &mut Connection) -> Result<()> {
    for answer in stored(home)? {
        // One answer that cannot be booked must not keep the engine from starting.
        if let Err(error) = answer.book(db, true) {
            answer.report(&error);
        }
    }
    Ok(())
}

pub fn remove(home: &Path, room: &str) -> Result<()> {
    for answer in stored(home)? {
        if answer.room == room {
            fs::remove_file(answer.path)?;
        }
    }
    Ok(())
}
