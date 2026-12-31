//! No user, project or model text leaves the room.
use serde_json::Value;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Monitor {
    rooms: HashMap<String, Value>,
    /// Room and its place in the index.
    waiting: HashMap<String, Option<u64>>,
    active: Option<String>,
    running: bool,
    newest: Option<u64>,
}

/// A lost or stopped client pauses the room and its turn stays open. A client
/// that failed ends its turn without an answer, until its seat gets another one in
/// the round. Read from the same view as the running clients: the index can be older.
pub(super) fn stuck(view: &Value) -> bool {
    let jobs = view["jobs"].as_array().map_or(&[][..], Vec::as_slice);
    let seats = view["participants"].as_array().map_or(0, Vec::len);
    let mut seen = std::collections::HashSet::new();
    view["paused"] == true && jobs.iter().any(|j| j["state"] != "done")
        || jobs[gladsheim_core::limits::round_start(jobs, seats)..]
            .iter()
            .rev()
            .filter(|j| !gladsheim_core::mention::is_report(j) && seen.insert(j["seat"].as_str()))
            .any(|j| j["omission"] == "missing")
}

impl Monitor {
    /// Whether the open room still answers. A session that shares the round with a
    /// client keeps it running after the client has finished.
    pub fn running(&self, clients: bool, view: &Value) -> bool {
        let list = |key: &str| view[key].as_array().into_iter().flatten();
        clients
            || self.running
                && self.active.as_deref() == view["id"].as_str()
                && !stuck(view)
                && list("participants").any(|p| {
                    p["session"] == true
                        && list("jobs").any(|j| j["seat"] == p["seat"] && j["state"] != "done")
                })
    }
    pub fn changes(
        &mut self,
        items: &[Value],
        newest: u64,
        shown: Option<&str>,
        running: bool,
        stuck: bool,
    ) -> Vec<String> {
        let mut occasions = Vec::new();
        // One page of the index. A waiting room missing from its range was deleted.
        let cursor = |row: Option<&Value>| row.and_then(|row| row["cursor"].as_u64());
        let first = cursor(items.first()).unwrap_or_default();
        let last = cursor(items.last()).filter(|_| items.len() >= 50);
        self.waiting.retain(|id, at| {
            at.is_none_or(|n| n < last.unwrap_or_default() || n > first && first != newest)
                || items.iter().any(|row| row["id"] == **id)
        });
        for row in items {
            let Some(id) = row["id"].as_str() else {
                continue;
            };
            let now = &row["notice"];
            let mut kept = now.clone();
            // An open turn hides the last completed one. It is not new when the turn fails.
            if kept["complete"].is_null()
                && let Some(before) = self.rooms.get(id)
            {
                kept["complete"] = before["complete"].clone();
            }
            let previous = self.rooms.insert(id.into(), kept);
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
                    self.waiting.insert(id.to_owned(), row["cursor"].as_u64());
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
                } else if now["missing"] == true {
                    "A reply is missing"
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
    let mut view = json!({"paused":true,"participants":[{"seat":"a"},{"seat":"b"}],"jobs":[
        {"seat":"a","state":"done","question":"now","omission":"missing"},
        {"seat":"b","state":"done","question":"now"}]});
    assert!(stuck(&view));
    view["paused"] = json!(false);
    assert!(stuck(&view));
    // A session's report does not hide it.
    let jobs = view["jobs"].as_array_mut().unwrap();
    jobs.push(json!({"seat":"a","asked_by":"a","state":"done","question":"report"}));
    assert!(stuck(&view));
    // The same question again brought an answer, after a usage limit or from the owner.
    for repeat in [true, false] {
        let mut view = view.clone();
        let jobs = view["jobs"].as_array_mut().unwrap();
        jobs.push(json!({"seat":"a","state":"done","question":"now","repeat":repeat}));
        assert!(!stuck(&view));
    }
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
fn a_session_still_answering_keeps_the_round_open() {
    use serde_json::json;
    let mut m = Monitor::default();
    let mut view = json!({"id":"a","paused":false,
        "participants":[{"seat":"a"},{"seat":"b","session":true}],
        "jobs":[{"seat":"a","state":"reserved"},{"seat":"b","state":"reserved"}]});
    let mut step = |clients: bool, view: &Value| {
        let running = m.running(clients, view);
        m.changes(&[], 1, Some("a"), running, stuck(view))
    };
    assert!(step(true, &view).is_empty());
    view["jobs"][0]["state"] = json!("done");
    assert!(step(false, &view).is_empty());
    view["jobs"][1]["state"] = json!("done");
    assert_eq!(step(false, &view), ["Replies are complete · 0 rooms wait"]);
    // A session that answers alone was never announced, and a lost client is at once.
    view["jobs"][1]["state"] = json!("reserved");
    assert!(step(false, &view).is_empty());
    assert!(step(true, &view).is_empty());
    view["paused"] = json!(true);
    assert_eq!(
        step(false, &view),
        ["The open room needs you · 0 rooms wait"]
    );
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
    rooms[1]["notice"] = json!({"complete":8,"missing":true});
    assert_eq!(
        m.changes(&rooms, 2, None, false, false),
        ["A reply is missing · 2 rooms wait"]
    );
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
    let [a, b] = rooms;
    let mut rooms = vec![new, a, b];
    assert_eq!(
        m.changes(&rooms, 3, None, false, false),
        ["Replies are complete · 3 rooms wait"]
    );
    // A question that brings no reply leaves the last completed turn as it was.
    for complete in [json!(null), json!(8)] {
        rooms[0]["notice"]["complete"] = complete;
        assert!(m.changes(&rooms, 3, None, false, false).is_empty());
    }
    // A deleted room no longer waits. One outside the shown page still does.
    rooms.remove(1);
    rooms[0]["notice"]["complete"] = json!(9);
    assert_eq!(
        m.changes(&rooms, 3, None, false, false),
        ["Replies are complete · 2 rooms wait"]
    );
    rooms.remove(0);
    rooms[0]["notice"]["complete"] = json!(10);
    assert_eq!(
        m.changes(&rooms, 3, None, false, false),
        ["A reply is missing · 2 rooms wait"]
    );
}
