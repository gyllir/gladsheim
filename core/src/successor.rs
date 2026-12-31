//! Continue from a decision in a new, linked room. The origin is only read.
//! A preview starts nothing; one approval opens exactly one successor. Roles,
//! sessions, note rights and the channel binding of the origin never travel:
//! the owner names every carried item, and the channel only its own rooms.
use super::*;
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};

/// What the owner takes along. The decision itself always travels.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, clap::Args)]
#[serde(default, deny_unknown_fields)]
pub struct Take {
    /// Take the recorded reason or evidence along.
    #[arg(long)]
    pub evidence: bool,
    /// Take the remaining objection along.
    #[arg(long)]
    pub objection: bool,
    /// Take the recorded follow-up along.
    #[arg(long)]
    pub follow_up: bool,
    /// Reviewed commit and named evidence as a reference. No checkout is attached.
    #[arg(long)]
    pub revision: bool,
    /// Point numbers with their human findings. Repeatable.
    #[arg(long = "point")]
    pub points: Vec<usize>,
    /// Labels of snapshots the owner shared in the origin. Repeatable.
    #[arg(long = "source")]
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// The decided room.
    pub origin: String,
    /// What changed: the opening message of the successor, verbatim.
    pub change: String,
    #[serde(default)]
    pub take: Take,
    /// Seat labels of the new room (default A and B). Never copied from the origin.
    #[serde(default)]
    pub members: Vec<String>,
    /// One native profile per seat, or none for manual clients. Shown before any start.
    #[serde(default)]
    pub profiles: Vec<String>,
    #[serde(default = "turns")]
    pub budget: i64,
    #[serde(default = "day")]
    pub seconds: i64,
    #[serde(default = "round_robin")]
    pub order: Order,
    #[serde(default)]
    pub root: Option<PathBuf>,
    /// The bridge of the requesting channel. Only an origin bound to the same
    /// bridge can be continued there; without it the successor stays local.
    #[serde(default)]
    pub scope: Option<String>,
    /// The owner's consent to show items in the channel that were recorded locally.
    #[serde(default)]
    pub release_local: bool,
}
pub(crate) fn turns() -> i64 {
    20
}
pub(crate) fn day() -> i64 {
    86400
}
fn round_robin() -> Order {
    Order::RoundRobin
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Op {
    /// Show what would be opened and issue a one-time approval. Starts nothing.
    Preview {
        request: Box<Request>,
        #[serde(default = "ten_minutes")]
        ttl: u32,
    },
    /// Open the successor shown by this approval, once.
    Confirm { code: String, request: Box<Request> },
    /// Cancel: withdraw the open previews of this origin on this surface.
    Withdraw {
        origin: String,
        #[serde(default)]
        scope: Option<String>,
    },
    /// The decision a room continues from and the rooms that continue from it.
    Links {
        id: String,
        #[serde(default)]
        scope: Option<String>,
    },
}
fn ten_minutes() -> u32 {
    600
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn approval_scope(origin: &str, scope: Option<&str>) -> String {
    format!("successor:{origin}:{}", scope.unwrap_or("local"))
}
fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.trim().is_empty())
}

/// A label nobody else has: the label itself or a numbered one.
fn distinct(label: &str, taken: impl Fn(&str) -> bool) -> String {
    std::iter::once(label.to_owned())
        .chain((2..).map(|n| {
            // A label has at most 192 bytes.
            let number = format!(" ({n})");
            label[..label.floor_char_boundary(192 - number.len())].to_owned() + &number
        }))
        .find(|name| !taken(name))
        .expect("numbers do not run out")
}

/// A length of time without rounding.
fn span(seconds: i64) -> String {
    match seconds {
        s if s % 3600 == 0 => format!("{} h", s / 3600),
        s if s % 60 == 0 => format!("{} min", s / 60),
        s => format!("{s} s"),
    }
}

/// End what was claimed and never opened. An opened room keeps its receipt.
fn drop_claims(db: &Connection, surface: &str) -> Result<usize> {
    Ok(db.execute(
        "DELETE FROM successors WHERE surface=? AND token NOT IN (SELECT token FROM sent_messages)",
        [surface],
    )?)
}

