//! No user, project or model text leaves the room.
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Monitor {
    rooms: HashMap<String, Value>,
    waiting: HashSet<String>,
    active: Option<String>,
    running: bool,
    newest: Option<u64>,
}

/// A lost or stopped client pauses the room. Its turn stays open or ends without
/// an answer. Read from the same view as the running clients: the index can be older.
pub(super) fn stuck(view: &Value) -> bool {
    let jobs = view["jobs"].as_array().map_or(&[][..], Vec::as_slice);
    let round = jobs.last().map(|j| &j["question"]);
    view["paused"] == true
        && jobs.iter().any(|j| {
            j["state"] != "done" || j["omission"] == "missing" && Some(&j["question"]) == round
        })
}

impl Monitor {
    pub fn changes(
        &mut self,
        items: &[Value],
        newest: u64,
        shown: Option<&str>,
        running: bool,
        stuck: bool,
    ) -> Vec<String> {
        let mut occasions = Vec::new();
        for row in items {
            let Some(id) = row["id"].as_str() else {
                continue;
            };
            let now = &row["notice"];
            let previous = self.rooms.insert(id.into(), now.clone());
            let visible = Some(id) == shown;
            if visible
                || !matches!(row["phase"].as_str(), Some("open" | "blind"))
                    && now["assignment"].is_null()
            {
                self.waiting.remove(id);
            }
            // Scrolling into older rooms is not a new occasion.
            if previous.is_none()
                && !self
                    .newest
                    .is_some_and(|last| row["cursor"].as_u64().is_some_and(|n| n > last))
            {
                continue;
            }
            let old = previous.as_ref().unwrap_or(&Value::Null);
            let mut add = |what| {
                occasions.push(what);
                if !visible {
                    self.waiting.insert(id.to_owned());
                }
            };
            let changed = |key: &str| !now[key].is_null() && now[key] != old[key];
            if !visible || self.active.as_deref() == shown {
                let reports = |v: &Value| v["reports"].as_u64().unwrap_or_default();
                for _ in reports(old)..reports(now) {
                    add("A session reported");
                }
            }
            if visible {
                continue;
            }
            if changed("assignment") {
                add("An assignment needs you");
            }
            if changed("decision") && now["decision"].as_u64() > old["decision"].as_u64() {
                add("A decision waits for you");
            } else if changed("complete") {
                add(if now["answer"] == true {
                    "An answer is needed"
                } else {
                    "Replies are complete"
                });
            }
        }
        self.newest = Some(newest);
        if self.running && !running && self.active.as_deref() == shown && shown.is_some() {
            occasions.push(if stuck {
                "The open room needs you"
            } else {
                "Replies are complete"
            });
        }
        self.running = running;
        self.active = shown.map(str::to_owned);
        let count = self.waiting.len();
        let rooms = if count == 1 {
            "room waits"
        } else {
            "rooms wait"
        };
        occasions
            .into_iter()
            .map(|what| format!("{what} · {count} {rooms}"))
            .collect()
    }
}
pub(super) fn desktop(message: String) {
    use std::process::{Command, Stdio};
    // Over SSH the desktop is elsewhere. The terminal's bell travels along.
    if std::env::var_os("SSH_CONNECTION").is_some() {
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = out.write_all(b"\x07").and_then(|()| out.flush());
        return;
    }
    #[cfg(target_os = "macos")]
    let script = format!(r#"display notification "{message}" with title "Gladsheim""#);
    #[cfg(target_os = "macos")]
    let (program, args) = ("/usr/bin/osascript", vec!["-e", script.as_str()]);
    #[cfg(windows)]
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
        $icon = New-Object System.Windows.Forms.NotifyIcon; \
        $icon.Icon = [System.Drawing.SystemIcons]::Information; $icon.Visible = $true; \
        $icon.ShowBalloonTip(5000, 'Gladsheim', '{message}', 'Info'); \
        Start-Sleep -Seconds 5; $icon.Dispose()"
    );
    #[cfg(windows)]
    let (program, args) = (
        "powershell.exe",
        vec!["-NoProfile", "-NonInteractive", "-Command", script.as_str()],
    );
    #[cfg(not(any(windows, target_os = "macos")))]
    let (program, args) = ("notify-send", vec!["Gladsheim", &message]);
    let args: Vec<String> = args.into_iter().map(String::from).collect();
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
fn a_lost_reply_is_not_complete() {
    use serde_json::json;
    let ends = |paused: bool, last: &str| {
        let mut m = Monitor::default();
        // The index can still show the room from before the last answer.
        let rows = [json!({"id":"a","phase":"open","cursor":1,"paused":true,"notice":{}})];
        m.changes(&rows, 1, Some("a"), true, false);
        let view = json!({"paused":paused,"jobs":[{"state":"done"},{"state":last}]});
        m.changes(&rows, 1, Some("a"), false, stuck(&view))
    };
    // A client that ended without an answer finishes its turn. It counts for its round only.
    let mut view = json!({"paused":true,"jobs":[
        {"state":"done","question":"now","omission":"missing"},{"state":"done","question":"now"}]});
    assert!(stuck(&view));
    view["jobs"][0]["question"] = json!("earlier");
    assert!(!stuck(&view));
    assert_eq!(
        ends(true, "uncertain"),
        ["The open room needs you · 0 rooms wait"]
    );
    // An answer that arrives during a pause still counts as one.
    for paused in [true, false] {
        assert_eq!(
            ends(paused, "done"),
            ["Replies are complete · 0 rooms wait"]
        );
    }
}
#[test]
fn notify_once_on_transition() {
    use serde_json::json;
    let mut m = Monitor::default();
    let mut rooms = [
        json!({"id":"a","phase":"open","cursor":2,"notice":{"complete":1,"reports":2}}),
        json!({"id":"b","phase":"open","cursor":1,"question":"private","notice":{"complete":3}}),
    ];
    assert!(m.changes(&rooms, 2, Some("a"), false, false).is_empty());
    rooms[1]["notice"]["complete"] = json!(4);
    assert_eq!(
        m.changes(&rooms, 2, Some("a"), true, false),
        ["Replies are complete · 1 room waits"]
    );
    assert!(m.changes(&rooms, 2, Some("a"), true, false).is_empty());
    rooms[0]["notice"]["assignment"] = json!("t:held");
    rooms[0]["notice"]["reports"] = json!(3);
    assert_eq!(m.changes(&rooms, 2, Some("a"), false, false).len(), 2);
    assert!(m.changes(&rooms, 2, Some("b"), false, false).is_empty());
    rooms[0]["notice"]["assignment"] = json!("t:uncertain");
    assert_eq!(
        m.changes(&rooms, 2, Some("b"), false, false),
        ["An assignment needs you · 1 room waits"]
    );
    rooms[0]["notice"]["decision"] = json!(6);
    rooms[1]["notice"]["complete"] = json!(7);
    rooms[1]["notice"]["answer"] = json!(true);
    assert_eq!(
        m.changes(&rooms, 2, None, false, false),
        [
            "A decision waits for you · 2 rooms wait",
            "An answer is needed · 2 rooms wait"
        ]
    );
    assert!(m.changes(&rooms, 2, None, false, false).is_empty());
    assert!(
        m.changes(
            &[json!({"id":"old","cursor":0,"notice":{"reports":1}})],
            2,
            None,
            false,
            false
        )
        .is_empty()
    );
    let new = json!({"id":"new","cursor":3,"phase":"open","notice":{"reports":0,"complete":8}});
    assert_eq!(
        m.changes(&[new], 3, None, false, false),
        ["Replies are complete · 3 rooms wait"]
    );
}
