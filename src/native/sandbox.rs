//! Chosen per room: every turn runs inside its own disposable Docker Sandboxes VM.
//! The VM works on its own clone. It sees the assigned checkout read-only and
//! holds a placeholder instead of the owner's login.
use super::*;
use std::{ffi::OsStr, io::Read, io::Seek};

pub(super) const RULES: &str = "You work in a disposable virtual machine on your own clone. \
    You may run commands and the project's tests there. The clone is deleted after your answer, \
    so report problems instead of fixing them, and say which commands you ran.";
/// First use also downloads the image.
const CREATE: Duration = Duration::from_secs(180);
const SHORT: Duration = Duration::from_secs(30);

pub(crate) const ERROR: &str =
    "The virtual machine could not be prepared. Check sbx on the engine host. No prompt sent.";
pub(crate) const LOGIN: &str =
    "Sign in to Docker Sandboxes on the engine host, see docs/reviews.md";

pub(crate) fn ready() -> Result<()> {
    run(&["ls", "--quiet"].map(OsStr::new), SHORT)
        .context("Docker Sandboxes (sbx) is not ready on the engine host. Nothing changed.")?;
    Ok(())
}

/// The name includes the location of the home. A restored copy has the same
/// jobs and can run on the same host.
fn name(db: &Connection, job: &str) -> Result<String> {
    use sha2::{Digest, Sha256};
    let home = Path::new(db.path().context("missing database path")?).canonicalize()?;
    let home = format!("{:x}", Sha256::digest(home.as_os_str().as_encoded_bytes()));
    Ok(format!("gladsheim-{job}-{}", &home[..8]))
}

/// Remove VMs a killed engine left behind. Only turns of this home that ran in one
/// are touched, so other engines on this host keep theirs.
pub(crate) fn cleanup(db: &Connection) -> Result<()> {
    let old = db
        .prepare("SELECT DISTINCT job FROM events WHERE kind='vm'")?
        .query_map([], |r| r.get::<_, String>(0))?
        .map(|job| name(db, &job?))
        .collect::<Result<std::collections::HashSet<_>>>()?;
    if !old.is_empty() {
        // sbx can take seconds to answer. New turns have other names and need not wait.
        thread::spawn(move || {
            let left = run(&["ls", "--quiet"].map(OsStr::new), SHORT).unwrap_or_default();
            for vm in left.lines().map(str::trim).filter(|vm| old.contains(*vm)) {
                let _ = run(&["rm", "--force", vm].map(OsStr::new), SHORT);
            }
        });
    }
    Ok(())
}

fn run(args: &[&OsStr], limit: Duration) -> Result<String> {
    output("sbx", args, limit)
}

pub(super) fn output(program: &str, args: &[&OsStr], limit: Duration) -> Result<String> {
    let mut out = tempfile::tempfile()?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("{program} is not installed"))?;
    let deadline = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{program} took too long");
        }
        thread::sleep(Duration::from_millis(50));
    };
    ensure!(status.success(), "{program} failed");
    out.rewind()?;
    let mut text = String::new();
    out.take(65536).read_to_string(&mut text)?;
    Ok(text)
}

pub(super) struct Vm {
    name: String,
    provider: String,
    path: PathBuf,
}

impl Vm {
    /// Start a VM and prove that its clone holds exactly the assigned commit.
    pub(super) fn create(
        db: &Connection,
        job: &str,
        provider: &str,
        size: presets::VmSize,
        path: &Path,
        revision: &str,
    ) -> Result<Self> {
        // Built first: a failed or slow creation is removed as well.
        let vm = Self {
            name: name(db, job)?,
            provider: provider.to_owned(),
            path: path.to_owned(),
        };
        let (cpus, memory) = (size.cpus.to_string(), format!("{}g", size.memory_gb));
        let mut args = ["create", "--clone", "--skills", "off"]
            .map(OsStr::new)
            .to_vec();
        args.extend(
            [
                "--cpus", &cpus, "--memory", &memory, "--name", &vm.name, provider,
            ]
            .map(OsStr::new),
        );
        args.push(path.as_os_str());
        run(&args, CREATE)?;
        let git = |args: &[&str]| {
            let mut all = ["exec", &vm.name, "--", "git", "-C"]
                .map(OsStr::new)
                .to_vec();
            all.push(path.as_os_str());
            all.extend(args.iter().map(OsStr::new));
            run(&all, SHORT)
        };
        ensure!(
            git(&["rev-parse", "HEAD"])?.trim() == revision
                && git(&["status", "--porcelain", "--ignored"])?.is_empty(),
            "The VM holds a different revision"
        );
        Ok(vm)
    }
    /// Set by sbx when it creates the VM, before any agent runs there.
    pub(super) fn codex_subscription(&self) -> bool {
        let args = ["exec", &self.name, "--", "printenv", "SBX_CRED_OPENAI_MODE"];
        run(&args.map(OsStr::new), SHORT).is_ok_and(|mode| mode.trim() == "oauth")
    }
    pub(super) fn command(&self, job: &str) -> Command {
        let mut c = Command::new("sbx");
        c.args(["exec", "--interactive", "--env"])
            .arg(format!("GLADSHEIM_JOB={job}"))
            .arg("--workdir")
            .arg(&self.path)
            .args([&self.name, "--", &self.provider]);
        c
    }
}
impl Drop for Vm {
    fn drop(&mut self) {
        let _ = run(&["rm", "--force", &self.name].map(OsStr::new), SHORT);
    }
}