struct Plan {
    message: Action,
    preview: Value,
    binding: String,
    record: Value,
}

/// Everything is read from one snapshot of the origin and checked again at confirmation.
fn plan(db: &Connection, req: &Request) -> Result<Plan> {
    ensure!(
        req.origin.len() <= 64
            && db.query_row(
                "SELECT EXISTS(SELECT 1 FROM reviews WHERE id=?)",
                [&req.origin],
                |r| r.get::<_, bool>(0)
            )?,
        "Unknown decision"
    );
    let view = state(db, &req.origin)?;
    ensure!(
        view["phase"] == "decided" && text(&view["decision"]).is_some(),
        "Continue from a decided room. This one has no decision."
    );
    valid(&req.change)?;
    let record = &view["record"];
    let bound = dispatch::origin(db, &req.origin)?;
    if let Some(scope) = &req.scope {
        // No content in these refusals: they may be shown in the channel.
        ensure!(
            bound.as_ref() == Some(scope),
            "This decision belongs to a local room or another channel. Nothing was shared."
        );
        ensure!(
            req.release_local
                || (record["basis"]["via"] == "mattermost"
                    && !req.take.revision
                    && req.take.points.is_empty()
                    && req.take.sources.is_empty()),
            "Parts of this decision were recorded locally. Release them for the channel first."
        );
    }
    // Two shared sources can have the same label. Each one gets its own name here.
    let mut shared: Vec<(String, meeting::Source)> = vec![];
    for source in meeting::latest(db, &req.origin)?.sources {
        let known = shared.iter().any(|(name, _)| *name == source.label);
        let labels = &view["setup"]["sources"];
        let name = distinct(&source.label, |name| {
            shared.iter().any(|(n, _)| n == name)
                || known
                    && labels
                        .as_array()
                        .is_some_and(|l| l.iter().any(|s| s["label"] == *name))
        });
        shared.push((name, source));
    }
    // Without the owner's release a channel learns no source label, point
    // number or commit of the origin, not even as an offer.
    let guarded = req.scope.is_some() && !req.release_local;
    let numbers: Vec<Value> = view["points"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| p["number"].clone())
        .collect();
    let masked = |name: &str| crate::secrets::Scan::default().redact("label", name);
    let labels: Vec<String> = shared.iter().map(|(name, _)| masked(name)).collect();
    let mut sources = vec![meeting::Source {
        label: "Decision".into(),
        text: view["decision"].as_str().unwrap().to_owned(),
    }];
    let project = text(&view["material"]["project_revision"]);
    let named: Vec<&str> = record["basis"]["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut basis = String::new();
    if let Some(commit) = project {
        basis += &format!("Reviewed commit {commit}\n");
    }
    if !named.is_empty() {
        basis += &format!("Named evidence: {}\n", named.join(", "));
    }
    for p in record["basis"]["points"].as_array().into_iter().flatten() {
        let skipped = recheck::unanswered(p);
        if p["revision"].is_string() || skipped.is_empty() {
            basis += &format!(
                "P{} checked on {} at {}\n",
                p["point"],
                p["material"].as_str().unwrap_or("original"),
                p["revision"].as_str().unwrap_or("no commit")
            );
        }
        basis += &skipped;
    }
    if !basis.is_empty() {
        basis += "Reference only. No checkout or file is attached.\n";
    }
    let available = json!({
        "evidence": text(&view["evidence"]).is_some(),
        "objection": text(&record["objection"]).is_some(),
        "follow_up": text(&record["follow_up"]).is_some(),
        "revision": !basis.is_empty() && !guarded,
        "points": if guarded { json!([]) } else { json!(numbers) },
        "sources": if guarded { json!([]) } else { json!(labels) },
    });
    for (wanted, label, value) in [
        (req.take.evidence, "Evidence", text(&view["evidence"])),
        (
            req.take.objection,
            "Remaining objection",
            text(&record["objection"]),
        ),
        (req.take.follow_up, "Follow-up", text(&record["follow_up"])),
        (
            req.take.revision,
            "Evidence basis",
            Some(basis.as_str()).filter(|s| !s.is_empty()),
        ),
    ] {
        if wanted {
            sources.push(meeting::Source {
                label: label.into(),
                text: value
                    .with_context(|| format!("This decision records no {}", label.to_lowercase()))?
                    .to_owned(),
            });
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut findings = String::new();
    for &n in &req.take.points {
        ensure!(seen.insert(n), "duplicate point P{n}");
        let p = points::find(&view, n)?;
        let excerpt = p["excerpt"].as_str().unwrap_or_default();
        // The findings can refer to the statements by number.
        let claim = match p["against"]["excerpt"].as_str() {
            Some(other) => match points::reversed(&view, p) {
                Some(false) => format!("Statement 1: {excerpt}\nStatement 2: {other}"),
                Some(true) => format!("Statement 1: {other}\nStatement 2: {excerpt}"),
                None => format!("Statement: {excerpt}\nOpposing statement: {other}"),
            },
            None => excerpt.to_owned(),
        };
        findings += &format!(
            "P{n} · {}\n{claim}\nQuestion: {}\n",
            p["status"].as_str().unwrap_or("open"),
            p["question"].as_str().unwrap_or_default()
        );
        for d in p["decisions"].as_array().into_iter().flatten() {
            findings += &format!(
                "Finding: {} · {}\n",
                d["verdict"].as_str().unwrap_or_default(),
                d["evidence"].as_str().unwrap_or_default()
            );
            if let Some(objection) = text(&d["objection"]) {
                findings += &format!("Objection: {objection}\n");
            }
        }
        findings.push('\n');
    }
    if !findings.is_empty() {
        sources.push(meeting::Source {
            label: "Points".into(),
            text: findings,
        });
    }
    let mut labels = std::collections::BTreeSet::new();
    for label in &req.take.sources {
        ensure!(labels.insert(label), "duplicate source {label}");
        let (name, source) = shared
            .iter()
            .find(|(name, _)| name == label || masked(name) == *label)
            .with_context(|| format!("The origin shares no source named {label}"))?;
        let label = distinct(name, |name| sources.iter().any(|s| s.label == name));
        sources.push(meeting::Source {
            label,
            text: source.text.clone(),
        });
    }
    let setup = meeting::Setup {
        prior_context: Some(format!("Successor of decision {}", req.origin)),
        sources,
        ..Default::default()
    };
    // The same limits as any launch, before an approval exists.
    defaults::validate_launch(
        &req.profiles,
        &req.budget.to_string(),
        &req.seconds.div_euclid(3600).max(1).to_string(),
        &setup,
    )?;
    let members: Vec<&str> = if req.members.is_empty() {
        vec!["A", "B"]
    } else {
        req.members.iter().map(|s| s.trim()).collect()
    };
    let seats = members.len();
    validate_people(&members, req.budget, req.seconds)?;
    ensure!(
        req.profiles.is_empty() || req.profiles.len() == seats,
        "expected {seats} profiles"
    );
    let mut scan = crate::secrets::Scan::default();
    let question = scan.redact("question", &req.change);
    let items: Vec<Value> = setup
        .sources
        .iter()
        .map(|s| {
            let label = scan.redact("source label", &s.label);
            json!({"label":label,"sha256":sha(s.text.as_bytes()),"text":scan.redact(&label, &s.text)})
        })
        .collect();
    let stand = sha(&serde_json::to_vec(&json!([
        view["decision"],
        view["evidence"],
        record,
        view["points"],
        view["setup"]["sources"]
    ]))?);
    let message = Action::Chat {
        advice: false,
        members: req.members.clone(),
        setup: Some(Box::new(setup)),
        question: req.change.clone(),
        brainstorm: false,
        order: req.order,
        root: req.root.clone(),
        budget: req.budget,
        seconds: req.seconds,
    };
    let binding = sha(&serde_json::to_vec(&(
        &req.origin,
        &stand,
        &req.scope,
        req.release_local,
        &message,
        &req.profiles,
        &scan,
    ))?);
    let taken: Vec<Value> = items
        .iter()
        .map(|i| json!({"label":i["label"],"sha256":i["sha256"]}))
        .collect();
    Ok(Plan {
        message,
        binding,
        record: json!({"stand":stand,"taken":taken}),
        preview: json!({
            "origin": req.origin, "stand": stand, "question":question,"items":items,"secrets":scan,"secret_notice":scan.notice(),
            "available": available, "members": seats, "profiles": req.profiles,
            "labels": members,
            "budget": req.budget, "seconds": req.seconds,
            "destination": if req.scope.is_some() { "channel" } else { "local" },
            // Shown so nobody assumes otherwise.
            "not_carried": ["roles", "sessions", "note rights", "private notes", "work assignments", "checkout"],
        }),
    })
}

/// `fresh` is true for the one call that opened the room. Only that caller may
/// start clients; a repeated delivery gets the same room and starts nothing.
pub fn apply(db: &mut Connection, op: Op) -> Result<Value> {
    match op {
        Op::Preview { request, ttl } => {
            let plan = plan(db, &request)?;
            let surface = approval_scope(&request.origin, request.scope.as_deref());
            // The newest preview counts, also against one whose room failed to open.
            drop_claims(db, &surface)?;
            let grant = approvals::apply(
                db,
                approvals::Op::Grant {
                    scope: surface,
                    binding: plan.binding,
                    ttl,
                    replace: true,
                },
            )?;
            let mut preview = plan.preview;
            preview["code"] = grant["code"].clone();
            preview["expires"] = grant["expires"].clone();
            Ok(preview)
        }
        Op::Confirm { code, request } => {
            ensure!(
                (1..=64).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric()),
                "Unknown approval. Show the preview again"
            );
            let token = format!("successor:{code}");
            let digest = sha(&serde_json::to_vec(&request)?);
            let surface = approval_scope(&request.origin, request.scope.as_deref());
            let shown = |db: &Connection, room: Option<String>| -> Result<Value> {
                let room = room.context("This room was deleted. Nothing was sent.")?;
                Ok(json!({"fresh":false,"origin":request.origin,"room":state(db, &room)?}))
            };
            // One writer at a time decides who claims the approval; the other
            // delivery then reads that claim instead of a used code.
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let claimed: Option<(String, String, bool)> = tx
                .query_row(
                    "SELECT request,binding,expires<=unixepoch() FROM successors WHERE token=?",
                    [&token],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((prior, _, expired)) = &claimed {
                ensure!(
                    *prior == digest,
                    "Approval already used for a different request. Nothing started twice"
                );
                if let Some(room) = opened(&tx, &token)? {
                    return shown(&tx, room);
                }
                // Claimed, never opened: the approval's own deadline still holds.
                ensure!(!expired, "Approval expired. Show the preview again");
            }
            let plan = plan(&tx, &request)?;
            match claimed {
                Some((_, binding, _)) => ensure!(
                    binding == plan.binding,
                    "Content changed since the preview. Check it again"
                ),
                None => {
                    approvals::apply(
                        &tx,
                        approvals::Op::Redeem {
                            code: code.clone(),
                            scope: surface.clone(),
                            binding: plan.binding.clone(),
                            check: false,
                            again: false,
                        },
                    )?;
                    tx.execute(
                        "INSERT INTO successors(token,origin,request,binding,record,surface,expires)
                        SELECT ?,?,?,?,?,?,expires FROM approvals WHERE code=?",
                        params![
                            token,
                            request.origin,
                            digest,
                            plan.binding,
                            plan.record.to_string(),
                            surface,
                            code
                        ],
                    )?;
                }
            }
            tx.commit()?;
            let sent = send::Submission {
                mattermost: request.scope.clone(),
                token: token.clone(),
                message: plan.message,
                profiles: request.profiles.clone(),
                resume: None,
                label: launch::Label {
                    source: Some("successor".into()),
                    ..Default::default()
                },
            }
            .accept(db);
            match sent {
                Ok((room, fresh)) => Ok(json!({"fresh":fresh,"origin":request.origin,"room":room})),
                Err(error) => {
                    // A parallel delivery of the same approval may have opened the
                    // room meanwhile. Wait for its commit, then show that room.
                    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
                    match opened(&tx, &token)? {
                        Some(room) => shown(&tx, room),
                        None => Err(error),
                    }
                }
            }
        }
        // Cancel also ends what was claimed and never opened.
        Op::Withdraw { origin, scope } => {
            let surface = approval_scope(&origin, scope.as_deref());
            let claims = drop_claims(db, &surface)?;
            let mut done = approvals::apply(db, approvals::Op::Withdraw { scope: surface })?;
            done["withdrawn"] =
                json!(done["withdrawn"].as_u64().unwrap_or_default() + claims as u64);
            Ok(done)
        }
        Op::Links { id, scope } => links(db, &id, scope.as_deref()),
    }
}

/// The room behind a claim: None while unopened, Some(None) once deleted.
fn opened(db: &Connection, token: &str) -> Result<Option<Option<String>>> {
    Ok(db
        .query_row(
            "SELECT review FROM sent_messages WHERE token=?",
            [token],
            |r| r.get(0),
        )
        .optional()?)
}

/// Both directions. A channel sees only rooms of its own bridge; others are counted.
fn links(db: &Connection, id: &str, scope: Option<&str>) -> Result<Value> {
    let visible = |room: &str| -> Result<bool> {
        Ok(scope.is_none() || dispatch::origin(db, room)?.as_deref() == scope)
    };
    ensure!(visible(id)?, "This room belongs elsewhere.");
    let card = |room: &str, record: &str, created: i64| -> Result<Value> {
        let (question, phase): (String, String) = db.query_row(
            "SELECT question,phase FROM reviews WHERE id=?",
            [room],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let record: Value = serde_json::from_str(record)?;
        Ok(
            json!({"id":room,"question":question,"phase":phase,"created":created,
            "stand":record["stand"],"taken":record["taken"]}),
        )
    };
    let mut hidden = 0;
    let mut origin = Value::Null;
    if let Some((room, record, created)) = db
        .query_row(
            "SELECT s.origin,s.record,s.created FROM successors s JOIN sent_messages m USING(token) WHERE m.review=?",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)),
        )
        .optional()?
    {
        if visible(&room)? {
            origin = card(&room, &record, created)?;
        } else {
            hidden += 1;
        }
    }
    let mut q = db.prepare(
        "SELECT m.review,s.record,s.created FROM successors s JOIN sent_messages m USING(token)
        WHERE s.origin=? AND m.review IS NOT NULL ORDER BY s.rowid",
    )?;
    let rows = q
        .query_map([id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut successors = vec![];
    for (room, record, created) in rows {
        if visible(&room)? {
            successors.push(card(&room, &record, created)?);
        } else {
            hidden += 1;
        }
    }
    Ok(json!({"id":id,"origin":origin,"successors":successors,"elsewhere":hidden}))
}

/// The one entry for terminal, command line and channel adapters: `continue`
/// previews, approves or cancels, `linked` lists both directions. Every answer
/// carries a `text` a person can read as it is.
pub fn command(db: &mut Connection, cmd: Action) -> Result<Value> {
    let Action::Continue {
        id,
        question,
        recorded,
        take,
        members,
        budget,
        seconds,
        root,
        approve,
        cancel,
        profiles,
        scope,
        release_local,
    } = cmd
    else {
        let Action::Linked { id, scope } = cmd else {
            anyhow::bail!("expected continue or linked")
        };
        let mut found = apply(db, Op::Links { id, scope })?;
        found["text"] = json!(describe_links(&found));
        return Ok(found);
    };
    if cancel {
        let mut done = apply(
            db,
            Op::Withdraw {
                origin: id.clone(),
                scope: scope.clone(),
            },
        )?;
        let mut text = "Cancelled. No room was opened and nothing was started.".to_owned();
        if done["withdrawn"] == 0 {
            text = "No open preview to cancel.".into();
            let found = apply(db, Op::Links { id, scope })?;
            for room in found["successors"].as_array().into_iter().flatten() {
                if matches!(room["phase"].as_str(), Some("blind" | "open")) {
                    let room = room["id"].as_str().unwrap_or_default();
                    text += &format!(
                        "\nFollow-up room {room} is open. To stop it: gladsheim stop {room}"
                    );
                }
            }
        }
        done["text"] = json!(text);
        return Ok(done);
    }
    let mut request = Request {
        origin: id,
        change: question.context("Add your question: what changed since the decision?")?,
        take,
        members,
        profiles,
        budget,
        seconds,
        order: Order::RoundRobin,
        root,
        scope,
        release_local,
    };
    if recorded {
        let offer = plan(db, &request)?.preview["available"].take();
        request.take.evidence |= offer["evidence"] == true;
        request.take.objection |= offer["objection"] == true;
        request.take.follow_up |= offer["follow_up"] == true;
    }
    let request = Box::new(request);
    match approve {
        None => {
            let mut preview = apply(db, Op::Preview { request, ttl: 600 })?;
            preview["text"] = json!(describe(&preview));
            Ok(preview)
        }
        Some(code) => {
            let mut opened = apply(db, Op::Confirm { code, request })?;
            opened["text"] = json!(if opened["fresh"] == true {
                "Follow-up room opened. The decided room is unchanged."
            } else {
                "This follow-up room was already opened. Nothing was started again."
            });
            Ok(opened)
        }
    }
}

fn names(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().map(String::from))
        .collect()
}

/// The preview as plain text: the question, every carried item in full, who
/// receives it and what it may cost.
pub fn describe(preview: &Value) -> String {
    let mut out = format!(
        "A new room opens, linked to this decision. The decided room stays as it is.\n\nYour question\n{}\n\nTaken along as quoted evidence\n",
        preview["question"].as_str().unwrap_or_default()
    );
    out.push_str(&format!(
        "\n{}\n",
        preview["secret_notice"].as_str().unwrap_or_default()
    ));
    for item in preview["items"].as_array().into_iter().flatten() {
        out += &format!(
            "\n{}\n{}\n",
            item["label"].as_str().unwrap_or_default(),
            item["text"].as_str().unwrap_or_default().trim_end()
        );
    }
    out += &format!(
        "\nNot taken along: {}.\n\n",
        names(&preview["not_carried"]).join(", ")
    );
    let (labels, profiles) = (names(&preview["labels"]), names(&preview["profiles"]));
    if profiles.is_empty() {
        out += &format!(
            "Recipients: {} (no model starts by itself; hand the turns over manually)\n",
            labels.join(", ")
        );
    } else {
        let seats: Vec<String> = labels
            .iter()
            .zip(&profiles)
            .map(|(label, profile)| format!("{label} ({profile})"))
            .collect();
        out += &format!(
            "Recipients: {}. They receive your question and the text above.\n",
            seats.join(", ")
        );
    }
    out += &format!(
        "Limit: up to {} answers within {}. {}\n",
        preview["budget"],
        span(preview["seconds"].as_i64().unwrap_or_default()),
        if profiles.is_empty() {
            "Approving only opens the room."
        } else {
            "Approving starts the first round at once."
        }
    );
    if preview["destination"] == "channel" {
        out += "The new room belongs to the same private channel.\n";
    }
    out
}

fn describe_links(found: &Value) -> String {
    let line = |room: &Value| {
        format!(
            "{} · {} · {}",
            room["question"]
                .as_str()
                .unwrap_or_default()
                .lines()
                .next()
                .unwrap_or_default(),
            room["phase"].as_str().unwrap_or_default(),
            room["id"].as_str().unwrap_or_default()
        )
    };
    let mut out = String::new();
    if found["origin"].is_object() {
        out += &format!("Continues from decision\n  {}\n", line(&found["origin"]));
    }
    let rooms = found["successors"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    if !rooms.is_empty() {
        out += "Follow-up rooms\n";
        for room in rooms {
            out += &format!("  {}\n", line(room));
        }
    }
    if out.is_empty() {
        out += "No linked rooms.\n";
    }
    if found["elsewhere"].as_i64().unwrap_or(0) > 0 {
        out += &format!("{} more outside this channel.\n", found["elsewhere"]);
    }
    out
}
