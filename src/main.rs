#![forbid(unsafe_code)]
use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use gladsheim_core::{Action, apply, continuation, open};
use interprocess::local_socket::{ListenerOptions, Name, Stream, prelude::*};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, BufRead, BufReader, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
mod channel;
mod clients;
mod decide;
mod delegate;
mod implementation;
mod import;
mod knowledge;
mod native;
mod offer;
mod presets;
mod provider_limits;
mod rounds;
mod second;
mod send;
mod settings;
mod storage;
mod tally;
mod ui;
/// Release and source state of this build, see build.rs.
const BUILD: &str = concat!(env!("CARGO_PKG_VERSION"), " ", env!("GLADSHEIM_BUILD"));
/// The build of the engine that answered last; empty for one that does not say.
static ENGINE_BUILD: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

#[derive(Parser)]
#[command(
    version = BUILD,
    about = "Review and discuss with your local AI clients",
    before_help = "First time? Run gladsheim room --enable-native, then press o for one question and F7 to check client logins. Use gladsheim room for manual operation.",
    after_help = "See README.md for the guide. Start with docs/rooms.md or docs/second-opinion.md."
)]
struct Args {
    #[arg(long, global = true)]
    json: bool,
    /// Quote a public GitHub issue or pull request in new or second. Repeat for more sources.
    #[arg(long, global = true, hide = true, value_name = "URL")]
    issue: Vec<String>,
    /// Mask known secrets in channel history, ADRs and exports.
    #[arg(long)]
    channel_report: bool,
    /// Print just the review UUID (new, revise) or job UUID (prompt).
    #[arg(long, global = true)]
    id_only: bool,
    /// Retry-safe message identifier. Reuse it only for identical input.
    #[arg(long)]
    send_id: Option<String>,
    #[arg(long, hide = true, requires = "send_id")]
    channel_origin: Option<String>,
    #[arg(long, hide = true, requires = "channel_origin")]
    confirm_review: bool,
    /// Native profile, once per recipient, in seat order.
    #[arg(long, requires = "send_id")]
    profile: Vec<String>,
    /// Send a follow-up to the recipients this room was opened with. With `voice`
    /// only one of them may be the --client.
    #[arg(long, conflicts_with = "profile")]
    room_profiles: bool,
    /// Where the recipients of a new room came from, as JSON (source, project, advice).
    #[arg(long, hide = true, requires = "send_id")]
    launch: Option<gladsheim_core::launch::Label>,
    /// Ask one profile for a clarifying question or a plan (order, roles, guiding
    /// question) for this draft. The goal may be empty. Starts a separate one-turn chat.
    #[arg(long, requires="send_id", conflicts_with_all=["group_version","forseti"])]
    advice_goal: Option<String>,
    /// Participants the plan is for (1 to 8, default 2).
    #[arg(long, requires = "advice_goal")]
    advice_seats: Option<usize>,
    /// Forseti's clarifying question and your answer. The next reply is the plan.
    #[arg(long, requires = "advice_goal", num_args = 2, allow_hyphen_values = true, value_names = ["QUESTION", "ANSWER"])]
    clarified: Vec<String>,
    /// Ask one participant to summarize the shared thread and propose a next step.
    #[arg(long, requires = "send_id", conflicts_with = "group_version")]
    forseti: bool,
    /// Ask one participant for the next decision step, or answer the open one.
    #[arg(long, value_enum, requires = "send_id", conflicts_with_all = ["group_version", "forseti"])]
    step: Option<decide::Mode>,
    /// Use a saved group snapshot in a new chat or independent Git review.
    #[arg(long, requires = "send_id")]
    group_version: Option<String>,
    /// Built-in role per participant for a new chat, in seat order (for example from Forseti's advice).
    /// Security checks access. Documentation checks the README, help and examples.
    #[arg(long, requires = "send_id", conflicts_with_all = ["group_version", "advice_goal"])]
    role: Vec<String>,
    /// Seat of the saved group whose model is replaced for this one start only (role stays).
    #[arg(long, requires = "group_version")]
    group_swap: Vec<String>,
    /// NAME=SHA256 of a previewed guide: refuse to send if its rules changed since.
    #[arg(long, requires = "send_id")]
    guide: Option<String>,
    #[command(subcommand)]
    command: Cmd,
}
#[derive(Subcommand)]
enum Cmd {
    #[command(hide = true)]
    RoomKeys,
    /// List questions, objections, proposals and repeated statements.
    Highlights { id: String },
    #[command(hide = true)]
    ChangeGroup {
        id: String,
        #[arg(long)]
        thread: String,
        #[arg(long)]
        approve: Option<String>,
        name: String,
    },
    /// Compare a named peer's protocol and schema before changing either home.
    Compatibility {
        /// An SSH host to ask directly, or NAME=PROTOCOL/SCHEMA / NAME=legacy
        /// for a device that cannot be reached.
        #[arg(long)]
        peer: Vec<String>,
    },
    /// Check local prerequisites and probe the Codex sandbox. No login or model call.
    Doctor {
        /// Check both owner logins and model lists. No inference.
        #[arg(long)]
        clients: bool,
        /// Include private local paths. Omit when sharing diagnostics.
        #[arg(long)]
        paths: bool,
    },
    /// Save a full checkout, restore a fresh copy or retire verified work offline.
    Rescue {
        #[command(subcommand)]
        operation: storage::rescue::Operation,
    },
    /// Inventory a room, job or assignment and preview local retention while stopped.
    Retention(storage::retention::Request),
    /// Move clean, closed checkouts into private quarantine after preview.
    Retire {
        #[arg(long, default_value_t = 90)]
        days: u32,
        #[arg(long)]
        approve: Option<String>,
    },
    /// Back up a stopped home and its quiescent workspaces.
    Backup { destination: PathBuf },
    /// Verify and restore an offline backup into a new private home.
    RestoreHome {
        directory: PathBuf,
        sha256: String,
        destination: PathBuf,
    },
    /// Preview a single Claude, Codex or Atuin excerpt for a manual topic.
    Import(import::Selection),
    /// Exchange individually selected Markdown notes.
    Knowledge {
        #[command(subcommand)]
        operation: knowledge::Operation,
    },
    /// Preview up to ten ordered rounds. Repeat with --approve HASH to run once.
    Rounds(rounds::Plan),
    /// Detect signed-in native clients and select profiles for this home.
    Setup,
    /// Edit profiles, effort, roles, templates and guides in VISUAL or EDITOR.
    Configure {
        #[arg(long)]
        project: bool,
        /// Archive the full project override and return to home defaults.
        #[arg(long, requires = "project")]
        reset: bool,
        /// Adopt this private Mattermost room's existing pair and limits.
        #[arg(long, conflicts_with = "project")]
        import_room: Option<PathBuf>,
    },
    /// What a plain sentence asks for: an assignment, help, sources, links. Local, no engine or model.
    #[command(hide = true)]
    Intent { text: String },
    /// Read Forseti's recorded reply: a plan, a clarifying question or a summary.
    /// An answer previews the next step or closes the open step on stop.
    Forseti {
        id: String,
        /// A moderation turn other than the latest one.
        #[arg(long)]
        job: Option<String>,
        /// Show what this answer to the open decision step would lead to.
        #[arg(long, conflicts_with = "job")]
        answer: Option<String>,
    },
    /// Open the conversation Forseti planned in an advice thread, or the same
    /// thought with your own built-in roles in seat order.
    #[command(hide = true)]
    FollowPlan { id: String, role: Vec<String> },
    /// Answer Forseti's one clarifying question. The next reply is the plan.
    #[command(hide = true)]
    AnswerForseti { id: String, answer: String },
    /// Manage Git sources: add from a remote, update, pin, unpin, remove. No model starts.
    Source {
        #[command(subcommand)]
        op: gladsheim_core::sources::Op,
    },
    /// After `work accept`: take the accepted commit into a new branch of your
    /// own checkout, or prepare its push. Nothing is merged or pushed.
    Adopt {
        #[command(subcommand)]
        op: gladsheim_core::adopt::Op,
    },
    /// Preview or acquire one immutable public GitHub snapshot. No model starts.
    GithubSnapshot {
        source: String,
        #[arg(long)]
        repo: PathBuf,
        #[arg(long)]
        revision: String,
        #[arg(long)]
        reserve_mib: u64,
        #[arg(long)]
        approve: Option<String>,
    },
    /// Ask another agent for a second opinion while your session keeps working.
    /// The preview warns about likely secrets. Only the supplied diff is checked in history.
    /// Shows a preview first. Repeat with --approve to send and wait for the answer.
    #[command(
        after_help = "Use --issue URL to quote a public GitHub issue or pull request in a new room. Repeat the URLs with --approve CODE."
    )]
    Second(second::Request),
    /// Propose a project for a conversation and check its approval. No model starts.
    #[command(hide = true)]
    Offer {
        #[command(subcommand)]
        op: offer::Op,
    },
    /// Show configured profiles and limits for new conversations, without starting a model.
    Defaults {
        #[arg(long, conflicts_with = "repo")]
        global: bool,
        #[arg(long)]
        repo: Option<PathBuf>,
        /// Recipients and limits for these seats only, refused if incomplete.
        /// Empty for the limits alone.
        #[arg(long, conflicts_with = "reset")]
        seats: Option<String>,
        /// With --seats: a source as a channel configures it, also before its download.
        #[arg(long, requires = "seats", conflicts_with_all = ["repo", "global"])]
        source: Option<String>,
        /// Drop this project's own profiles and limits for new conversations (kept as a backup).
        #[arg(long, requires = "repo")]
        reset: bool,
        /// With --reset: only if the project file still has this digest (from the preview).
        #[arg(long, requires = "reset")]
        expect: Option<String>,
        /// Confirm the reset shown without this code. A changed project or home
        /// file gives another code.
        #[arg(long, requires = "reset")]
        approve: Option<String>,
        /// Show what the reset would change, with its code. Nothing is changed.
        #[arg(long, requires = "reset", conflicts_with = "approve")]
        preview: bool,
        /// With --reset: only if the home config still has this digest, empty for none (R17).
        #[arg(long, requires = "reset")]
        expect_home: Option<String>,
    },
    /// Start a manual-only user engine in the background.
    Up,
    /// Run the engine in the foreground.
    Engine {
        /// Opt into trusted, owner-only native runs for this engine instance.
        /// Codex needs a file login. Run doctor to test the Codex permission profile.
        #[arg(long)]
        enable_native: bool,
    },
    /// Print the bundled agent instructions.
    Skill {
        #[arg(long)]
        operations: bool,
    },
    /// Preview local Atuin text. Only --approve SHA creates a manual review.
    Excerpt {
        session: String,
        message: usize,
        lines: String,
        #[arg(long, default_value_t = 1)]
        block: usize,
        #[arg(long)]
        approve: Option<String>,
    },
    /// Inspect evidence. Never resume or submit a turn.
    Recover {
        job: String,
        /// Confirm that the client process is gone. Never resend the turn.
        #[arg(long, conflicts_with = "mode")]
        ended: bool,
        #[arg(long,default_value="native",value_parser=["manual","native","native-atuin"])]
        mode: String,
    },
    /// List model IDs from a local signed-in CLI without starting a turn.
    Models {
        #[arg(value_parser=["claude","codex"])]
        provider: String,
    },
    /// Start both initial reviews or an ordered discussion with provider:model:effort profiles.
    Pair {
        id: String,
        #[arg(long)]
        a: String,
        #[arg(long)]
        b: String,
    },
    /// Take a seat as a running agent session: wait until SEAT may speak, then print its prompt.
    Turn {
        id: String,
        seat: String,
        /// Stop waiting after this many seconds. The seat stays taken. Use gladsheim seat ROOM SEAT --release to give it back.
        #[arg(long, default_value_t = 1800)]
        seconds: u32,
        /// Keep running and print one JSON line per new turn instead of the prompt.
        #[arg(long)]
        follow: bool,
        /// Repeat the whole history, for a session that lost its context.
        #[arg(long)]
        all: bool,
    },
    /// Reserve a ready turn and record its answer. Pass a dash to read from stdin.
    Reply { job: String, text: String },
    /// Wait for all answers without revealing them or starting jobs.
    Wait {
        id: String,
        /// Poll for up to this many seconds. Zero checks once.
        #[arg(long, default_value_t = 120)]
        seconds: u32,
    },
    /// Save a closed job's quiescent worktree, including ignored files.
    Snapshot { job: String, destination: PathBuf },
    /// Compare a closed checkout with its snapshot without writing files.
    VerifySnapshot {
        job: String,
        directory: PathBuf,
        sha256: String,
    },
    /// Verify a snapshot against a retained SHA-256 receipt and restore into a fresh directory.
    Restore {
        directory: PathBuf,
        sha256: String,
        destination: PathBuf,
    },
    /// Preview the shareable conversation for the configured private channel.
    ChatPreview {
        id: String,
        #[arg(long, hide = true)]
        bind_digest: Option<String>,
    },
    /// Watch local reviews until q or Esc.
    Attach,
    /// Manage local reviews interactively as their owner.
    /// Press ? or F1 in a linked room to see matching Mattermost commands.
    /// Set notifications = true in config.toml for alerts across listed rooms.
    /// Read up to six rows of an unfinished answer. Press v to read more.
    /// Press j and select a point to mark up to five open points for one turn.
    /// F4 edits template criteria. F6 previews them. Turns show reported context.
    Room {
        /// Jump directly to a recovered review.
        #[arg(long)]
        review: Option<String>,
        /// Enable local reviewers only when starting a new engine.
        #[arg(long)]
        enable_native: bool,
        /// Share one previously excluded exchange by job ID when reopening the room.
        #[arg(long)]
        share_reply: Option<String>,
    },
    #[command(hide = true)]
    DemoChoice {
        #[arg(value_enum)]
        step: ui::Step,
    },
    #[command(flatten)]
    Action(Action),
}
fn home_path() -> Result<PathBuf> {
    let p = env::var_os("GLADSHEIM_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os(if cfg!(windows) {
                "LOCALAPPDATA"
            } else {
                "HOME"
            })
            .map(|p| PathBuf::from(p).join(".gladsheim"))
        })
        .context("set GLADSHEIM_HOME")?;
    ensure!(p.is_absolute(), "require absolute home path");
    Ok(p)
}
fn home() -> Result<PathBuf> {
    let p = home_path()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&p)?;
        let meta = p.symlink_metadata()?;
        ensure!(
            meta.is_dir()
                && meta.mode() & 0o077 == 0
                && meta.uid() == rustix::process::geteuid().as_raw(),
            "use a private directory owned by this user (0700)"
        );
    }
    #[cfg(windows)]
    fs::create_dir_all(&p)?;
    let work = storage::work_dir(&p)?;
    if work == p.join("work") {
        fs::create_dir_all(&work)?;
    }
    gladsheim_core::workspace::set_default_root(work);
    Ok(p)
}
const LONG_PATH: &str = "The path of GLADSHEIM_HOME is too long for a socket. Choose a shorter one";
fn too_long(error: &impl ToString) -> bool {
    error.to_string().contains("sun_path")
}
#[cfg(unix)]
fn name(home: &Path) -> Result<Name<'static>> {
    Ok(home
        .join("engine.sock")
        .to_fs_name::<interprocess::local_socket::GenericFilePath>()?)
}
#[cfg(windows)]
fn name(home: &Path) -> Result<Name<'static>> {
    pipe(uuid::Uuid::parse_str(&fs::read_to_string(
        home.join("endpoint"),
    )?)?)
}
#[cfg(windows)]
fn pipe(id: uuid::Uuid) -> Result<Name<'static>> {
    Ok(format!("gladsheim-{id}").to_ns_name::<interprocess::local_socket::GenericNamespaced>()?)
}
#[cfg(windows)]
fn windows_listener(home: &Path) -> Result<interprocess::local_socket::Listener> {
    use interprocess::os::windows::{
        local_socket::ListenerOptionsExt, security_descriptor::SecurityDescriptor,
    };
    let id = uuid::Uuid::new_v4();
    // Reject network logons and grant the local pipe owner access.
    let acl = widestring::U16CString::from_str("D:P(D;;GA;;;NU)(A;;GA;;;OW)")?;
    let listener = ListenerOptions::new()
        .name(pipe(id)?)
        .security_descriptor(SecurityDescriptor::deserialize(&acl)?)
        .create_sync()?;
    fs::write(home.join("endpoint"), id.to_string())?;
    Ok(listener)
}
fn read(stream: &mut impl Read, limit: u64) -> Result<Value> {
    read_message(stream, limit).map_err(|e| {
        if e.downcast_ref::<io::Error>().is_some_and(|e| {
            matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
        }) {
            e.context(
                "Engine reply timed out. The request may still finish. For a new room, check gladsheim list before trying again."
            )
        } else {
            e
        }
    })
}
fn read_message(stream: &mut impl Read, limit: u64) -> Result<Value> {
    let mut buffer = Vec::new();
    BufReader::new(stream.take(limit)).read_until(b'\n', &mut buffer)?;
    if buffer.len() < limit as usize && !buffer.ends_with(b"\n") {
        return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
    }
    ensure!(
        buffer.last() == Some(&b'\n'),
        "missing or oversized message"
    );
    Ok(serde_json::from_slice(&buffer)?)
}
fn transient_poll_error(error: &anyhow::Error) -> bool {
    error.downcast_ref::<io::Error>().is_some_and(|err| {
        matches!(
            err.kind(),
            io::ErrorKind::ConnectionRefused
                | io::ErrorKind::NotFound
                | io::ErrorKind::BrokenPipe
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::ConnectionAborted
                | io::ErrorKind::UnexpectedEof
                | io::ErrorKind::TimedOut
                | io::ErrorKind::WouldBlock
        )
    })
}
fn minimum_isolation() -> String {
    env::var_os("GLADSHEIM_MIN_ISOLATION")
        .map(|x| x.to_string_lossy().into_owned())
        .unwrap_or_else(|| "trusted".into())
}
fn check_isolation(cmd: &Action, client: &Value) -> Result<()> {
    use gladsheim_core::work::Command;
    if matches!(
        cmd,
        Action::Work {
            command: Command::Status
                | Command::History
                | Command::Pause
                | Command::Cancel { .. }
                | Command::ResumeWith(gladsheim_core::continuation::Options {
                    cancel: true,
                    at_reset: false
                }),
            ..
        } | Action::ResumeWith {
            reset: gladsheim_core::continuation::Options {
                cancel: true,
                at_reset: false
            },
            ..
        }
    ) {
        return Ok(());
    }
    if matches!(
        cmd,
        Action::Work { .. }
            | Action::Delegate(_)
            | Action::Adopt { .. }
            | Action::Send(_)
            | Action::Continue {
                approve: Some(_),
                ..
            }
            | Action::ConfirmReview(_)
            | Action::New { .. }
            | Action::ProjectChat { .. }
            | Action::Chat { .. }
            | Action::Topic { .. }
            | Action::Recheck(_)
            | Action::Revise { .. }
            | Action::ShareReply { .. }
            | Action::Check { .. }
            | Action::Challenge { .. }
            | Action::Run { .. }
            | Action::RunRound { .. }
            | Action::Discuss { .. }
            | Action::Start { .. }
            | Action::Respond { .. }
            | Action::Prompt { .. }
            | Action::Brief { .. }
            | Action::Extend { .. }
            | Action::Limits { .. }
            | Action::Resume { .. }
            | Action::ResumeWith { .. }
    ) {
        ensure!(
            minimum_isolation() == "trusted" && client == "trusted",
            "required isolation unavailable; this pilot supports only trusted local reviews"
        );
    }
    Ok(())
}
fn call(home: &Path, cmd: Action) -> Result<Value> {
    Ok(request(home, cmd)?.0)
}
// v1 clients promised to exclude addressed answers. Neither direction
// of a rolling upgrade should silently change the scope of a send.
use gladsheim_core::SCHEMA;
const CURRENT_PROTOCOL: u8 = 28;
/// The previewed guide a send is bound to.
fn guide_of(cmd: &Action) -> Option<&str> {
    match cmd {
        Action::Discuss { guide, .. } => guide.as_deref(),
        Action::Send(s) => guide_of(&s.message),
        _ => None,
    }
}

