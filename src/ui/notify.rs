//! No user, project or model text leaves the room.
#[derive(Default)]
pub(super) struct Monitor(Option<String>);
impl Monitor {
    pub fn completed(&mut self, room: Option<&str>, running: bool) -> bool {
        let finished = !running && room.is_some() && self.0.as_deref() == room;
        self.0 = room.filter(|_| running).map(str::to_owned);
        finished
    }
}
pub(super) fn desktop() {
    use std::process::{Command, Stdio};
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
}
