//! Offline, full Git rescue. Retiring a dirty tree requires an independent verified copy.
use super::*;
use gladsheim_core::rescue_status;
use rusqlite::params;

#[derive(Subcommand)]
pub enum Operation {
    /// Pick a saved job, preview its changes, restore and open the review.
    Browse { destination: PathBuf },
    /// List checkouts that can be saved: closed reviews and stopped implementations.
    List,
    /// Save all local Git data, including ignored files, in an existing private parent.
    Save { job: String, destination: PathBuf },
    /// Preview the saved state. Approval writes a fresh checkout, leaving the original alone.
    Restore {
        directory: PathBuf,
        sha256: String,
        destination: PathBuf,
        #[arg(long)]
        approve: Option<String>,
    },
    /// Move a closed checkout only if every byte still matches its complete rescue.
    Quarantine {
        directory: PathBuf,
        sha256: String,
        #[arg(long, default_value_t = 90)]
        days: u32,
        #[arg(long)]
        approve: Option<String>,
    },
    /// Delete only an unchanged quarantine after verifying the separate recovery copy again.
    Purge {
        directory: PathBuf,
        sha256: String,
        #[arg(long, default_value_t = 30)]
        days: u32,
        #[arg(long)]
        approve: Option<String>,
    },
}

fn copy(src: &Path, dest: &Path) -> Result<String> {
    ensure!(
        !dest.canonicalize()?.starts_with(src.canonicalize()?),
        "destination inside source"
    );
    let hash = archive_tree(src, Some(dest))?;
    ensure!(
        archive_tree(dest, None)? == hash && archive_tree(src, None)? == hash,
        "copy incomplete or work changed"
    );
    Ok(hash)
}
fn verify(dir: &Path, sha: &str) -> Result<Value> {
    ensure!(
        archive_tree(dir, None)? == sha,
        "incomplete rescue or wrong receipt"
    );
    let meta: Value = serde_json::from_slice(&fs::read(dir.join("review.json"))?)?;
    let tree = dir.join("checkout");
    ensure!(
        meta["version"] == 1
            && meta["digest"] == archive_tree(&tree, None)?
            && meta["git"] == rescue_status(&tree)?,
        "rescue does not match the saved state"
    );
    Ok(meta)
}
fn preview(mut value: Value, approve: Option<String>) -> Result<Option<Value>> {
    let code = rounds::digest(&value)?;
    if let Some(token) = approve {
        ensure!(token == code, "state or destination changed. Preview again");
        Ok(None)
    } else {
        value["approve"] = json!(code);
        Ok(Some(value))
    }
}
/// A checkout that may be saved: a job of a closed review, or a step of an
/// implementation in an end state. A paused or queued one still needs its checkout (H14, D7).
const CANDIDATES: &str = "SELECT j.job AS job,j.review AS review,input_sha AS base,j.path AS path,
        (SELECT max(at) FROM events WHERE review=r.id) AS at,'review' AS kind,r.question AS question
        FROM jobs j JOIN reviews r ON j.review=r.id JOIN job_inputs USING(job)
        WHERE j.path<>'' AND phase IN ('decided','superseded','stopped')
        AND NOT EXISTS(SELECT 1 FROM jobs k WHERE k.path=j.path AND k.review!=j.review)
        UNION ALL
        SELECT s.job,o.review,s.base,s.path,o.changed,'implementation '||o.state,r.question
        FROM work_steps s JOIN work_orders o USING(ticket) JOIN reviews r ON r.id=o.review
        WHERE s.path<>'' AND o.state IN ('cancelled','held','uncertain','accepted','retired','rehearsed')";