/// NAME=SHA256: the template's rules are still the previewed ones. Names may
/// contain `=`, the digest never does (R22).
fn check_guide(home: &Path, guide: &str, project: Option<&str>) -> Result<()> {
    let (name, sha) = guide
        .rsplit_once('=')
        .context("expected --guide NAME=SHA256")?;
    let project = project
        .map(|key| {
            ensure!(
                key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid project key"
            );
            Ok(home.join(format!("project-{key}.toml")))
        })
        .transpose()?;
    let template = presets::Config::load_for(home, project)?.resolve(name)?;
    ensure!(
        rounds::digest(&json!(template))? == sha,
        "template changed. Preview again"
    );
    Ok(())
}

#[test]
fn opposing_paragraph_requires_protocol_24() {
    for message in [
        json!({"Check":{"id":"room","source":"one","seat":"b","question":"verify","paragraph":1,"against":"two:2","material":"argument"}}),
        json!({"Voice":{"id":"room","task":{"kind":"check","source":"one","question":"verify","paragraph":1,"against":"two:2","material":"argument"}}}),
    ] {
        let cmd = serde_json::from_value(message).unwrap();
        assert_eq!(request_version(&cmd), 24);
        let sent = gladsheim_core::send::Submission {
            message: cmd,
            profiles: vec![],
            resume: None,
            mattermost: None,
            token: "send".into(),
            label: Default::default(),
        };
        assert_eq!(request_version(&Action::Send(Box::new(sent))), 24);
    }
}

#[test]
fn a_project_setup_requires_protocol_26() {
    let mut entry = json!({"name":"app","managed":false,"path":"/app","head":"a",
        "work":{"profiles":[],"test":[],"test_minutes":1}});
    for version in [13, 26] {
        let cmd = json!({"SourceRecord":{"entry":entry,"kind":"allow","previous":null}});
        assert_eq!(
            request_version(&serde_json::from_value(cmd).unwrap()),
            version
        );
        entry["work"]["setup"] = json!(["npm", "ci"]);
    }
}

#[test]
fn recording_the_adopted_commit_requires_protocol_26() {
    let record = json!({"ticket":"t","stamp":"s","revision":"a","commit":"b","source":"app",
        "branch":"topic","onto":null,"state":"current"});
    for (record, version) in [(record, 26), (Value::Null, 16)] {
        let cmd = json!({"Adopt":{"id":"room","ticket":"t","record":record}});
        assert_eq!(
            request_version(&serde_json::from_value(cmd).unwrap()),
            version
        );
    }
}

#[test]
fn a_checked_queue_requires_protocol_27() {
    for (op, version) in [
        (json!({"Peek":{"room":"r"}}), 27),
        (json!({"Take":{"room":"r","origin":"first"}}), 27),
        (json!({"Take":{"room":"r","origin":null}}), 18),
    ] {
        let cmd = serde_json::from_value(json!({"Queue":{"op":op}})).unwrap();
        assert_eq!(request_version(&cmd), version);
    }
}

#[test]
fn a_gjallarhorn_check_requires_protocol_28() {
    let mut entry = json!({"name":"app","managed":false,"path":"/app","head":"a",
        "work":{"profiles":[],"setup":["npm"],"test":[],"test_minutes":1}});
    for version in [26, 28] {
        let cmd = json!({"SourceRecord":{"entry":entry,"kind":"allow","previous":null}});
        assert_eq!(
            request_version(&serde_json::from_value(cmd).unwrap()),
            version
        );
        entry["work"]["gjallarhorn"] = json!("/rules/device.toml");
    }
}

