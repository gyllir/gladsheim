//! Opt-in: one Claude reviewer turn inside a disposable Docker Sandboxes VM.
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

/// An unknown value fails, so a typing error never starts a reviewer without a VM.
pub(super) fn on() -> Result<bool> {
    match env::var_os("GLADSHEIM_SANDBOX") {
        None => Ok(false),
        Some(v) if v == "sbx" => Ok(true),
        Some(_) => bail!("GLADSHEIM_SANDBOX supports only sbx"),
    }
}

pub(super) fn ready(provider: &str) -> Result<()> {
    ensure!(
        provider == "claude",
        "Only Claude reviewers can run in a VM so far. Nothing started, no turn used."
    );
    run(&["ls", "--quiet"].map(OsStr::new), SHORT)
        .context("Docker Sandboxes (sbx) is not ready. Nothing started, no turn used.")?;
    Ok(())
}

fn run(args: &[&OsStr], limit: Duration) -> Result<String> {
    let mut out = tempfile::tempfile()?;
    let mut child = Command::new("sbx")
        .args(args)
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(Stdio::null())
        .spawn()
        .context("sbx is not installed")?;
    let deadline = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("sbx took too long");
        }
        thread::sleep(Duration::from_millis(50));
    };
    ensure!(status.success(), "sbx failed");
    out.rewind()?;
    let mut text = String::new();
    out.take(65536).read_to_string(&mut text)?;
    Ok(text)
}

pub(super) struct Vm {
    name: String,
    path: PathBuf,
}

impl Vm {
    /// Start a VM and prove that its clone holds exactly the assigned commit.
    pub(super) fn create(job: &str, path: &Path, revision: &str) -> Result<Self> {
        // Built first: a failed or slow creation is removed as well.
        // ponytail: a killed engine leaves its VM behind, remove these at startup.
        let vm = Self {
            name: format!("gladsheim-{job}"),
            path: path.to_owned(),
        };
        let mut args = ["create", "--clone", "--skills", "off"]
            .map(OsStr::new)
            .to_vec();
        args.extend(
            [
                "--cpus", "4", "--memory", "6g", "--name", &vm.name, "claude",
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
    pub(super) fn command(&self, job: &str) -> Command {
        let mut c = Command::new("sbx");
        c.args(["exec", "--interactive", "--env"])
            .arg(format!("GLADSHEIM_JOB={job}"))
            .arg("--workdir")
            .arg(&self.path)
            .args([&self.name, "--", "claude"]);
        c
    }
}
impl Drop for Vm {
    fn drop(&mut self) {
        let _ = run(&["rm", "--force", &self.name].map(OsStr::new), SHORT);
    }
}