fn candidates(db: &Connection) -> Result<Vec<Value>> {
    let mut q = db.prepare(&format!(
        "SELECT job,kind,question,path FROM ({CANDIDATES}) ORDER BY at DESC"
    ))?;
    Ok(q.query_map([], |r| {
        Ok(
            json!({"job":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,
            "question":r.get::<_,String>(2)?,"path":r.get::<_,String>(3)?}),
        )
    })?
    .collect::<rusqlite::Result<_>>()?)
}
fn source(db: &Connection, job: &str) -> Result<(String, String, PathBuf, i64)> {
    db.query_row(
        &format!("SELECT review,base,path,coalesce(at,0) FROM ({CANDIDATES}) WHERE job=?"),
        [job],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                PathBuf::from(r.get::<_, String>(2)?),
                r.get(3)?,
            ))
        },
    )
    .context("expected a job from a closed review or a stopped implementation")
}
/// Rooms from before v0.1.0-beta.2 can have their copies in the temporary directory.
fn in_root(path: &Path, home: &Path) -> bool {
    let old = env::var_os("GLADSHEIM_WORK").is_none().then(env::temp_dir);
    work_dir(home)
        .into_iter()
        .chain(old)
        .filter_map(|root| root.canonicalize().ok())
        .any(|root| path.parent() == Some(&root))
}
fn eligible(path: &Path, home: &Path, original: &Path) -> Result<()> {
    let owned = home.canonicalize()?;
    // Restored checkouts are in the home, and so are those of later checks.
    let restored = original.parent() == Some(&owned);
    ensure!(
        path.canonicalize()? == path
            && ((restored && path.parent() == Some(&owned))
                || path.parent() == Some(&owned.join("implementations"))
                || in_root(path, home))
            && !owned.starts_with(path)
            && path
                .file_name()
                .is_some_and(|s| s.to_string_lossy().starts_with("gladsheim-")),
        "expected the registered checkout under its original work root"
    );
    Ok(())
}
fn retention(db: &Connection, at: i64, days: u32) -> Result<()> {
    let now: i64 = db.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
    ensure!(
        now - at >= 86400 * i64::from(days),
        "retention period has not elapsed"
    );
    Ok(())
}
pub fn run(home: &Path, op: Operation) -> Result<Value> {
    owner()?;
    if let Operation::Restore {
        directory,
        sha256,
        destination,
        approve,
    } = op
    {
        let meta = verify(&directory, &sha256)?;
        let dest = destination.canonicalize()?;
        ensure!(
            !dest.starts_with(directory.canonicalize()?)
                && !dest.starts_with(meta["original"].as_str().context("missing original")?),
            "choose an independent destination"
        );
        if let Some(view) = preview(
            json!({"action":"restore into fresh child","parent":dest,"receipt":sha256,"saved":meta}),
            approve,
        )? {
            return Ok(view);
        }
        let tmp = fresh(&dest)?;
        ensure!(
            meta["digest"] == copy(&directory.join("checkout"), tmp.path())?
                && meta["git"] == rescue_status(tmp.path())?,
            "verify restored files"
        );
        return Ok(
            json!({"directory":tmp.keep(),"review":meta["review"],"open":["gladsheim","room","--review",meta["review"]]}),
        );
    }
    // Listing and saving only read: the copy is checked against the tree before
    // and after, so the engine may keep running. Quarantine and purge need it stopped.
    let guard = match op {
        Operation::Save { .. } | Operation::List => None,
        _ => Some(exclusive(home)?),
    };
    let mut db = open(&home.join("state.sqlite3"))?;
    if guard.is_some() {
        validate(&db)?;
    }
    let tx = db.transaction()?;
    if let Operation::List = op {
        return Ok(
            json!({"checkouts":candidates(&tx)?,"save":"gladsheim rescue save JOB DESTINATION"}),
        );
    }
    if let Operation::Save { job, destination } = op {
        let (review, base, path, _) = source(&tx, &job)?;
        ensure!(
            !tx.prepare(
                "SELECT 1 FROM jobs LEFT JOIN local_workers USING(job)
            WHERE path=?1 AND (state IN ('reserved','queued') OR status!='finished')
            UNION ALL SELECT 1 FROM work_steps WHERE path=?1 AND outcome='running'"
            )?
            .exists([path.to_str()])?,
            "resolve outstanding work on this checkout first"
        );
        let question: String =
            tx.query_row("SELECT question FROM reviews WHERE id=?", [&review], |r| {
                r.get(0)
            })?;
        tx.commit()?;
        eligible(&path, home, &path)?;
        ensure!(
            !destination.canonicalize()?.starts_with(&path),
            "destination inside source"
        );
        let tmp = fresh(&destination)?;
        let tree = tmp.path().join("checkout");
        fs::create_dir(&tree)?;
        let digest = copy(&path, &tree)?;
        let git = rescue_status(&tree)?;
        let meta = json!({"version":1,"saved_at":std::time::SystemTime::now(),"question":question,"job":job,"review":review,"base":base,"original":path,"digest":digest,"git":git});
        let mut file = fs::File::create_new(tmp.path().join("review.json"))?;
        file.write_all(&serde_json::to_vec(&meta)?)?;
        file.sync_all()?;
        let sha = archive_tree(tmp.path(), None)?;
        verify(tmp.path(), &sha)?;
        let directory = tmp.keep();
        let index = home.join("rescues");
        fs::create_dir_all(&index)?;
        ensure!(index.symlink_metadata()?.is_dir(), "invalid rescue index");
        let mut receipt = fs::File::create_new(index.join(&sha))
            .with_context(|| format!("saved {directory:?} at {sha}. Keep receipt separately"))?;
        receipt.write_all(&serde_json::to_vec(&directory)?)?;
        receipt.sync_all()?;
        return Ok(json!({"directory":directory,"sha256":sha,"saved":meta}));
    }
    let (dir, sha, days, approve, purge) = match op {
        Operation::Quarantine {
            directory,
            sha256,
            days,
            approve,
        } => (directory, sha256, days, approve, false),
        Operation::Purge {
            directory,
            sha256,
            days,
            approve,
        } => (directory, sha256, days, approve, true),
        _ => unreachable!(),
    };
    let meta = verify(&dir, &sha)?;
    let job = meta["job"].as_str().context("missing job")?;
    let record = home.join(format!("quarantine-{sha}.json"));
    let (path, at) = if purge {
        ensure!(record.symlink_metadata()?.is_file(), "unknown quarantine");
        let (name, at): (PathBuf, i64) = serde_json::from_slice(&fs::read(&record)?)?;
        ensure!(
            name.file_name().is_some_and(|s| s == "checkout") && name.canonicalize()? == name,
            "wrong quarantine"
        );
        let parent = name.parent().context("missing quarantine")?;
        eligible(
            parent,
            home,
            Path::new(meta["original"].as_str().context("missing original")?),
        )?;
        ensure!(
            !dir.canonicalize()?.starts_with(parent)
                && !paths(&tx)?.iter().any(|p| Path::new(p).starts_with(parent)),
            "quarantine in use"
        );
        (name, at)
    } else {
        let (review, base, path, at) = source(&tx, job)?;
        eligible(&path, home, &path)?;
        ensure!(
            meta["review"] == review
                && meta["base"] == base
                && meta["original"] == json!(path)
                && !dir.canonicalize()?.starts_with(&path),
            "wrong rescue"
        );
        ensure!(
            !needed_by_assignment(&tx, path.to_str().context("invalid checkout")?, false)?,
            "An unfinished assignment still needs this checkout"
        );
        (path, at)
    };
    retention(&tx, at, days)?;
    ensure!(
        meta["digest"] == archive_tree(&path, None)?,
        "unsaved changes. Keep this tree and save it again"
    );
    let action = if purge {
        "delete quarantine"
    } else {
        "move to quarantine"
    };
    if let Some(view) = preview(
        json!({"action":action,"target":path,"saved":meta,"days":days,"retained":dir.canonicalize()?,"receipt":sha}),
        approve,
    )? {
        return Ok(view);
    }
    verify(&dir, &sha)?;
    if purge {
        ensure!(meta["digest"] == archive_tree(&path, None)?, "tree changed");
        fs::remove_dir_all(&path)?;
        fs::remove_file(record)?;
        let _ = fs::remove_dir(path.parent().unwrap());
        return Ok(json!({"deleted":path,"retained":dir}));
    }
    // A previous attempt may have saved its receipt before the move failed.
    if record.try_exists()? {
        ensure!(
            record.symlink_metadata()?.is_file(),
            "invalid quarantine receipt"
        );
        let (old, _): (PathBuf, i64) = serde_json::from_slice(&fs::read(&record)?)?;
        ensure!(!old.try_exists()?, "quarantine already exists");
    }
    let dest = fresh(path.parent().context("missing work root")?)?
        .keep()
        .join("checkout");
    let at: i64 = tx.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
    let mut file = tempfile::NamedTempFile::new_in(home)?;
    serde_json::to_writer(&mut file, &(&dest, at))?;
    file.as_file().sync_all()?;
    file.persist(&record)?;
    let shown = path.to_str().context("invalid checkout")?;
    for table in ["jobs", "work_steps"] {
        tx.execute(
            &format!("UPDATE {table} SET path='' WHERE path=?"),
            params![shown],
        )?;
    }
    // Every reference moves together, so a later backup finds no stale writer record (H14).
    tx.execute(
        "UPDATE work_orders SET result=json_set(json_remove(result,'$.checkout'),'$.quarantine',?) \
         WHERE json_extract(result,'$.checkout')=?",
        params![dest.to_str().context("invalid quarantine")?, shown],
    )?;
    let hash = meta["digest"].as_str().context("missing digest")?;
    quarantine(home, tx, &[(path, dest.clone(), hash.into())])?;
    Ok(json!({"quarantine":dest,"retained":dir}))
}