fn request_version(cmd: &Action) -> u8 {
    // An older engine would let the writer work without the check.
    if matches!(cmd, Action::SourceRecord {entry,..} if entry.work.as_ref().is_some_and(|w| w.gjallarhorn.is_some()))
    {
        return 28;
    }
    // An older engine would take the message without checking which one waits.
    if let Action::Queue { op } = cmd
        && matches!(
            op,
            gladsheim_core::queue::Op::Peek { .. }
                | gladsheim_core::queue::Op::Take {
                    origin: Some(_),
                    ..
                }
        )
    {
        return 27;
    }
    if continuation::request(cmd).is_some() {
        return 26;
    }
    let message = match cmd {
        Action::Send(s) => &s.message,
        _ => cmd,
    };
    // An older engine would keep the adoption without its commit.
    if matches!(
        message,
        Action::Adopt {
            record: Some(_),
            ..
        }
    ) {
        return 26;
    }
    // An older engine would run the test without its setup.
    if matches!(cmd, Action::SourceRecord {entry,..} if entry.work.as_ref().is_some_and(|w| !w.setup.is_empty()))
    {
        return 26;
    }
    if matches!(message, Action::Vm { .. }) {
        return 25;
    }
    if matches!(
        message,
        Action::Check { again: true, .. } | Action::Revise { again: true, .. }
    ) || matches!(message,Action::Recheck(r) if r.again)
        || matches!(message,Action::Voice(r) if r.again||r.checkout)
    {
        return 24;
    }
    if matches!(
        message,
        Action::ProjectTest { .. }
            | Action::New { test: Some(_), .. }
            | Action::ProjectChat { test: Some(_), .. }
            | Action::Work {
                command: gladsheim_core::work::Command::Accept {
                    reason: Some(_),
                    ..
                },
                ..
            }
    ) {
        return 24;
    }
    if matches!(message, Action::Cite{op:gladsheim_core::cite::Op::Set{target,..}} if target.starts_with("+ "))
        || matches!(
            message,
            Action::Check {
                against: Some(_),
                ..
            }
        )
        || matches!(message, Action::Voice(req) if matches!(req.task, gladsheim_core::voice::Task::Check{against:Some(_),..}))
    {
        return 24;
    }
    if matches!(
        cmd,
        Action::Delegate(_)
            | Action::Tally { .. }
            | Action::ChatQueue { .. }
            | Action::ChatReceipt { .. }
    ) {
        return 23;
    }
    // Older engines would silently drop file rules.
    if matches!(cmd, Action::SourceRecord {entry,..} if entry.work.as_ref().is_some_and(|w| !w.review_files.is_empty()))
    {
        return 23;
    }
    if matches!(cmd, Action::Add { .. })
        || matches!(cmd, Action::Send(s) if matches!(s.message, Action::Add { .. }))
    {
        return 22;
    }
    // The engine must take seat A and turn off participant questions before B starts.
    if matches!(cmd, Action::Send(s) if s.token.starts_with("second-")) {
        return 21;
    }
    // An older engine would drop the base and send its reviewers off without the diff.
    let with_base = |cmd: &Action| {
        matches!(
            cmd,
            Action::New { base: Some(_), .. } | Action::ProjectChat { base: Some(_), .. }
        )
    };
    if with_base(cmd)
        || matches!(cmd, Action::Send(s) | Action::ConfirmReview(s) if with_base(&s.message))
        || matches!(
            cmd,
            Action::Stopped { .. }
                | Action::Seat {
                    session: Some(_),
                    ..
                }
                | Action::Resolve {
                    verdict: gladsheim_core::Verdict::Fixed,
                    ..
                }
        )
    {
        return 20;
    }
    if matches!(cmd, Action::Report { .. }) {
        return 19;
    }
    // An older engine would drop the label and open the room without its origin.
    if matches!(
        cmd,
        Action::Queue { .. }
            | Action::KeepLaunch { .. }
            | Action::Round { .. }
            | Action::Cite { .. }
            | Action::Address { .. }
            | Action::ChooseLineup { .. }
            | Action::Approval {
                op: gladsheim_core::approvals::Op::Redeem { again: true, .. }
            }
    ) || matches!(cmd, Action::Send(s) if s.label != Default::default())
    {
        return 18;
    }
    if matches!(
        cmd,
        Action::Voice(_) | Action::Continue { .. } | Action::Linked { .. }
    ) || matches!(cmd, Action::Send(s) if matches!(s.message,Action::Voice(_)))
    {
        return 17;
    }
    if matches!(
        cmd,
        Action::SourceList | Action::SourceRecord { .. } | Action::SourceForget { .. }
    ) {
        return 13;
    }
    // An older engine would ignore --check and consume the code.
    if matches!(
        cmd,
        Action::Approval {
            op: gladsheim_core::approvals::Op::Redeem { check: true, .. }
        }
    ) {
        return 15;
    }
    // An older engine answers "update the engine" instead of an unknown variant.
    if matches!(cmd, Action::Approval { .. } | Action::Correction { .. })
        || matches!(cmd, Action::Decide { record, .. } if record.has_basis())
    {
        return 14;
    }
    if matches!(
        cmd,
        Action::ConfirmReview(_)
            | Action::SharePreview { .. }
            | Action::ResolveProject { .. }
            | Action::BindChat { .. }
    ) || matches!(cmd,Action::Send(s) if s.mattermost.is_some() && matches!(s.message,Action::New{..}|Action::ProjectChat{..}|Action::Chat{..}|Action::Topic{..}))
    {
        return 12;
    }
    if matches!(cmd, Action::ProjectChat { .. } | Action::ReadingCopy { .. })
        || matches!(cmd,Action::Send(s) if matches!(s.message,Action::ProjectChat{..}))
    {
        return 11;
    }
    if matches!(cmd, Action::Work { .. }) {
        return 10;
    }
    if matches!(cmd, Action::Resolve { guard: Some(_), .. }) {
        return 8;
    }
    if matches!(cmd, Action::Recheck(_))
        || matches!(cmd,Action::Send(s) if matches!(s.message,Action::Recheck(_)))
    {
        return 7;
    }
    if matches!(cmd, Action::Chat { advice: true, .. })
        || matches!(cmd,Action::Send(s) if matches!(s.message,Action::Chat{advice:true,..}))
    {
        return 6;
    }
    // An older engine would accept the send without checking the guide (R18).
    if guide_of(cmd).is_some() || matches!(cmd, Action::Adopt { .. }) {
        return 16;
    }
    if matches!(cmd, Action::Discuss { guard: Some(_), .. })
        || matches!(cmd,Action::Send(s) if matches!(s.message,Action::Discuss{guard:Some(_),..}))
    {
        return 5;
    }
    if matches!(
        cmd,
        Action::Check {
            material: Some(_),
            ..
        }
    ) || matches!(cmd,Action::Send(s) if matches!(s.message,Action::Check {material: Some(_),..}))
    {
        return 4;
    }

    if matches!(cmd,Action::Chat{members,..} if !members.is_empty()) {
        return 3;
    }
    if matches!(
        cmd,
        Action::Revise { point: Some(_), .. }
            | Action::Challenge {
                shared_context: true,
                ..
            }
    ) {
        2
    } else {
        1
    }
}
fn session_id() -> Option<String> {
    ["CODEX_THREAD_ID", "CLAUDE_CODE_SESSION_ID"]
        .into_iter()
        .find_map(|name| env::var(name).ok().filter(|s| !s.is_empty()))
}

