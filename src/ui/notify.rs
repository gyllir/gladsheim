//! No user, project or model text leaves the room.
#[derive(Default)]
pub(super) struct Monitor(Option<String>, Option<(String, usize)>);
impl Monitor {
    pub fn completed(&mut self, room: Option<&str>, running: bool) -> bool {
        let finished = !running && room.is_some() && self.0.as_deref() == room;
        self.0 = room.filter(|_| running).map(str::to_owned);
        finished
    }
    /// A session in the shown room spoke up by itself.
    pub fn reported(&mut self, room: Option<&str>, count: usize) -> bool {
        let new = self
            .1
            .as_ref()
            .is_some_and(|(id, n)| Some(id.as_str()) == room && count > *n);
        self.1 = room.map(|id| (id.to_owned(), count));
        new
    }
}
pub(super) fn desktop() {
    use std::process::{Command, Stdio};
    // Over SSH the desktop is elsewhere. The terminal's bell travels along.
    if std::env::var_os("SSH_CONNECTION").is_some() {
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = out.write_all(b"\x07").and_then(|()| out.flush());
        return;
    }
    #[cfg(target_os = "macos")]
    let (program, args) = (
        "/usr/bin/osascript",
        vec![
            "-e",
            r#"display notification "Check your room" with title "Gladsheim""#,
        ],
    );
    #[cfg(windows)]
    let (program, args) = (
        "powershell.exe",
        vec![
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[System.Media.SystemSounds]::Asterisk.Play(); Start-Sleep -Milliseconds 500",
        ],
    );
    #[cfg(not(any(windows, target_os = "macos")))]
    let (program, args) = ("notify-send", vec!["Gladsheim", "Check your room"]);
    let _ = std::thread::Builder::new().spawn(move || {
        let _ = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}
#[test]
fn notify_once_on_transition() {
    let mut m = Monitor::default();
    for (id, busy, expected) in [
        ("a", false, false),
        ("a", true, false),
        ("b", false, false),
        ("b", true, false),
        ("b", false, true),
        ("b", false, false),
    ] {
        assert_eq!(m.completed(Some(id), busy), expected);
    }
    for (id, count, expected) in [
        ("a", 1, false),
        ("a", 1, false),
        ("a", 2, true),
        ("b", 3, false),
    ] {
        assert_eq!(m.reported(Some(id), count), expected);
    }
}