pub fn browse(home: &Path, destination: &Path) -> Result<()> {
    owner()?;
    let mut list = Vec::new();
    for entry in fs::read_dir(home.join("rescues")).context("no rescue receipts in this home")? {
        let entry = entry?;
        let sha = entry.file_name().to_string_lossy().to_string();
        ensure!(
            entry.file_type()?.is_file()
                && sha.len() == 64
                && sha.bytes().all(|c| c.is_ascii_hexdigit()),
            "invalid rescue receipt"
        );
        let dir: PathBuf = serde_json::from_slice(&fs::read(entry.path())?)?;
        list.push((entry.metadata()?.modified()?, dir, sha));
    }
    list.sort_by(|a, b| b.cmp(a));
    for (i, (_, dir, sha)) in list.iter().enumerate() {
        match verify(dir, sha) {
            Ok(meta) => println!(
                "{}  {}  {}  {:?}",
                i + 1,
                meta["question"],
                meta["git"]["head"],
                dir
            ),
            Err(_) => println!("{}  Unavailable or incomplete  {:?}", i + 1, dir),
        }
    }
    ensure!(!list.is_empty(), "no saved jobs");
    println!("Choose a saved job by number, or Enter to cancel");
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    if input.trim().is_empty() {
        return Ok(());
    }
    let (_, dir, sha) = list
        .get(
            input
                .trim()
                .parse::<usize>()?
                .checked_sub(1)
                .context("invalid selection")?,
        )
        .context("unknown job")?;
    let restore = |approve| {
        run(
            home,
            Operation::Restore {
                directory: dir.clone(),
                sha256: sha.clone(),
                destination: destination.to_owned(),
                approve,
            },
        )
    };
    let view = restore(None)?;
    let saved = &view["saved"];
    println!(
        "{} · saved commit {} · destination {} (new child)",
        saved["question"], saved["git"]["head"], view["parent"]
    );
    for line in saved["git"]["changes"]
        .as_array()
        .context("missing status")?
    {
        println!("{line}");
    }
    println!("Restore and open this review? [y/N]");
    input.clear();
    io::stdin().read_line(&mut input)?;
    if !input.trim().eq_ignore_ascii_case("y") {
        return Ok(());
    }
    let result = restore(Some(
        view["approve"]
            .as_str()
            .context("invalid preview")?
            .to_owned(),
    ))?;
    println!("Restored to {}", result["directory"]);
    up(home, false)?;
    ui::watch(
        home,
        None,
        true,
        Some(
            result["review"]
                .as_str()
                .context("invalid review")?
                .to_owned(),
        ),
    )?;
    println!("Restored to {}", result["directory"]);
    Ok(())
}