fn request(home: &Path, mut cmd: Action) -> Result<(Value, bool, bool)> {
    use gladsheim_core::work::Command;
    if let Action::ResumeWith { id, reset } = &cmd
        && !reset.requested()
    {
        cmd = Action::Resume { id: id.clone() };
    }
    if let Action::Work { command, .. } = &mut cmd
        && matches!(command,Command::ResumeWith(options) if !options.requested())
    {
        *command = Command::Resume;
    }
    let project = if let Some(guide) = guide_of(&cmd) {
        let project = gladsheim_core::project::key(&env::current_dir()?).ok();
        check_guide(home, guide, project.as_deref())?;
        project
    } else {
        None
    };
    let session = match &cmd {
        Action::Send(s) if s.token.starts_with("second-") => session_id(),
        Action::Hear { .. }
        | Action::Prompt { .. }
        | Action::Start { .. }
        | Action::Respond { .. }
        | Action::Answer { .. }
        | Action::Report { .. } => session_id(),
        _ => None,
    };
    let mut conn =
        name(home).and_then(|n| Ok(Stream::connect(n)?)).map_err(|error| {
            let too_long = too_long(&error);
            error.context(match &cmd {
            _ if too_long => LONG_PATH,
            // Only a second opinion asks this first, and it needs models.
            Action::LastProfiles => "No engine is running. Start one with gladsheim engine --enable-native in another terminal",
            Action::Shutdown => "No engine is running. Nothing to stop",
            _ => "No engine is running. Start one with gladsheim up, or gladsheim engine --enable-native for agent turns",
            })
        })?;
    #[cfg(unix)]
    conn.set_recv_timeout(Some(Duration::from_secs(90)))?;
    writeln!(
        conn,
        "{}",
        json!({"v":request_version(&cmd),"guide_project":project,"session":session,"cmd":cmd,"minimum":minimum_isolation(),"job_scope":env::var_os("GLADSHEIM_JOB").map(|s|s.to_string_lossy().into_owned())})
    )?;
    let mut reply = read(&mut conn, 100_000_000)?;
    ensure!(reply["v"] == 1, "unsupported protocol");
    if reply["workspace_problem"].is_object() {
        return Err(serde_json::from_value::<gladsheim_core::capacity::Problem>(
            reply["workspace_problem"].take(),
        )?
        .into());
    }
    if let Some(e) = reply["error"].as_str() {
        if e.contains("unsupported protocol") && request_version(&cmd) == 11 {
            bail!(
                "Older engine. Finish active work, run gladsheim shutdown, then reopen with this build. No new request started."
            );
        }
        if e.contains("unsupported protocol") && !e.contains("Basic reading") {
            bail!(
                "Older engine on {}. You can read existing reviews. Restart with the matching binary before starting work.",
                gladsheim_core::capacity::hostname()
            );
        }
        bail!("{e}")
    }
    if let Ok(mut build) = ENGINE_BUILD.lock() {
        *build = reply["build"].as_str().unwrap_or("").into();
    }
    Ok((
        reply["data"].take(),
        reply["native_enabled"] == true,
        reply["protocol"] == CURRENT_PROTOCOL,
    ))
}
// A stalled local client must not hold the serial engine indefinitely.
// Use an absolute deadline even if bytes keep arriving one at a time.
struct Timed(Stream, std::time::Instant);
impl Timed {
    fn transfer(
        &mut self,
        mut op: impl FnMut(&mut Stream) -> io::Result<usize>,
    ) -> io::Result<usize> {
        while std::time::Instant::now() < self.1 {
            match op(&mut self.0) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => (),
                #[cfg(windows)]
                Err(e) if e.raw_os_error() == Some(232) => (), // ERROR_NO_DATA
                #[cfg(windows)]
                Ok(0) => (),
                other => return other,
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}
impl Read for Timed {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if b.is_empty() {
            return Ok(0);
        }
        self.transfer(|s| s.read(b))
    }
}
impl Write for Timed {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if b.is_empty() {
            return Ok(0);
        }
        self.transfer(|s| s.write(b))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn project_test_preview(test: &Value) -> Value {
    let mut out = json!({"stamp":test["stamp"], "preview":test["preview"],
                    "test":test["command"], "test_minutes":test["test_minutes"], "test_unsandboxed":test["test_unsandboxed"]});
    if test["setup_command"].is_array() {
        out["setup"] = test["setup_command"].clone();
    }
    out
}

fn engine(home: &Path, enable_native: bool) -> Result<()> {
    let lock = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(home.join("engine.lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => bail!("engine already running"),
        Err(e) => return Err(e).context("cannot lock engine state"),
    }
    native::codex::cleanup(home)?;
    storage::recover_moves(home)?;
    let mut db = open(&home.join("state.sqlite3"))?;
    gladsheim_core::answers::recover(home, &mut db)?;
    gladsheim_core::delivery::recover(&mut db)?;
    native::sandbox::cleanup(&db)?;
    // Queued assignments can start without another client request.
    let enable_native = enable_native && minimum_isolation() == "trusted";
    let stopping = implementation::start(home, &db, enable_native)?;
    if enable_native {
        native::continue_round(home, &mut db, None, None)?;
    }
    #[cfg(windows)]
    let listener = windows_listener(home)?;
    #[cfg(unix)]
    let listener = ListenerOptions::new()
        .name(name(home)?)
        .try_overwrite(true)
        .create_sync()
        .map_err(|e| {
            let long = too_long(&e);
            let error = anyhow::Error::from(e);
            if long {
                error.context(LONG_PATH)
            } else {
                error
            }
        })?;
    eprintln!("Gladsheim ready · native opt-in = {enable_native} · {BUILD}");
    // Block as usual when there are no scheduled starts. While armed, also
    // wake for the clock when no owner is connected.
    let mut polling = false;
    let mut next_check = std::time::Instant::now();
    // Requests whose copies another thread makes. Each holds a clone of `preparing`.
    let (made, ready) = std::sync::mpsc::channel();
    let preparing = std::sync::Arc::new(());
    // Kept between the checks, which run once a second.
    let mut armed = false;
    loop {
        if enable_native && std::time::Instant::now() >= next_check {
            next_check = std::time::Instant::now() + Duration::from_secs(1);
            armed = provider_limits::check(home, &mut db);
        }
        let waiting = std::sync::Arc::strong_count(&preparing) - 1;
        if polling != (armed || waiting > 0) {
            polling = !polling;
            listener.set_nonblocking(
                interprocess::local_socket::ListenerNonblockingMode::from_bool(polling, false),
            )?;
        }
        let mut rounds = 0;
        let (mut conn, request, copies) =
            if let Ok((conn, request, copies, n, _held)) = ready.try_recv() {
                rounds = n;
                (conn, request, Some(copies))
            } else {
                let incoming = match listener.accept() {
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                    result => result?,
                };
                let mut conn = Timed(incoming, std::time::Instant::now() + Duration::from_secs(3));
                if conn.0.set_nonblocking(true).is_err() {
                    continue;
                }
                let request = read_message(&mut conn, 1_000_000).map_err(|e| e.to_string());
                (conn, request, None)
            };
        next_check = std::time::Instant::now();
        let again = request.clone();
        let mut stop = false;
        let handle = || -> Result<Value> {
            let mut req = request.map_err(anyhow::Error::msg)?;
            ensure!(
                // 9 was never released.
                req["v"]
                    .as_u64()
                    .is_some_and(|v| v != 9 && (1..=CURRENT_PROTOCOL as u64).contains(&v)),
                "unsupported protocol on {}. Basic reading remains available. Update both clients before implementation work",
                gladsheim_core::capacity::hostname()
            );
            ensure!(
                req["job_scope"].is_null() || req["job_scope"].is_string(),
                "invalid job scope"
            );
            let mut cmd = serde_json::from_value(req["cmd"].take())?;
            ensure!(
                req["v"] == request_version(&cmd),
                "Room visibility changed. Restart the client and engine before sending."
            );
            check_isolation(&cmd, &req["minimum"])?;
            // Checked in the same request that accepts the send (R18).
            if let Some(guide) = guide_of(&cmd) {
                check_guide(home, guide, req["guide_project"].as_str())?;
            }
            gladsheim_core::check_actor(req["job_scope"].as_str(), &cmd)?;
            if let Action::ProjectTest { revision } = &cmd {
                ensure!(
                    enable_native,
                    "A project test needs native clients. Start the engine with --enable-native."
                );
                let test = gladsheim_core::sources::test_preview(
                    &presets::Config::sources_dir(home)?,
                    &db,
                    revision,
                )?;
                return Ok(project_test_preview(&test));
            }
            let (message, submitted) = match &mut cmd {
                Action::Send(s) => (&mut s.message, true),
                cmd => (cmd, false),
            };
            if let Action::New {
                test: Some(_),
                test_sources,
                ..
            }
            | Action::ProjectChat {
                test: Some(_),
                test_sources,
                ..
            } = message
            {
                ensure!(
                    enable_native && submitted,
                    "A project test needs native clients. Use --send-id and one --profile per seat."
                );
                *test_sources = Some(presets::Config::sources_dir(home)?);
            }
            if let Action::Exchange { job, cwd, request } = cmd {
                ensure!(
                    job.as_deref() == req["job_scope"].as_str(),
                    "wrong job scope"
                );
                return knowledge::exchange::serve(home, &db, job.as_deref(), &cwd, &request);
            }
            let fill =
                |template: &mut Option<String>, criteria: &mut Option<String>| -> Result<()> {
                    if let Some(name) = template.take() {
                        let chosen = presets::Config::load_for(home, None)?.resolve(&name)?;
                        if criteria.is_none() {
                            *criteria = chosen.criteria;
                        }
                    }
                    Ok(())
                };
            if let Action::Delegate(mut req) = cmd {
                fill(&mut req.template, &mut req.criteria)?;
                ensure!(
                    enable_native,
                    "Delegation needs an engine with --enable-native"
                );
                let approving = req.approve.is_some();
                let bridge = channel::bridge(home).unwrap_or_default();
                return gladsheim_core::work::delegate::run(
                    &mut db,
                    &req,
                    bridge["scope"].as_str(),
                    |db, base| implementation::policy(home, db, enable_native, base),
                )
                .map_err(|e| {
                    if approving {
                        anyhow::anyhow!("{e}. Preview again")
                    } else {
                        e
                    }
                });
            }
            if let Some((id, assignment, options)) = continuation::request(&cmd) {
                return continuation::change(
                    &mut db,
                    id,
                    assignment,
                    options,
                    enable_native,
                    |db, base| implementation::policy(home, db, enable_native, base),
                );
            }
            if let Action::Work { id, mut command } = cmd {
                ensure!(
                    enable_native || !matches!(command, gladsheim_core::work::Command::Resume),
                    "Restart the engine with --enable-native before resuming the assignment."
                );
                if let gladsheim_core::work::Command::Plan {
                    template, criteria, ..
                } = &mut command
                {
                    fill(template, criteria)?;
                }
                let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                let answer = gladsheim_core::work::apply_with_policy(&tx, &id, command, |base| {
                    implementation::policy(home, &tx, enable_native, base)
                })?;
                tx.commit()?;
                return Ok(answer);
            }
            if let Action::Vm {
                state: gladsheim_core::Switch::On,
                ..
            } = &cmd
            {
                ensure!(enable_native, "native execution disabled");
                native::sandbox::ready()?;
            }
            if let Action::CheckClients { a, b } = &cmd {
                ensure!(enable_native, "native execution disabled");
                clients::required_all([a.as_str(), b.as_str()])?;
                return Ok(json!({"available":true}));
            }
            if let Action::ConfirmReview(submission) = cmd {
                return submission.confirmed_review(&mut db);
            }
            if let Action::Send(submission) = cmd {
                return send::submit(
                    home,
                    &mut db,
                    *submission,
                    enable_native,
                    req["session"].as_str(),
                );
            }
            if matches!(cmd, Action::Continue { .. } | Action::Linked { .. }) {
                return send::follow_up(home, &mut db, cmd, enable_native);
            }
            if matches!(cmd, Action::Shutdown) {
                // Taken before the check, so no answer finishes between the two.
                let _idle = native::PASSING_ON.try_write().map_err(|_| {
                    anyhow::anyhow!("An answer is still starting the next turn. Try again")
                })?;
                let active:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM deliveries WHERE state IN ('claimed','pending','started')) OR EXISTS(SELECT 1 FROM local_workers WHERE status='active') OR EXISTS(SELECT 1 FROM work_orders WHERE state='running') OR EXISTS(SELECT 1 FROM work_steps WHERE outcome='running') OR EXISTS(SELECT 1 FROM review_tests WHERE result->>'running'=1)",[],|r|r.get(0))?;
                ensure!(!active, "stop or reconcile outstanding native jobs first");
                ensure!(
                    waiting == 0,
                    "A room is still being prepared. Try again once it is open"
                );
                *stopping
                    .try_lock()
                    .map_err(|_| anyhow::anyhow!("Wait for the assignment worker to finish"))? =
                    true;
                stop = true;
            }
            if matches!(cmd, Action::Run { .. } | Action::RunRound { .. }) {
                ensure!(enable_native, "native execution disabled");
                return native::launch(home, &mut db, cmd);
            }
            // Answers and reports can ask another participant for a turn.
            let answered = matches!(
                cmd,
                Action::Answer { .. } | Action::Respond { .. } | Action::Report { .. }
            );
            // A round paused between two answers goes on here, not at the next restart.
            let resumed = matches!(cmd, Action::Resume { .. });
            let mut data = gladsheim_core::apply_session(&mut db, cmd, req["session"].as_str())?;
            if resumed && enable_native && req["minimum"] == "trusted" {
                native::continue_round(home, &mut db, None, Some(&data))?;
            }
            if answered {
                if enable_native && req["minimum"] == "trusted" && data["new"] != false {
                    native::start_asked(home, &mut db, &data);
                }
                data.as_object_mut().unwrap().remove("asked");
            }
            Ok(data)
        };
        let result = match gladsheim_core::workspace::or_wanted(copies, handle) {
            Ok(result) => result,
            Err(_) if rounds == 3 => Err(anyhow::anyhow!(
                "The branch moved again while its copies were made. Name a commit with --revision"
            )),
            Err(wanted) => {
                let (made, held) = (made.clone(), preparing.clone());
                std::thread::spawn(move || {
                    let _ = made.send((conn, again, wanted.prepare(), rounds + 1, held));
                });
                continue;
            }
        };
        let reply = match result {
            Ok(data) => {
                json!({"v":1,"data":data,"native_enabled":enable_native, "protocol":CURRENT_PROTOCOL, "build":BUILD})
            }
            Err(e) => {
                json!({"v":1,"error":e.to_string(),"workspace_problem":e.downcast_ref::<gladsheim_core::capacity::Problem>()})
            }
        };
        conn.1 = std::time::Instant::now() + Duration::from_secs(5);
        let _ = conn.write_all(format!("{reply}\n").as_bytes());
        if stop {
            break;
        }
    }
    Ok(())
}
// Complete a frame even for a readiness probe. Windows byte pipes may
// return zero for both an empty nonblocking read and a disconnected peer.
fn probe(n: Name<'_>) -> bool {
    Stream::connect(n)
        .and_then(|mut stream| stream.write_all(b"{}\n"))
        .is_ok()
}
fn up(home: &Path, enable_native: bool) -> Result<Value> {
    ensure!(
        env::var_os("GLADSHEIM_JOB").is_none(),
        "requires owner context"
    );
    // The engine starts in the home and would resolve it against that.
    ensure!(
        env::var_os("GLADSHEIM_WORK").is_none_or(|p| Path::new(&p).is_absolute()),
        "GLADSHEIM_WORK must be an absolute path"
    );
    if let Ok(n) = name(home)
        && probe(n)
    {
        return Ok(json!({"status":"already running"}));
    }
    #[cfg(unix)]
    let mut child = {
        use std::{
            os::unix::process::CommandExt,
            process::{Command, Stdio},
        };
        Command::new(env::current_exe()?)
            .arg("engine")
            .args(enable_native.then_some("--enable-native"))
            .current_dir(home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()?
    };
    #[cfg(windows)]
    let child = {
        // Never keep a calling shell or test runner's output pipe open.
        use winsafe::{CreateProcess, STARTUPINFO, co::CREATE};
        let exe = env::current_exe()?;
        let path = exe.to_str().context("non Unicode executable path")?;
        CreateProcess(
            Some(path),
            Some(&format!(
                "\"{path}\" engine{}",
                if enable_native {
                    " --enable-native"
                } else {
                    ""
                }
            )),
            None,
            None,
            false,
            CREATE::DETACHED_PROCESS | CREATE::NEW_PROCESS_GROUP,
            &[],
            Some(home.to_str().context("non Unicode state path")?),
            &mut STARTUPINFO::default(),
        )?
    };
    // Measured on a Windows CI host: five seconds until ready. An exit is reported at once.
    for _ in 0..600 {
        #[cfg(unix)]
        let (pid, running) = (child.id(), child.try_wait()?.is_none());
        #[cfg(windows)]
        let (pid, running) = (
            child.dwProcessId,
            child.hProcess.GetExitCodeProcess()? == 259,
        );
        ensure!(
            running,
            "engine startup failed; run gladsheim engine for diagnostics"
        );
        if let Ok(n) = name(home)
            && probe(n)
        {
            return Ok(json!({"status":"ready","pid":pid}));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    #[cfg(unix)]
    {
        let _ = child.kill();
        let _ = child.wait();
    }
    #[cfg(windows)]
    let _ = child.hProcess.TerminateProcess(1);
    bail!("engine startup timed out")
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || matches!(*c, '\n' | '\t'))
        .collect()
}
fn parse_receipt(directory: PathBuf, sha256: &str) -> Result<gladsheim_core::snapshot::Receipt> {
    ensure!(
        sha256.len() == 64 && sha256.bytes().all(|c| c.is_ascii_hexdigit()),
        "expected SHA-256 receipt"
    );
    let mut manifest_sha256 = [0u8; 32];
    for (i, b) in manifest_sha256.iter_mut().enumerate() {
        *b = u8::from_str_radix(&sha256[i * 2..i * 2 + 2], 16)?;
    }
    Ok(gladsheim_core::snapshot::Receipt {
        directory,
        manifest_sha256,
    })
}

fn output_receipt(machine: bool, data: Value) -> Result<()> {
    if machine {
        println!("{}", json!({"v":1,"data":data}));
    } else {
        println!("{}", serde_json::to_string_pretty(&data)?);
    }
    Ok(())
}

use gladsheim_core::defaults::parse_profile;

fn run_request(job: &str, spec: &str, continue_from: Option<String>) -> Result<Action> {
    let (provider, model, effort) = parse_profile(spec)?;
    let run = Action::Run {
        job: job.into(),
        provider: provider.into(),
        model: model.into(),
        effort: effort.into(),
        continue_from,
    };
    // Automatic turns and ordered rounds also come through here.
    check_isolation(&run, &json!("trusted"))?;
    Ok(run)
}
fn run_discussion(home: &Path, view: &Value, a: &str, b: &str) -> Result<Value> {
    let jobs = view["jobs"].as_array().context("missing turns")?;
    let mut round = jobs.iter().rev().filter(|j| j["discussion"].is_object());
    let second = round.next().context("missing round")?;
    let first = round.next().context("missing round")?;
    ensure!(
        first["discussion"]["first"] == true
            && first["state"] == "ready"
            && second["discussion"]["first"] == false
            && matches!(second["state"].as_str(), Some("ready" | "waiting")),
        "expected a pending discussion round"
    );
    call(
        home,
        Action::RunRound {
            first: first["job"].as_str().context("missing first turn")?.into(),
            second: second["job"]
                .as_str()
                .context("missing second turn")?
                .into(),
            a: a.into(),
            b: b.into(),
        },
    )
}

fn pair_hint(id: &str) -> String {
    format!("seat A submitted; check both seats with gladsheim show {id}")
}

fn run_pair(home: &Path, view: &Value, a: &str, b: &str) -> Result<Value> {
    let id = view["id"].as_str().context("missing review")?;
    let jobs = view["jobs"].as_array().context("missing jobs")?;
    if view["phase"] == "open" {
        return run_discussion(home, view, a, b);
    }
    ensure!(
        view["phase"] == "blind"
            && view["paused"] == false
            && jobs.len() == 2
            && jobs.iter().all(|j| j["state"] == "ready")
            && view["remaining"].as_u64().unwrap_or(0) >= 2,
        "pair requires two untouched seats in an active blind review"
    );
    let request = |seat: &str, spec: &str| -> Result<Action> {
        let job = jobs
            .iter()
            .find(|j| j["seat"] == seat)
            .and_then(|j| j["job"].as_str())
            .context("missing seat")?;
        run_request(job, spec, None)
    };
    let first = request("a", a)?;
    let second = request("b", b)?;
    call(
        home,
        Action::CheckClients {
            a: a.to_string(),
            b: b.to_string(),
        },
    )?;
    let left = call(home, first)
        .with_context(|| format!("check seat A with gladsheim show {id} before retrying"))?;
    let right = call(home, second).with_context(|| pair_hint(id))?;
    Ok(json!({"id":id,"a":left,"b":right}))
}
/// Ask a device over SSH for its own report. "legacy" when its client predates
/// the inventory, "unreachable" when it does not answer.
fn ask_peer(host: &str) -> Result<String> {
    ensure!(
        !host.is_empty()
            && !host.starts_with('-')
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-@".contains(&b)),
        "invalid SSH host"
    );
    let Ok(mut child) = std::process::Command::new("ssh")
        .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "--", host])
        .arg("gladsheim --json compatibility")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return Ok("unreachable".into());
    };
    // One deadline for the whole call, reading included (M14, N26): the output is read
    // alongside, bounded, so neither a full pipe nor a lingering descendant blocks.
    // ponytail: env knob only so the pilot need not wait 30 s per probe.
    let seconds = std::env::var("GLADSHEIM_PEER_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    let mut out = child.stdout.take().context("missing output")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::Read;
        // A report past the limit or a read error is never taken as complete (R23).
        let mut buf = vec![];
        let read = (&mut out).take((1 << 20) + 1).read_to_end(&mut buf);
        let _ = tx.send((read.is_ok() && buf.len() <= 1 << 20).then_some(buf));
    });
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Ok("unreachable".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let left = deadline.saturating_duration_since(std::time::Instant::now());
    let Ok(stdout) = rx.recv_timeout(left) else {
        return Ok("unreachable".into());
    };
    let Some(stdout) = stdout else {
        return Ok("unreadable".into());
    };
    let report = serde_json::from_slice::<Value>(&stdout).ok();
    match status.code() {
        Some(255) => Ok("unreachable".into()),
        // No gladsheim on that host's PATH: unknown, never assumed compatible.
        Some(127) => Ok("missing".into()),
        // Only a successful, ready peer counts; its own failure is reported (M14).
        Some(0) => Ok(match report {
            Some(v) if v["data"]["ready"] == true && v["data"]["git_ready"] == true => {
                v["data"]["report"].as_str().unwrap_or("legacy").to_owned()
            }
            Some(v) if v["data"]["report"].is_string() => "not-ready".into(),
            _ => "legacy".into(),
        }),
        _ => Ok(match report {
            Some(v) if v["data"]["report"].is_string() => "not-ready".into(),
            _ => "legacy".into(),
        }),
    }
}

fn main() -> Result<()> {
    // The command match below is one large frame in a debug build, and the main
    // thread of a Windows process has 1 MiB: every command overflowed there.
    std::thread::Builder::new()
        .stack_size(32 << 20)
        .spawn(run)?
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// Text piped in on stdin. Windows shells send CRLF and may start with a byte order mark; rooms store LF.
fn piped(text: &mut String) -> Result<()> {
    text.clear();
    let mut input = io::stdin().lock();
    let mut line = String::new();
    loop {
        line.clear();
        // Only a final CRLF and a leading mark can shrink this line. Read one more byte to detect overflow.
        let left = 65536 - text.len();
        if (&mut input).take(left as u64 + 5).read_line(&mut line)? == 0 {
            break;
        }
        if text.is_empty() && line.starts_with('\u{feff}') {
            line.remove(0);
        }
        if line.ends_with("\r\n") {
            line.remove(line.len() - 2);
        }
        ensure!(line.len() <= left, "expected at most 65536 bytes of text");
        text.push_str(&line);
    }
    Ok(())
}

fn run() -> Result<()> {
    let mut args = Args::parse();
    ensure!(
        args.issue.is_empty()
            || matches!(
                args.command,
                Cmd::Action(Action::New { .. })
                    | Cmd::Second(_)
                    | Cmd::Offer {
                        op: offer::Op::Preview { .. } | offer::Op::Material { .. }
                    }
            ),
        "Use --issue with new or second"
    );
    if args.advice_goal.is_some() || args.forseti || args.step.is_some() {
        ensure!(
            matches!(args.command, Cmd::Action(_))
                && (args.profile.len() == 1 || args.room_profiles)
                && !args.confirm_review,
            "Forseti requires one profile and a chat or shared challenge"
        );
    }
    if args.confirm_review {
        ensure!(
            matches!(args.command, Cmd::Action(Action::New { .. }))
                && args.send_id.is_some()
                && args.channel_origin.is_some(),
            "expected an existing private review request"
        );
    }
    let followed = |id: &str, own: Option<&str>, names: &[String]| -> Result<_> {
        ensure!(
            args.send_id.is_some() && args.profile.is_empty() && !args.room_profiles,
            "Name the send with --send-id. The recipients come from the advice thread"
        );
        let view = call(&home()?, Action::Show { id: id.into() })?;
        let roles = presets::Config::parse("")?.roles;
        match own {
            Some(answer) => gladsheim_core::forseti::clarify(&view, answer, &roles),
            None => gladsheim_core::forseti::follow(&view, names, &roles),
        }
    };
    let follow = match &args.command {
        Cmd::FollowPlan { id, role } => Some(followed(id, None, role)?),
        Cmd::AnswerForseti { id, answer } => Some(followed(id, Some(answer), &[])?),
        _ => None,
    };
    match follow {
        Some(gladsheim_core::forseti::Follow::Refused(why)) => return print_value(why, args.json),
        Some(gladsheim_core::forseti::Follow::Open(open)) => {
            let (message, profiles, label) = *open;
            args.command = Cmd::Action(message);
            args.profile = profiles;
            args.launch = Some(label);
        }
        None => {}
    }
    if matches!(args.command, Cmd::RoomKeys) {
        return print_value(json!(ui::ROOM_KEYS), args.json);
    }
    if let Cmd::Compatibility { peer } = &args.command {
        let mut blocked = vec![];
        let mut devices = vec![];
        for item in peer {
            let (label, version) = match item.split_once('=') {
                Some((label, version)) => (label.to_owned(), version.to_owned()),
                None => (item.clone(), ask_peer(item)?),
            };
            ensure!(
                !label.trim().is_empty() && !label.chars().any(char::is_control),
                "invalid device name"
            );
            if version != format!("{CURRENT_PROTOCOL}/{SCHEMA}") {
                blocked.push(label.clone());
            }
            devices.push(json!({"device":label,"report":version}));
        }
        let git_ok = std::process::Command::new("git")
            .args(["--no-lazy-fetch", "--version"])
            .output()
            .is_ok_and(|o| o.status.success());
        let note = if !git_ok {
            "Keep the old installation. Install Git 2.45 or later and rerun compatibility."
        } else if blocked.is_empty() {
            "No mismatch among supplied reports. Back up the stopped home before upgrade."
        } else {
            "Keep the old installation for existing discussions. Update listed devices before sharing new work."
        };
        return print_value(
            json!({"device":gladsheim_core::capacity::hostname(),"schema":SCHEMA,"protocol":CURRENT_PROTOCOL,"report":format!("{CURRENT_PROTOCOL}/{SCHEMA}"),"incompatible":blocked,"devices":devices,"git_ready":git_ok, "ready":blocked.is_empty() && git_ok,"guidance":note}),
            args.json,
        );
    }
    let id_field = if args.id_only {
        ensure!(!args.json, "choose --id-only or --json");
        Some(match &args.command {
            Cmd::Action(
                Action::New { .. }
                | Action::ProjectChat { .. }
                | Action::Chat { .. }
                | Action::Topic { .. }
                | Action::Revise { .. },
            ) => "id",
            Cmd::Action(Action::Prompt { .. }) => "job",
            _ => bail!("--id-only requires new, revise or prompt"),
        })
    } else {
        None
    };
    if let Cmd::Skill { operations } = args.command {
        let s = if operations {
            include_str!("../skills/gladsheim-ops/SKILL.md")
        } else {
            include_str!("../skills/gladsheim-review/SKILL.md")
        };
        if args.json {
            println!("{}", json!({"v":1,"data":s}));
        } else {
            print!("{s}")
        }
        return Ok(());
    }
    if let Cmd::Models { provider } = &args.command {
        ensure!(
            env::var_os("GLADSHEIM_JOB").is_none(),
            "requires owner context"
        );
        let models = native::models(provider)?;
        ensure!(!models.is_empty(), "No supported models listed");
        if args.json {
            println!("{}", json!({"v":1,"data":models}));
        } else {
            for model in models {
                let name = model["model"].as_str().unwrap();
                let efforts = model["efforts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>();
                let choices = if efforts.is_empty() {
                    "effort unconfirmed".into()
                } else {
                    efforts.join(", ")
                };
                println!("{provider}:{name}  ({choices})");
            }
        }
        return Ok(());
    }
    if let Cmd::Doctor {
        clients: check,
        paths,
    } = args.command
    {
        let home = home_path()?;
        let mut report = settings::doctor(&home, paths)?;
        if check {
            clients::report(&home, &mut report)?;
        }
        if !args.json {
            settings::show_doctor(&report);
            return Ok(());
        }
        return print_value(report, true);
    }
    let home = home()?;
    match args.command {
        Cmd::Highlights { id } => {
            let view = call(&home, Action::Show { id })?;
            let mut items = gladsheim_core::channel::highlights(&view);
            if args.channel_report {
                let mut scan = gladsheim_core::secrets::Scan::default();
                for (_, _, body) in &mut items {
                    *body = scan.redact("history", body);
                }
            }
            print_value(json!(items), args.json)
        }
        Cmd::ChangeGroup {
            id,
            thread,
            approve,
            name,
        } => {
            let data = offer::change_group(
                &home,
                id,
                thread,
                name,
                approve,
                args.send_id.context("missing send ID")?,
                args.channel_origin,
            )
            .inspect_err(|err| report_problem(err, args.json))?;
            print_value(data, args.json)
        }
        Cmd::RoomKeys
        | Cmd::Compatibility { .. }
        | Cmd::Doctor { .. }
        | Cmd::FollowPlan { .. }
        | Cmd::AnswerForseti { .. } => unreachable!(),
        Cmd::Rescue {
            operation: storage::rescue::Operation::Browse { destination },
        } => {
            ensure!(
                !args.json && io::stdin().is_terminal() && io::stdout().is_terminal(),
                "browse requires a terminal"
            );
            storage::rescue::browse(&home, &destination)
        }
        Cmd::Rescue { operation } => {
            print_value(storage::rescue::run(&home, operation)?, args.json)
        }
        Cmd::Retention(req) => {
            let report = req.run(&home)?;
            if !args.json && report["delete"].is_array() {
                storage::retention::show_preview(&report);
                return Ok(());
            }
            print_value(report, args.json)
        }
        Cmd::Retire { days, approve } => {
            print_value(storage::retire(&home, days, approve)?, args.json)
        }
        Cmd::Backup { destination } => {
            print_value(storage::backup(&home, &destination)?, args.json)
        }
        Cmd::RestoreHome {
            directory,
            sha256,
            destination,
        } => print_value(
            storage::restore(&directory, &sha256, &destination)?,
            args.json,
        ),
        Cmd::Import(selection) => print_value(selection.run(&home)?, args.json),
        Cmd::Knowledge { operation } => print_value(knowledge::run(&home, operation)?, args.json),
        Cmd::Rounds(plan) => print_value(plan.run(&home)?, args.json),
        Cmd::Models { .. } => unreachable!(),
        Cmd::ChatPreview { id, bind_digest } => {
            print_value(channel::preview(&home, id, bind_digest)?, args.json)
        }
        Cmd::Intent { text } => print_value(gladsheim_core::phrases::read(&text), args.json),
        Cmd::Forseti { id, job, answer } => print_value(
            decide::shown(
                &home,
                &call(&home, Action::Show { id })?,
                &presets::Config::parse("")?.roles,
                job.as_deref(),
                answer.as_deref(),
            )?,
            args.json,
        ),
        Cmd::Source { op } => {
            let entries = serde_json::from_value(call(&home, Action::SourceList)?)?;
            print_value(
                gladsheim_core::sources::run(
                    &presets::Config::sources_dir(&home)?,
                    op,
                    entries,
                    |a| call(&home, a),
                )
                .inspect_err(|err| report_problem(err, args.json))?,
                args.json,
            )
        }
        Cmd::Adopt { op } => {
            let entries = serde_json::from_value(call(&home, Action::SourceList)?)?;
            let data = gladsheim_core::adopt::run(op, entries, |a| call(&home, a))?;
            let text = [
                &data["preview"]["summary"],
                &data["handover"]["summary"],
                &data["message"],
            ]
            .into_iter()
            .find_map(Value::as_str);
            let Some(text) = text.filter(|_| !args.json) else {
                return print_value(data, args.json);
            };
            println!("{}", clean(text));
            if let Some(notice) = data["handover"]["secret_notice"].as_str() {
                println!("\n{}", clean(notice));
            }
            if let Some(next) = data["next"].as_str() {
                println!("\nTo approve, run:\n{}", clean(next));
            }
            Ok(())
        }
        Cmd::GithubSnapshot {
            source,
            repo,
            revision,
            reserve_mib,
            approve,
        } => {
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none(),
                "requires owner context"
            );
            let spec = gladsheim_core::github::Source {
                github_snapshot: source,
                path: repo,
                revision,
                reserve_mib,
            };
            let plan = match approve {
                Some(code) => spec.acquire(&code),
                None => spec.preview(),
            }
            .inspect_err(|err| report_problem(err, args.json))?;
            let config = presets::Config::load_for(
                &home,
                Some(home.join(format!("project-{}.toml", plan.project_key))),
            )?;
            let mut data = json!(plan);
            data["defaults"] = json!(config.choices());
            print_value(data, args.json)
        }
        Cmd::Action(Action::Delegate(mut req)) => {
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none(),
                "requires owner context"
            );
            if req.task == "-" {
                piped(&mut req.task)?;
            }
            req.repo = std::path::absolute(req.repo)?;
            req.root = env::var_os("GLADSHEIM_WORK")
                .map(std::path::absolute)
                .transpose()?;
            let data =
                delegate::run(&home, req).inspect_err(|err| report_problem(err, args.json))?;
            if args.json {
                return print_value(data, true);
            }
            println!("{}", clean(&delegate::text(&data).replace('\t', "    ")));
            Ok(())
        }
        Cmd::Second(mut req) => {
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none(),
                "requires owner context"
            );
            if req.question == "-" {
                piped(&mut req.question)?;
            }
            let data = second::run(&home, req, &args.issue)
                .inspect_err(|err| report_problem(err, args.json))?;
            if args.json {
                return print_value(data, true);
            }
            println!("{}", clean(&second::text(&data).replace('\t', "    ")));
            Ok(())
        }
        Cmd::Offer { op } => {
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none(),
                "requires owner context"
            );
            let data = offer::run(&home, op, &args.issue)
                .inspect_err(|err| report_problem(err, args.json))?;
            print_value(data, args.json)
        }
        Cmd::Defaults {
            global,
            repo,
            seats,
            source,
            reset,
            mut expect,
            mut expect_home,
            approve,
            preview,
        } => {
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none(),
                "requires owner context"
            );
            if reset {
                let dir = repo.as_deref().context("name the project with --repo")?;
                let project = settings::project_for(&home, dir)?;
                if preview || approve.is_some() {
                    // The code covers everything shown: the project, its own values
                    // and digest, and the home values that take over.
                    let own = shown_defaults(&home, Some(project.clone()))?;
                    let base = shown_defaults(&home, None)?;
                    if own["source"] != "project" {
                        return print_value(json!({"reset":false,"now":base}), args.json);
                    }
                    let code = rounds::digest(&json!([project, own, base]))?[..10].to_owned();
                    if approve.as_ref() != Some(&code) {
                        return print_value(
                            json!({"reset":false,"project":own,"home":base,"approve":code,
                                "changed":approve.is_some()}),
                            args.json,
                        );
                    }
                    let file = |v: &Value| Some(v["file"].as_str().unwrap_or_default().to_owned());
                    (expect, expect_home) = (file(&own), file(&base));
                }
                // R17: the home settings that take over are the previewed, valid ones,
                // checked before the move and again after it.
                let home_ok = || -> Result<bool> {
                    presets::Config::load_for(&home, None)?;
                    Ok(expect_home.as_deref().is_none_or(|want| {
                        settings::digest(&home.join("config.toml"))
                            .ok()
                            .flatten()
                            .unwrap_or_default()
                            == want
                    }))
                };
                ensure!(
                    home_ok()?,
                    "Home settings changed since the preview. Nothing reset"
                );
                let backup = settings::reset_at(&home, &project, expect.as_deref())?;
                if !home_ok().unwrap_or(false) {
                    if let Some(archive) = &backup {
                        settings::put_back(archive, &project)?;
                    }
                    bail!("Home settings changed during the reset. Nothing reset");
                }
                let config = presets::Config::load_for(&home, None)?;
                return print_value(
                    json!({"reset": backup.is_some(), "backup": backup, "now": config.choices()}),
                    args.json,
                );
            }
            if let (Some(source), Some(seats)) = (&source, &seats) {
                return print_value(offer::defaults(&home, source, seats)?, args.json);
            }
            let path = match repo {
                Some(dir) => Some(settings::project_for(&home, &dir)?),
                None if global => None,
                None => settings::project_path(&home).ok(),
            };
            if let Some(seats) = seats {
                let config = presets::Config::load_for(&home, path)?;
                return print_value(offer::recipients(&config, &seats)?, args.json);
            }
            print_value(shown_defaults(&home, path)?, args.json)
        }
        Cmd::Configure {
            project,
            reset,
            import_room,
        } => {
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none() && !args.json,
                "interactive owner command"
            );
            if reset {
                return settings::reset(&home);
            }
            if let Some(path) = import_room {
                return settings::adopt(&home, &path);
            }
            settings::edit(&home, project)
        }
        Cmd::Setup => {
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none() && !args.json,
                "interactive owner command"
            );
            settings::setup(&home)
        }
        Cmd::Excerpt {
            session,
            message,
            lines,
            block,
            approve,
        } => {
            use sha2::{Digest, Sha256};
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none(),
                "requires owner context"
            );
            let (question, origin) = native::excerpt(&session, message, block, &lines)?;
            let repo = gladsheim_core::repository_root(&env::current_dir()?)?;
            let revision = gladsheim_core::resolve_commit(&repo, "HEAD")?;
            let payload = json!([
                session, message, block, lines, question, repo, revision, origin
            ]);
            let digest = format!("{:x}", Sha256::digest(payload.to_string()));
            let v = if let Some(approval) = approve {
                ensure!(digest == approval, "preview changed or approval failed");
                call(
                    &home,
                    Action::New {
                        test: None,
                        test_sources: None,
                        template: None,
                        criteria: None,
                        question,
                        repo,
                        revision,
                        base: None,
                        root: env::var_os("GLADSHEIM_WORK")
                            .map(PathBuf::from)
                            .map(|p| p.canonicalize())
                            .transpose()?,
                        budget: 4,
                        seconds: 3600,
                        checkpoints: gladsheim_core::Mode::Off,
                        reviewer: vec![],
                        setup: Some(Box::new(gladsheim_core::meeting::Setup {
                            prior_context: Some(origin),
                            ..Default::default()
                        })),
                    },
                )?
            } else {
                json!({"preview":question,"prior_context":origin,"recipients":["A","B"],"sha256":digest,"repo":repo,"revision":revision})
            };
            if args.json {
                println!("{}", json!({"v":1,"data":v}))
            } else {
                println!("{}", serde_json::to_string_pretty(&v)?)
            }
            Ok(())
        }
        Cmd::Up => {
            let v = up(&home, false)?;
            if args.json {
                println!("{}", json!({"v":1,"data":v}))
            } else {
                println!("{}", v)
            }
            Ok(())
        }
        Cmd::Skill { .. } => unreachable!(),
        Cmd::Engine { enable_native } => {
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none(),
                "requires owner context"
            );
            engine(&home, enable_native)
        }
        Cmd::Recover { job, mode, ended } => {
            let result = if ended {
                call(&home, Action::ConfirmEnded { job })?
            } else {
                native::evidence(&home, call(&home, Action::Trace { job })?, &mode)
            };
            if args.json {
                println!("{}", json!({"v":1,"data":result}))
            } else {
                println!("{}", serde_json::to_string_pretty(&result)?)
            }
            Ok(())
        }
        Cmd::Turn {
            id,
            seat,
            seconds,
            follow,
            all,
        } => {
            let start = std::time::Instant::now();
            let limit = Duration::from_secs(seconds.into());
            let mut seen = std::collections::HashSet::new();
            let mut claimed = false;
            let mut primed = false;
            // ponytail: polls once a second; an engine subscription when rooms get busy.
            loop {
                let hear = Action::Hear {
                    id: id.clone(),
                    seat: seat.clone(),
                };
                let view = match call(&home, hear) {
                    // A watcher outlives an engine restart.
                    Err(e) if follow && claimed && transient_poll_error(&e) => {
                        std::thread::sleep(Duration::from_secs(1));
                        continue;
                    }
                    view => view?,
                };
                ensure!(
                    matches!(view["phase"].as_str(), Some("blind" | "open")),
                    "room closed"
                );
                let participant = view["participants"]
                    .as_array()
                    .and_then(|all| all.iter().find(|p| p["seat"] == seat))
                    .context("unknown seat")?;
                let held = participant["session"] == true;
                ensure!(!claimed || held, "The owner released this seat.");
                // Bind a seat taken by a client that did not supply an ID.
                if !std::mem::replace(&mut claimed, true)
                    && (all
                        || !held
                        || (participant["identified"] != true && session_id().is_some()))
                {
                    call(
                        &home,
                        Action::Seat {
                            id: id.clone(),
                            seat: seat.clone(),
                            release: false,
                            session: session_id(),
                        },
                    )?;
                }
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_secs();
                let ready = view["jobs"].as_array().and_then(|jobs| {
                    jobs.iter().find(|j| {
                        j["seat"] == seat.as_str()
                            && j["state"] == "ready"
                            && view["paused"] == false
                            && view["remaining"].as_i64().is_some_and(|n| n > 0)
                            && view["deadline"].as_u64().is_some_and(|limit| limit > now)
                    })
                });
                if let Some(job) = ready.and_then(|j| j["job"].as_str())
                    && seen.insert(job.to_owned())
                {
                    if follow {
                        println!(
                            "{}",
                            json!({"room":id,"job":job,"question":ready.map(|j| &j["question"])})
                        );
                        io::stdout().flush()?;
                    } else {
                        let turn = call(
                            &home,
                            Action::Prompt {
                                id: id.clone(),
                                seat: seat.clone(),
                            },
                        )?;
                        if args.json {
                            println!("{}", json!({"v":1,"data":turn}));
                        } else {
                            // A new message can have replaced the job seen above.
                            let job = turn["job"].as_str().context("missing job")?;
                            println!(
                                "JOB {job}\n\n{}\n\nAnswer with: gladsheim reply {job} -   (text on stdin)\nThen wait for the next turn: gladsheim turn {id} {seat}\nTell the room something without being asked: gladsheim report {id} {seat} -\nLater turns list only what is new since your answer. Add --all to repeat the whole history.",
                                clean(turn["prompt"].as_str().unwrap_or_default())
                            );
                        }
                        return Ok(());
                    }
                }
                // A watcher also hears what others address to this seat without a turn.
                if follow {
                    let people: Vec<(String, String)> =
                        serde_json::from_value(view["recipients"].clone())?;
                    for j in view["jobs"].as_array().into_iter().flatten() {
                        if j["shared"] != true {
                            continue;
                        }
                        let (Some(answer), Some(from)) = (j["answer"].as_str(), j["seat"].as_str())
                        else {
                            continue;
                        };
                        if !seen.insert(format!("answer:{}", j["job"])) || !primed {
                            continue;
                        }
                        let notes = gladsheim_core::mention::parse(answer, &people, from);
                        // Delivery grants turns in paragraph order until the limit is reached.
                        let declined = j["unasked"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|s| **s == seat)
                            .count();
                        let mut questions = notes
                            .iter()
                            .filter(|(to, ask, _)| to == &seat && *ask)
                            .count();
                        for (to, ask, body) in notes {
                            if to != seat {
                                continue;
                            }
                            if ask {
                                questions -= 1;
                                if questions >= declined {
                                    continue;
                                }
                            }
                            let name = people.iter().find(|(s, _)| s == from);
                            println!(
                                "{}",
                                json!({"room":id,"note":{"from":name.map(|(_, l)| l),"text":body,"limit_reached":ask}})
                            );
                            io::stdout().flush()?;
                        }
                    }
                    primed = true;
                }
                ensure!(
                    follow || start.elapsed() < limit,
                    "No turn within {seconds} seconds. The seat stays taken. To give it back, run gladsheim seat {id} {seat} --release"
                );
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        Cmd::Reply { job, mut text } => {
            if text == "-" {
                piped(&mut text)?;
            }
            let result = call(&home, Action::Respond { job, text })?;
            if args.json {
                println!("{}", json!({"v":1,"data":result}))
            } else {
                println!("answer recorded")
            }
            Ok(())
        }
        Cmd::Wait { id, seconds } => {
            let start = std::time::Instant::now();
            let limit = Duration::from_secs(seconds.into());
            loop {
                let view = call(&home, Action::Show { id: id.clone() })?;
                let jobs = view["jobs"].as_array().context("missing jobs")?;
                ensure!(
                    matches!(view["phase"].as_str(), Some("blind" | "open" | "decided")),
                    "review closed"
                );
                let alerts = &view["current_limits"];
                if jobs.iter().any(|j| j["state"] == "uncertain") && alerts.is_array() {
                    if args.json {
                        println!("{}", json!({"v":1,"error":"uncertain","limits":alerts}));
                    }
                    provider_limits::report(alerts);
                }
                ensure!(
                    !jobs.iter().any(|j| j["state"] == "uncertain"),
                    "uncertain delivery, inspect with gladsheim recover JOB and use gladsheim pass JOB if no answer arrived"
                );
                let first = gladsheim_core::limits::round_start(
                    jobs,
                    view["participants"].as_array().map_or(0, Vec::len),
                );
                for (i, job) in jobs.iter().enumerate() {
                    if (job["not_sent"].is_object()
                        || i >= first
                            && job["repeated"] != true
                            && (job["failure"].is_string() || job["login_required"] == true))
                        && let Some(message) = clients::outcome(job)
                    {
                        let error = if job["not_sent"].is_object() {
                            "not_sent"
                        } else {
                            "no_answer"
                        };
                        if args.json {
                            println!(
                                "{}",
                                json!({"v":1,"error":error,"job":job["job"],"message":message,"limits":alerts})
                            );
                        }
                        provider_limits::report(alerts);
                        bail!("{message}")
                    }
                }
                ensure!(view["paused"] == false, "review paused");
                if !jobs.is_empty() && jobs.iter().all(|j| j["state"] == "done") {
                    // A report of a session answers no question.
                    let answers = jobs
                        .iter()
                        .filter(|j| {
                            j["omission"].is_null() && !gladsheim_core::mention::is_report(j)
                        })
                        .count();
                    if args.json {
                        let mut data = json!({"id":id,"phase":view["phase"],"completed":answers});
                        if alerts.is_array() {
                            data["limits"] = alerts.clone();
                        }
                        println!("{}", json!({"v":1,"data":data}));
                    } else {
                        provider_limits::report(alerts);
                        println!(
                            "{} answers complete ({})",
                            answers,
                            view["phase"].as_str().unwrap_or_default()
                        );
                    }
                    return Ok(());
                }
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_secs();
                ensure!(
                    view["project_test"]["running"] == true
                        || now < view["deadline"].as_u64().context("missing deadline")?,
                    "review expired"
                );
                let remaining = limit.saturating_sub(start.elapsed());
                ensure!(!remaining.is_zero(), "wait timed out, review unchanged");
                std::thread::sleep(remaining.min(Duration::from_millis(500)));
            }
        }
        Cmd::Pair { id, a, b } => {
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none(),
                "requires owner context"
            );
            let view = call(&home, Action::Show { id })?;
            let result = run_pair(&home, &view, &a, &b)?;
            if args.json {
                println!("{}", json!({"v":1,"data":result}))
            } else {
                println!("{}", serde_json::to_string_pretty(&result)?)
            }
            Ok(())
        }
        Cmd::VerifySnapshot {
            job,
            directory,
            sha256,
        } => {
            let receipt = parse_receipt(directory, &sha256)?;
            let checkout = call(&home, Action::Checkout { job: job.clone() })?;
            let src = Path::new(checkout["path"].as_str().context("missing checkout")?);
            ensure!(
                src.join(".git").symlink_metadata()?.file_type().is_dir(),
                "missing Git metadata"
            );
            ensure!(
                receipt.matches_source(src)?,
                "checkout differs from snapshot"
            );
            output_receipt(args.json, json!({"job":job,"worktree_matches":true}))
        }
        Cmd::Snapshot { job, destination } => {
            let checkout = call(&home, Action::Checkout { job: job.clone() })?;
            let src = Path::new(checkout["path"].as_str().context("missing checkout")?);
            ensure!(
                src.join(".git").symlink_metadata()?.file_type().is_dir(),
                "missing Git metadata"
            );
            let receipt = gladsheim_core::snapshot::save(src, &destination)?;
            let digest = receipt
                .manifest_sha256
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            let result = json!({"job":job,"directory":receipt.directory,"sha256":digest,"base_revision":checkout["revision"]});
            output_receipt(args.json, result)
        }
        Cmd::Restore {
            directory,
            sha256,
            destination,
        } => {
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none(),
                "requires owner context"
            );
            let receipt = parse_receipt(directory, &sha256)?;
            let restored = receipt.restore(&destination)?;
            output_receipt(args.json, json!({"directory":restored}))
        }
        Cmd::Room {
            review,
            enable_native,
            share_reply,
        } => {
            ensure!(
                env::var_os("GLADSHEIM_JOB").is_none(),
                "requires owner context"
            );
            ensure!(
                io::stdout().is_terminal() && io::stdin().is_terminal(),
                "room requires a terminal"
            );
            up(&home, enable_native)?;
            if enable_native {
                ensure!(
                    request(&home, Action::List)?.1,
                    "A manual engine is already running. Finish its work before gladsheim shutdown, or choose another GLADSHEIM_HOME."
                );
            }
            if let Some(job) = share_reply {
                call(&home, Action::ShareReply { job })?;
            }
            ui::watch(&home, None, true, review).map(|_| ())
        }
        Cmd::Attach => ui::watch(&home, None, false, None).map(|_| ()),
        Cmd::DemoChoice { step } => {
            let key = ui::watch(&home, Some(step), false, None)?;
            eprintln!("{key}");
            Ok(())
        }
        Cmd::Action(mut cmd) => {
            if let Action::Voice(req) = &mut cmd {
                ensure!(
                    args.profile.is_empty(),
                    "Use voice ROOM --client provider:model:effort"
                );
                if std::mem::take(&mut args.room_profiles) {
                    let view = call(&home, Action::Show { id: req.id.clone() })?;
                    let known = view["launch"]["pair"].as_array();
                    ensure!(
                        known.is_some_and(|pair| pair
                            .iter()
                            .any(|p| p.as_str() == req.profile.as_deref())),
                        "This client is not a recipient of the room"
                    );
                }
                req.preview = req.guard.is_none();
                ensure!(
                    req.preview == args.send_id.is_none(),
                    "Preview first without --send-id. Then supply both --send-id and --guard."
                );
                if !req.preview {
                    args.profile.push(
                        req.profile
                            .clone()
                            .context("Repeat the previewed --client when sending")?,
                    );
                }
            }
            match &mut cmd {
                Action::Work {
                    id,
                    command: gladsheim_core::work::Command::Answer { expected, .. },
                } if expected.is_none() => {
                    let order = call(
                        &home,
                        Action::Work {
                            id: id.clone(),
                            command: gladsheim_core::work::Command::Status,
                        },
                    )?;
                    *expected = order["result"]["answer_stamp"].as_str().map(String::from);
                }
                Action::Brief { cwd, .. }
                | Action::JobStatus { cwd, .. }
                | Action::Propose { cwd, .. }
                | Action::Note { cwd, .. } => *cwd = env::current_dir()?.canonicalize()?,
                Action::Recheck(r) => {
                    if args.send_id.is_some() && args.profile.is_empty() {
                        args.profile.extend(r.client.clone());
                    }
                    if let Some(repo) = &mut r.repo {
                        *repo = std::path::absolute(&*repo)?;
                    }
                }
                Action::New { repo, root, .. }
                | Action::ProjectChat { repo, root, .. }
                | Action::Revise { repo, root, .. } => {
                    *repo = repo
                        .canonicalize()
                        .with_context(|| format!("No such repository: {}", repo.display()))?;
                    if root.is_none() {
                        *root = env::var_os("GLADSHEIM_WORK").map(PathBuf::from)
                    }
                    if let Some(r) = root {
                        *r = std::path::absolute(&*r)?;
                    }
                }
                Action::Chat { root, .. }
                | Action::Continue { root, .. }
                | Action::Topic { root, .. } => {
                    *root = root
                        .take()
                        .or_else(|| env::var_os("GLADSHEIM_WORK").map(PathBuf::from))
                        .map(std::path::absolute)
                        .transpose()?;
                    if let Action::Chat {
                        question: brief, ..
                    }
                    | Action::Topic { brief, .. } = &mut cmd
                        && brief == "-"
                    {
                        piped(brief)?;
                    }
                }
                Action::Seat {
                    session: session @ None,
                    ..
                } => *session = session_id(),
                Action::Stopped { session } if session == "-" => {
                    piped(session)?;
                    let hook: Value = serde_json::from_str(session)?;
                    *session = hook["session_id"].as_str().unwrap_or_default().into();
                }
                Action::Answer { text, .. } | Action::Report { text, .. } if text == "-" => {
                    piped(text)?
                }
                _ => {}
            }
            if let Action::New {
                test: Some(stamp),
                revision,
                repo,
                ..
            }
            | Action::ProjectChat {
                test: Some(stamp),
                revision,
                repo,
                ..
            } = &mut cmd
                && stamp.is_empty()
            {
                *revision = gladsheim_core::resolve_commit(repo, revision)?;
                let preview = call(
                    &home,
                    Action::ProjectTest {
                        revision: revision.clone(),
                    },
                )?;
                eprintln!(
                    "{}",
                    preview["preview"]
                        .as_str()
                        .context("missing test preview")?
                );
                *stamp = preview["stamp"]
                    .as_str()
                    .context("missing test permission")?
                    .into();
            }
            if let Action::New {
                repo,
                reviewer,
                template,
                criteria,
                setup,
                ..
            } = &mut cmd
            {
                if let Some(name) = template.take() {
                    let seats = if reviewer.is_empty() {
                        2
                    } else {
                        reviewer.len()
                    };
                    let project = settings::project_for(&home, repo)?;
                    let chosen =
                        presets::Config::load_for(&home, Some(project))?.review(&name, seats)?;
                    if let Some(guide) = args.guide.take() {
                        ensure!(
                            guide == format!("{name}={}", rounds::digest(&json!(chosen))?),
                            "The review template changed. Preview it again."
                        );
                    }
                    *setup = Some(Box::new(chosen));
                }
                if let Some(value) = criteria.take() {
                    setup.get_or_insert_with(Default::default).criteria = Some(value);
                }
            }
            if !args.role.is_empty() {
                let Action::Chat {
                    setup,
                    members,
                    advice: false,
                    brainstorm: false,
                    ..
                } = &mut cmd
                else {
                    bail!("roles apply to a new chat");
                };
                ensure!(
                    setup.is_none() && members.is_empty() && args.role.len() == args.profile.len(),
                    "name one built-in role per participant"
                );
                let known = presets::Config::parse("")?.roles;
                let chosen = gladsheim_core::meeting::Setup::named(&args.role, &known)?;
                if args.role.len() != 2 {
                    members.extend(
                        gladsheim_core::participants::SEATS[..args.role.len()]
                            .iter()
                            .map(|s| s.to_uppercase()),
                    );
                }
                *setup = Some(Box::new(chosen));
            }
            if let Some(goal) = args.advice_goal {
                let Action::Chat {
                    question,
                    members,
                    root,
                    brainstorm: false,
                    setup: None,
                    ..
                } = &cmd
                else {
                    bail!("role advice requires a new chat");
                };
                ensure!(members.is_empty(), "role advice runs alone");
                let clarified = match &args.clarified[..] {
                    [question, answer] => Some((question.as_str(), answer.as_str())),
                    _ => None,
                };
                cmd = gladsheim_core::forseti::opening_request(
                    &gladsheim_core::forseti::thought(question, &goal),
                    clarified,
                    args.advice_seats.unwrap_or(2),
                    &presets::Config::parse("")?.roles,
                    root.clone(),
                )?;
            }
            if args.forseti {
                let Action::Challenge {
                    id,
                    seat,
                    question,
                    shared_context: true,
                    criterion: false,
                    after: Some(after),
                } = &cmd
                else {
                    bail!("moderation requires a shared challenge bound to the latest reply");
                };
                let view = decide::as_of(call(&home, Action::Show { id: id.clone() })?, after);
                let request = gladsheim_core::forseti::moderation(&view, seat, Some(question))?;
                ensure!(
                    matches!(&request, Action::Challenge { after: latest, .. } if latest.as_ref() == Some(after)),
                    "Conversation changed. Check the latest replies before sending."
                );
                cmd = request;
            }
            if let (Some(mode), Action::Challenge { id, .. }) = (args.step, &cmd) {
                let view = call(&home, Action::Show { id: id.clone() })?;
                use gladsheim_core::forseti::choices::Move;
                match decide::request(&home, view, &cmd, mode)? {
                    Move::Step(action) => cmd = *action,
                    Move::Stop(done) => return print_value(done, args.json),
                }
            } else if args.step.is_some() {
                bail!("a decision step requires a shared challenge");
            }
            if let Some(version) = args.group_version {
                let groups = call(&home, Action::Lineups)?;
                cmd = cmd.with_lineup(&groups, &version, &args.profile, &args.group_swap)?;
            }
            let mut issue_scan = gladsheim_core::secrets::Scan::default();
            if let Action::New { setup, .. } = &mut cmd
                && !args.issue.is_empty()
            {
                let plan = setup.get_or_insert_with(Default::default);
                gladsheim_core::sources::attach_issues(plan, &args.issue)?;
                for s in &plan.sources {
                    issue_scan.inspect(&s.label, &s.text);
                    if !args.json {
                        eprintln!(
                            "{} · {}",
                            s.label,
                            s.text.lines().next().unwrap_or_default()
                        );
                    }
                }
                if !args.json {
                    eprintln!("{}", issue_scan.notice());
                }
            }
            if let Some(guide) = &args.guide {
                match &mut cmd {
                    Action::Discuss { guide: g, .. } => *g = Some(guide.clone()),
                    _ => bail!("Use --guide with discuss or new --template"),
                }
            }
            // Continue and linked are their own retry-safe requests: the approval
            // code is the send ID. Profiles and the bridge come from the caller.
            let follow_up = matches!(cmd, Action::Continue { .. } | Action::Linked { .. });
            let assignment = match &cmd {
                // Status keeps the whole record: diff, test output and checkout path.
                Action::Work {
                    id,
                    command: gladsheim_core::work::Command::Accept { .. },
                } => Some(id.clone()),
                _ => None,
            };
            match &mut cmd {
                Action::Continue {
                    profiles, scope, ..
                } => {
                    *profiles = args.profile.clone();
                    *scope = args.channel_origin.clone();
                }
                Action::Linked { scope, .. } => *scope = args.channel_origin.clone(),
                _ => (),
            }
            if args.room_profiles {
                ensure!(args.send_id.is_some(), "Name the send with --send-id");
                let (id, seat) = match &cmd {
                    Action::Discuss { id, .. } => (id, None),
                    Action::Challenge { id, seat, .. } | Action::Check { id, seat, .. } => {
                        (id, Some(seat.as_str()))
                    }
                    _ => bail!("--room-profiles applies to a follow-up in a room"),
                };
                let view = call(&home, Action::Show { id: id.clone() })?;
                args.profile = gladsheim_core::launch::recipients_or(&view, seat, || {
                    Ok(presets::Config::load_for(&home, None)?.profile("a", String::new()))
                })?;
            }
            if let Some(token) = args.send_id.filter(|_| !follow_up) {
                let submission = Box::new(gladsheim_core::send::Submission {
                    mattermost: args.channel_origin,
                    token,
                    message: cmd,
                    profiles: args.profile,
                    resume: None,
                    label: args.launch.unwrap_or_default(),
                });
                cmd = if args.confirm_review {
                    Action::ConfirmReview(submission)
                } else {
                    Action::Send(submission)
                };
            }
            let setup_preview = matches!(cmd, Action::RoomSetup { .. });
            let report = match &cmd {
                Action::Adr { .. } => Some("ADR"),
                Action::ReadingCopy { .. } | Action::Export { .. } => Some("export"),
                _ => None,
            };
            let history = args.channel_report
                && matches!(
                    cmd,
                    Action::CatchUp { through: None, .. }
                        | Action::Compare { .. }
                        | Action::Show { .. }
                        | Action::Why { .. }
                );
            let review = matches!(cmd, Action::CatchUp { .. });
            let tally = matches!(cmd, Action::Tally { .. });
            let mut data = call(&home, cmd).inspect_err(|err| {
                if args.json
                    && let Some(problem) = err.downcast_ref::<gladsheim_core::capacity::Problem>()
                {
                    println!("{}", json!({"v":1,"workspace_problem":problem}));
                }
            })?;
            if !args.issue.is_empty() {
                issue_scan.preview(&mut data);
            }
            if history {
                let mut scan = gladsheim_core::secrets::Scan::default();
                if data.is_string() {
                    scan.field("history", &mut data);
                }
                if review {
                    // A review without its own question sends the one of its room.
                    scan.field("history", &mut data["question"]);
                }
                for list in ["new", "points"] {
                    for item in data
                        .get_mut(list)
                        .and_then(Value::as_array_mut)
                        .into_iter()
                        .flatten()
                    {
                        scan.fields("history", item);
                    }
                }
            }
            if setup_preview {
                let mut data = data;
                let mut scan = gladsheim_core::secrets::Scan::default();
                for source in data["sources"].as_array_mut().into_iter().flatten() {
                    // Findings name the source, so mask the name first.
                    scan.field("source name", &mut source["label"]);
                    let name = source["label"].as_str().unwrap_or("source").to_owned();
                    scan.field(&name, &mut source["text"]);
                }
                for (name, value) in data.as_object_mut().into_iter().flatten() {
                    if name != "sources" {
                        scan.fields(name, value);
                    }
                }
                scan.preview(&mut data);
                return print_value(data, args.json);
            }
            if args.channel_report
                && let Some(file) = report
            {
                let mut scan = gladsheim_core::secrets::Scan::default();
                let mut out =
                    json!({"text":scan.redact(file,data.as_str().context("Missing report")?)});
                scan.preview(&mut out);
                return print_value(out, args.json);
            }
            if !args.json {
                eprint!("{}", clean(&provider_limits::scheduled(&data)));
                provider_limits::report(&data["current_limits"]);
                provider_limits::report(&data["limits"]);
            }
            if data["rejected"].is_number() && data["code"].is_string() && !args.json {
                let message = format!(
                    "{}\n{}\n{}\n{}\n{}\nRepeat with --approve {} within ten minutes.",
                    data["secret_notice"].as_str().unwrap_or_default(),
                    data["question"].as_str().unwrap_or_default(),
                    data["preview"].as_str().unwrap_or_default(),
                    data["revision"].as_str().unwrap_or_default(),
                    data["context"].as_str().unwrap_or_default(),
                    data["code"].as_str().unwrap_or_default()
                );
                ensure!(id_field.is_none(), "{}", clean(&message));
                println!("{}", clean(&message));
            } else if let Some(key) = id_field {
                println!(
                    "{}",
                    uuid::Uuid::parse_str(data[key].as_str().context("missing ID")?)?
                );
            } else if args.json {
                println!("{}", json!({"v":1,"data":data}))
            } else if tally {
                print!("{}", clean(&tally::text(&data)));
            } else if let Some(code) = data["approve"]
                .as_str()
                .filter(|_| data["points"].is_array() && data["seat"].is_string())
            {
                println!(
                    "Preview · {} · one turn · quoted material only\n{}",
                    data["seat"].as_str().unwrap().to_uppercase(),
                    clean(data["secret_notice"].as_str().unwrap_or_default())
                );
                for point in data["points"].as_array().into_iter().flatten() {
                    println!(
                        "P{} · {}\n{}",
                        point["number"],
                        clean(point["question"].as_str().unwrap_or_default()),
                        clean(point["excerpt"].as_str().unwrap_or_default())
                    );
                    if let Some(other) = point["opposing"].as_str() {
                        println!("{}", clean(other));
                    }
                }
                println!("Repeat with --approve {code} within ten minutes.");
            } else if let Some(prompt) = data["voice"]["prompt"].as_str() {
                let proof = &data["voice"];
                println!(
                    "{}",
                    clean(proof["secret_notice"].as_str().unwrap_or_default())
                );
                if let Some(w) = proof["warning"].as_str() {
                    println!("{w}");
                }
                println!(
                    "Preview · {} · one fresh client · one turn\n{}",
                    clean(proof["profile"].as_str().unwrap_or_default()),
                    clean(prompt)
                );
                if let Some(sha) = proof["revision"].as_str() {
                    println!("Read-only Git checkout and history at {sha}");
                }
                println!(
                    "Nothing sent. To send, repeat with --send-id ID before voice and --client {} --guard {} before the task.",
                    clean(proof["profile"].as_str().unwrap_or_default()),
                    proof["guard"].as_str().unwrap_or_default()
                );
            } else if let Some(text) = data["text"].as_str().filter(|_| follow_up) {
                println!("{}", clean(text));
                if let Some(code) = data["code"].as_str() {
                    println!(
                        "Nothing was opened or started. To open it, repeat the command with --approve {code} within ten minutes. To cancel, repeat it with --cancel."
                    );
                }
                if let Some(room) = data["room"]["id"].as_str() {
                    println!("Room {room}");
                }
                if let Some(notice) = data["room"]["notice"].as_str() {
                    println!("{}", clean(notice));
                }
            } else if let Some(s) = data.as_str() {
                println!("{}", clean(s))
            } else if let (Some(id), Some(text), Some(stamp)) =
                (assignment, data["summary"].as_str(), data["stamp"].as_str())
            {
                let state = data["state"].as_str().unwrap_or("unknown");
                println!("{}\n\nState: {state}\nStamp: {stamp}", clean(text));
                if state == "accepted" && data["result"]["adopted"].is_null() {
                    println!("To take it into your project: gladsheim adopt branch {id}");
                }
            } else {
                println!("{}", serde_json::to_string_pretty(&data)?);
                if let Some(table) = data["criterion_table"].as_str() {
                    println!("{}", clean(table));
                }
            }
            Ok(())
        }
    }
}

