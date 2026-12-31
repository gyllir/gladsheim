//! Offline maintenance in a trusted, quiescent home. Never merge into a live tree.
use super::*;
pub mod rescue;
pub mod retention;
use gladsheim_core::snapshot::archive_tree;
use rusqlite::{Connection, OptionalExtension};

fn owner() -> Result<()> {
    ensure!(
        env::var_os("GLADSHEIM_JOB").is_none(),
        "requires owner context"
    );
    Ok(())
}
fn exclusive(home: &Path) -> Result<fs::File> {
    owner()?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(home.join("engine.lock"))?;
    lock.try_lock().context("stop the engine first")?;
    recover_moves(home)?;
    Ok(lock)
}
/// Where working copies go: `GLADSHEIM_WORK`, else a folder in the private home.
pub fn work_dir(home: &Path) -> Result<PathBuf> {
    Ok(match env::var_os("GLADSHEIM_WORK") {
        Some(path) => std::path::absolute(path)?,
        None => home.join("work"),
    })
}
fn fresh(parent: &Path) -> Result<tempfile::TempDir> {
    let mut b = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        b.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(b.prefix("gladsheim-").tempdir_in(parent.canonicalize()?)?)
}
fn paths(db: &Connection) -> Result<Vec<String>> {
    let mut q = db.prepare("SELECT DISTINCT path FROM jobs WHERE path<>'' ORDER BY path")?;
    Ok(q.query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
fn steps(db: &Connection) -> Result<Vec<String>> {
    // Pre-implementation homes never had assignment checkouts.
    if !db
        .prepare("SELECT 1 FROM sqlite_schema WHERE name='work_steps' AND type='table'")?
        .exists([])?
    {
        return Ok(vec![]);
    }
    ensure!(!db.prepare("SELECT 1 FROM work_steps WHERE outcome='running' UNION ALL SELECT 1 FROM work_orders WHERE state='running'")?.exists([])?,
        "stop assignment workers and inspect their receipts first");
    ensure!(!db.prepare("SELECT 1 FROM work_orders w WHERE json_extract(result,'$.checkout') IS NOT NULL AND NOT EXISTS (SELECT 1 FROM work_steps s WHERE s.ticket=w.ticket AND s.role='writer' AND s.path=json_extract(w.result,'$.checkout'))")?.exists([])?,
        "missing writer checkout record");
    let mut q = db.prepare("SELECT DISTINCT path FROM work_steps WHERE path<>'' ORDER BY path")?;
    Ok(q.query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
fn validate(db: &Connection) -> Result<()> {
    let status: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    ensure!(
        status == "ok" && !db.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "database failed validation"
    );
    if let Some((room,job)) = db.query_row(
        "SELECT review,job FROM jobs JOIN reviews ON review=id WHERE state='uncertain' AND phase IN ('open','blind') LIMIT 1",
        [], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()? {
        bail!("Room {room} has an uncertain turn. Check gladsheim recover {job}. If no answer arrived, use gladsheim pass {job} after the client ends.");
    }
    ensure!(!db.prepare("SELECT 1 FROM jobs WHERE state IN ('reserved','queued') UNION ALL SELECT 1 FROM local_workers WHERE status!='finished'")?.exists([])?,"resolve outstanding work first");
    Ok(())
}
pub fn backup(home: &Path, parent: &Path) -> Result<Value> {
    let _guard = exclusive(home)?;
    let path = home.join("state.sqlite3");
    ensure!(
        path.symlink_metadata()
            .with_context(|| format!("No Gladsheim data in {}", home.display()))?
            .is_file(),
        "expected local database"
    );
    let db = Connection::open(&path)?;
    validate(&db)?;
    let busy: i64 = db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    ensure!(busy == 0, "database busy");
    let mut missing = vec![];
    let mut dirs = vec![];
    for dir in paths(&db)? {
        match Path::new(&dir).symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut rooms = db.prepare(
                    "SELECT DISTINCT review,phase FROM jobs JOIN reviews ON review=id WHERE path=?",
                )?;
                let mut rows = rooms.query([&dir])?;
                while let Some(row) = rows.next()? {
                    let room: String = row.get(0)?;
                    ensure!(
                        matches!(
                            row.get::<_, String>(1)?.as_str(),
                            "decided" | "superseded" | "stopped"
                        ),
                        "Room {room} is missing working copy {dir}"
                    );
                    missing.push(json!({"room":room,"path":dir}));
                }
            }
            result => {
                result?;
                dirs.push(dir);
            }
        }
    }
    let implementations = steps(&db)?;
    let tmp = fresh(parent)?;
    for item in fs::read_dir(home)? {
        let item = item?;
        let filename = item.file_name();
        let name = filename.to_string_lossy();
        if name == "state.sqlite3"
            || name == "config.toml"
            || name == "retention.toml"
            || (name.starts_with("project-") && name.ends_with(".toml"))
        {
            ensure!(item.file_type()?.is_file(), "expected regular state files");
            fs::copy(item.path(), tmp.path().join(filename))?;
        }
    }
    if !missing.is_empty() {
        // Detach only in the copy so restore uses the same workspace numbers.
        let copy = Connection::open(tmp.path().join("state.sqlite3"))?;
        for entry in &missing {
            copy.execute(
                "UPDATE jobs SET path='' WHERE path=?",
                [entry["path"].as_str()],
            )?;
        }
    }
    // Only session history belongs in the backup. A crashed client can
    // leave credentials, temporary files and links beside it.
    for dir in native::codex::homes(home)? {
        let sessions = dir.join("sessions");
        if sessions.try_exists()? {
            let dest = tmp.path().join(sessions.strip_prefix(home)?);
            fs::create_dir_all(&dest)?;
            let digest = archive_tree(&sessions, Some(&dest))?;
            ensure!(
                archive_tree(&dest, None)? == digest,
                "Codex session copy mismatch"
            );
        }
    }
    for (n, dir) in dirs.iter().enumerate() {
        let dest = tmp.path().join(format!("workspace-{n}"));
        fs::create_dir(&dest)?;
        let digest = archive_tree(Path::new(dir), Some(&dest)).with_context(|| {
            let job = db
                .query_row(
                    "SELECT review || ' job ' || job FROM jobs WHERE path=? LIMIT 1",
                    [dir],
                    |r| r.get::<_, String>(0),
                )
                .unwrap_or_default();
            format!("Cannot back up room {job} at {dir}")
        })?;
        ensure!(archive_tree(&dest, None)? == digest, "copy mismatch");
    }
    for (n, dir) in implementations.iter().enumerate() {
        let path = Path::new(dir);
        ensure!(
            path.parent() == Some(home.canonicalize()?.join("implementations").as_path())
                && path.canonicalize()? == path,
            "misplaced implementation checkout"
        );
        let dest = tmp.path().join(format!("implementation-{n}"));
        fs::create_dir(&dest)?;
        let digest = archive_tree(path, Some(&dest))?;
        ensure!(
            archive_tree(&dest, None)? == digest,
            "assignment copy mismatch"
        );
    }
    let digest = archive_tree(tmp.path(), None)?;
    Ok(
        json!({"directory":tmp.keep(),"sha256":digest,"missing":missing,"workspaces":dirs.len(),"implementations":implementations.len()}),
    )
}
pub fn restore(source: &Path, receipt: &str, parent: &Path) -> Result<Value> {
    owner()?;
    ensure!(
        archive_tree(source, None)? == receipt,
        "backup receipt mismatch"
    );
    let tmp = fresh(parent)?;
    ensure!(
        archive_tree(source, Some(tmp.path()))? == receipt
            && archive_tree(tmp.path(), None)? == receipt,
        "backup changed"
    );
    native::codex::cleanup(tmp.path())?;
    let path = tmp.path().join("state.sqlite3");
    ensure!(path.is_file(), "missing database");
    let mut db = open(&path)?;
    validate(&db)?;
    let tx = db.transaction()?;
    let dirs = paths(&tx)?;
    for (n, old) in dirs.iter().enumerate() {
        let stored = tmp.path().join(format!("workspace-{n}"));
        ensure!(stored.join(".git").is_dir(), "missing checkout");
        let dest = tmp.path().join(format!("gladsheim-workspace-{n}"));
        fs::rename(stored, &dest)?;
        tx.execute(
            "UPDATE jobs SET path=? WHERE path=?",
            rusqlite::params![dest.to_str().context("invalid destination")?, old],
        )?;
    }
    let implementations = steps(&tx)?;
    let base = tmp.path().join("implementations");
    if !implementations.is_empty() {
        fs::create_dir(&base)?;
    }
    for (n, old) in implementations.iter().enumerate() {
        let stored = tmp.path().join(format!("implementation-{n}"));
        ensure!(stored.join(".git").is_dir(), "missing assignment checkout");
        let dest = base.join(format!("gladsheim-restored-{n}"));
        fs::rename(stored, &dest)?;
        let args = rusqlite::params![dest.to_str().context("invalid destination")?, old];
        tx.execute("UPDATE work_steps SET path=?1 WHERE path=?2", args)?;
        tx.execute("UPDATE work_orders SET result=json_set(result,'$.checkout',?1) WHERE json_extract(result,'$.checkout')=?2",args)?;
    }
    tx.execute("DELETE FROM continuations", [])?;
    let paused=tx.execute("UPDATE work_orders SET state='paused',result=json_set(result,'$.message','Restored. Compare external receipts and reinstall owner policy before resuming.') WHERE state='queued'",[])?;
    let held = tx.execute(
        "UPDATE chat_dispatch SET status='held' WHERE status='queued'",
        [],
    )? + tx.execute(
        "UPDATE work_dispatch SET status='held' WHERE status='queued'",
        [],
    )?;
    let grants = tx.execute("DELETE FROM note_grants", [])?;
    tx.execute("DELETE FROM note_sessions", [])?;
    tx.execute("UPDATE sources SET entry=json_remove(entry,'$.work')", [])?;
    tx.execute("UPDATE queued SET dropped=1", [])?;
    gladsheim_core::clear_sessions(&tx)?;
    tx.execute(
        "UPDATE reviews SET paused=1 WHERE phase IN ('open','blind')",
        [],
    )?;
    tx.commit()?;
    drop(db);
    Ok(
        json!({"home":tmp.keep(),"workspaces":dirs.len(),"active_rooms":"paused","implementations":implementations.len(),"assignments_paused":paused,"chat_held":held,"note_grants_removed":grants}),
    )
}

// Only the engine lock holder may recover. SQLite tells us whether the
// detachment committed, even after a crash between commit and journal removal.
pub fn recover_moves(home: &Path) -> Result<()> {
    let journal = home.join("pending-moves.json");
    if !journal.try_exists()? {
        return Ok(());
    }
    let moves: Vec<(PathBuf, PathBuf, String)> = serde_json::from_slice(&fs::read(&journal)?)?;
    let db = Connection::open_with_flags(
        home.join("state.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )?;
    let mut registered = db.prepare(
        "SELECT 1 FROM jobs WHERE path=?1 UNION ALL SELECT 1 FROM work_steps WHERE path=?1",
    )?;
    for (from, to, _) in moves {
        if !registered.exists([from.to_str().context("invalid checkout")?])? {
            continue;
        }
        match (from.try_exists()?, to.try_exists()?) {
            (true, false) => (),
            (false, true) => fs::rename(&to, &from)
                .context("Cannot return working copy. Inspect pending-moves.json")?,
            _ => bail!("Expected one working copy. Inspect pending-moves.json"),
        }
    }
    fs::remove_file(journal)?;
    Ok(())
}

fn quarantine(
    home: &Path,
    tx: rusqlite::Transaction<'_>,
    moves: &[(PathBuf, PathBuf, String)],
) -> Result<()> {
    let journal = home.join("pending-moves.json");
    let mut tmp = tempfile::NamedTempFile::new_in(home)?;
    serde_json::to_writer(&mut tmp, moves)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(&journal)?;
    #[cfg(unix)]
    fs::File::open(home)?.sync_all()?;
    let result = (|| -> Result<()> {
        for (from, to, hash) in moves {
            ensure!(archive_tree(from, None)? == *hash, "changed working copy");
            fs::rename(from, to).with_context(|| format!("check quarantine {}", to.display()))?;
        }
        tx.commit()?;
        Ok(())
    })();
    if result.is_err() {
        recover_moves(home)?;
    } else {
        fs::remove_file(journal)?;
    }
    result
}

// Keep the copy an assignment would start from: the first clean one, as in
// work::working_copy. A single quarantine may take it if another clean one stays.
fn needed_by_assignment(db: &Connection, path: &str, batch: bool) -> Result<bool> {
    if db
        .prepare(
            "SELECT 1 FROM work_orders WHERE state='held'
         AND (result->>'awaiting_answer'=1 OR result->>'limit_job' IS NOT NULL)
         AND result->>'checkout'=?",
        )?
        .exists([path])?
    {
        return Ok(true);
    }
    let mut waiting = db.prepare(
        "SELECT w.review,w.plan->>'base' FROM work_orders w WHERE w.state IN ('queued','paused','running')
         AND w.result->>'started'=0 AND EXISTS(SELECT 1 FROM jobs j JOIN job_inputs USING(job)
            WHERE j.review=w.review AND input_sha=w.plan->>'base' AND j.path=?)",
    )?;
    let mut rows = waiting.query([path])?;
    while let Some(row) = rows.next()? {
        let (room, base): (String, String) = (row.get(0)?, row.get(1)?);
        let copies = db
            .prepare(
                "SELECT j.path FROM jobs j JOIN job_inputs USING(job)
                 WHERE j.review=?1 AND input_sha=?2 AND j.path<>'' GROUP BY j.path
                 ORDER BY CASE WHEN ?4 THEN 0 ELSE j.path=?3 END,min(j.rowid)",
            )?
            .query_map(rusqlite::params![room, base, path, batch], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        let clean = |p: &&String| gladsheim_core::verify_checkout(Path::new(p), &base).is_ok();
        let used = copies.iter().find(clean).or(copies.first());
        if used.is_some_and(|p| p == path) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn retire(home: &Path, days: u32, approve: Option<String>) -> Result<Value> {
    let _guard = exclusive(home)?;
    let root = work_dir(home)?.canonicalize()?;
    let mut db = open(&home.join("state.sqlite3"))?;
    validate(&db)?;
    let tx = db.transaction()?;
    let candidates = tx
        .prepare(
            "SELECT DISTINCT path,input_sha FROM jobs j JOIN job_inputs USING(job) JOIN reviews r ON j.review=r.id
        WHERE path<>'' AND phase IN ('decided','superseded','stopped')
        AND (SELECT max(at) FROM events WHERE review=r.id)<=unixepoch()-?1
        AND NOT EXISTS(SELECT 1 FROM jobs k WHERE k.path=j.path AND k.review!=j.review)
        ORDER BY path",
        )?
        .query_map([i64::from(days) * 86400], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut eligible = vec![];
    let mut skipped = 0;
    for (name, rev) in candidates {
        let path = Path::new(&name);
        if needed_by_assignment(&tx, &name, true)?
            || path.parent() != Some(root.as_path())
            || !path
                .file_name()
                .is_some_and(|s| s.to_string_lossy().starts_with("gladsheim-"))
            || home.canonicalize()?.starts_with(path)
            || path.canonicalize().ok().as_deref() != Some(path)
            || gladsheim_core::verify_checkout(path, &rev).is_err()
        {
            skipped += 1;
            continue;
        }
        match archive_tree(path, None) {
            Ok(hash) => eligible.push((name, hash)),
            Err(_) => skipped += 1,
        }
    }
    let digest = rounds::digest(&json!([home, days, eligible]))?;
    let Some(token) = approve else {
        return Ok(json!({"eligible":eligible,"skipped":skipped,"approve":digest}));
    };
    ensure!(
        token == digest && !eligible.is_empty(),
        "no matching workspaces. Preview again"
    );
    // Keep an ordinary directory: a failed transaction must never drop moved data.
    let directory = fresh(&root)?.keep();
    let mut moves = Vec::new();
    for (name, hash) in &eligible {
        let path = Path::new(name);
        let dest = directory.join(path.file_name().context("missing filename")?);
        tx.execute("UPDATE jobs SET path='' WHERE path=?", [name])?;
        moves.push((path.to_owned(), dest, hash.clone()));
    }
    quarantine(home, tx, &moves)?;
    Ok(json!({"quarantine":directory,"moved":eligible.len(),"skipped":skipped}))
}