/// The defaults in effect for this project file, or for the home without one.
fn shown_defaults(home: &Path, path: Option<PathBuf>) -> Result<Value> {
    // The digest of the file in effect binds a reset to what was shown (M10, N22):
    // the project file, or the home config for --global and projects without one.
    let source = match &path {
        Some(p) if p.try_exists()? => p.clone(),
        _ => home.join("config.toml"),
    };
    // Digest and shown values come from the same version of the file (R17).
    let file = settings::digest(&source)?;
    let config = presets::Config::load_for(home, path)?;
    ensure!(
        settings::digest(&source)? == file,
        "Settings changed while reading. Show them again"
    );
    let mut out = json!(config.choices());
    out["file"] = json!(file);
    out["roles"] = json!(config.roles.iter().map(|r| &r.name).collect::<Vec<_>>());
    out["knowledge"] = json!(config.knowledge);
    Ok(out)
}

/// Space or access problems reach a surface as data, not only as text.
fn report_problem(err: &anyhow::Error, json: bool) {
    if json && let Some(problem) = err.downcast_ref::<gladsheim_core::capacity::Problem>() {
        println!("{}", json!({"v":1,"workspace_problem":problem}));
    }
}

fn print_value(data: Value, json: bool) -> Result<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(&if json {
            json!({"v":1,"data":data})
        } else {
            data
        })?
    );
    Ok(())
}

#[test]
fn isolation_allows_assignment_controls() {
    use gladsheim_core::work::Command::*;
    let allowed = |command| {
        check_isolation(
            &Action::Work {
                id: "r".into(),
                command,
            },
            &json!("isolated"),
        )
        .is_ok()
    };
    for cmd in [Status, History, Pause, Cancel { stamp: "x".into() }] {
        assert!(allowed(cmd));
    }
    assert!(allowed(ResumeWith(gladsheim_core::continuation::Options {
        cancel: true,
        at_reset: false
    })));
    assert!(!allowed(ResumeWith(
        gladsheim_core::continuation::Options {
            cancel: false,
            at_reset: true
        }
    )));
    let room = |cancel| {
        let reset = gladsheim_core::continuation::Options {
            cancel,
            at_reset: !cancel,
        };
        let id = "r".into();
        check_isolation(&Action::ResumeWith { id, reset }, &json!("isolated")).is_ok()
    };
    assert!(room(true) && !room(false));
    assert!(!allowed(Resume));
    assert!(!allowed(Approve { stamp: "x".into() }));
}

#[test]
fn text_keeps_tabs() {
    assert_eq!(clean("\tmake\na\tb\x1b"), "\tmake\na\tb");
}

#[test]
fn timeout_warns_about_room_creation() {
    struct Timeout;
    impl Read for Timeout {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::WouldBlock.into())
        }
    }
    assert!(
        read(&mut Timeout, 100_000_000)
            .unwrap_err()
            .to_string()
            .contains("gladsheim list")
    );
}

#[test]
fn incomplete_poll_is_transport_failure() {
    for kind in [io::ErrorKind::ConnectionReset, io::ErrorKind::BrokenPipe] {
        assert!(transient_poll_error(&io::Error::from(kind).into()));
    }
    assert!(!transient_poll_error(&anyhow::anyhow!("room closed")));
    let err = read(&mut &b"{\"v\":"[..], 100).unwrap_err();
    assert_eq!(
        err.downcast_ref::<io::Error>().map(io::Error::kind),
        Some(io::ErrorKind::UnexpectedEof)
    );
    assert!(transient_poll_error(&err));
    assert!(!read(&mut &b"bad\n"[..], 100).unwrap_err().is::<io::Error>());
}
