//! One explicit send from the message field. Keep unsent text in this
//! client only and never carry a draft across audiences.
use super::*;
use gladsheim_core::{Order, guide, meeting::Setup};

pub(super) const TOGETHER: &str =
    "Everyone can start at the same time. Late starters may see earlier answers from this round.";

/// Stands for the additions that came back. No keyboard sends it.
pub(in crate::ui) const RETURNED: char = '\u{e000}';

struct Draft {
    // Only a saved form or a supplement needs the review prompt on m.
    inline: bool,
    // Saved from the + form, which then edits it in place.
    note: bool,
    test: bool,
    target: Option<repositories::Target>,
    values: Vec<String>,
    setup: Setup,
    check: Option<setup::Check>,
    after: Option<String>,
}
impl Draft {
    // Just the text. Delivery and costs come from the latest room state
    // when the owner opens the real composer.
    fn new(inline: bool, text: &str) -> Self {
        Self {
            inline,
            note: false,
            test: false,
            target: None,
            values: vec![text.to_owned()],
            setup: Setup::default(),
            check: None,
            after: None,
        }
    }
}
/// One addition whose confirmation is still open for some seats.
struct Addition {
    number: usize,
    room: String,
    pending: Vec<Value>,
    late: Vec<String>,
    text: String,
}
type FreshDrafts = std::collections::BTreeMap<(String, &'static str, String), (Value, Vec<String>)>;

#[derive(Default)]
pub(in crate::ui) struct Drafts {
    pub(in crate::ui) inline_enter: bool,
    additions: Vec<Addition>,
    // Numbers additions in the order the owner wrote them.
    written: usize,
    text: std::collections::BTreeMap<(String, char, String), Draft>,
    pub(super) fresh: FreshDrafts,
    pub(super) retries: std::collections::BTreeMap<String, String>,
}

impl Drafts {
    pub(in crate::ui) fn check_additions(&mut self, view: &Value, notice: &mut String) {
        let id = field(&view["id"]);
        for mut sent in std::mem::take(&mut self.additions) {
            if sent.room == id {
                for job in view["jobs"].as_array().into_iter().flatten() {
                    for a in job["additions"].as_array().into_iter().flatten() {
                        if a["state"] == "waiting" || !sent.pending.contains(&a["seq"]) {
                            continue;
                        }
                        sent.pending.retain(|seq| seq != &a["seq"]);
                        if a["state"] == "too late" {
                            sent.late.push(field(&job["seat"]).to_owned());
                        } else {
                            *notice = format!(
                                "{} · Addition taken in",
                                field(&job["seat"]).to_uppercase()
                            );
                        }
                    }
                }
            }
            if !sent.pending.is_empty() {
                self.additions.push(sent);
            } else if !sent.late.is_empty() {
                sent.late.sort();
                *notice = format!(
                    "Addition too late for {}. Review it with m after the round.",
                    sent.late.join(", ").to_uppercase()
                );
                let count = view["participants"].as_array().map_or(0, Vec::len);
                if count > 1 && sent.late.len() == count {
                    self.give_back(sent.number, id, "", &sent.text);
                } else {
                    for seat in &sent.late {
                        self.give_back(sent.number, id, seat, &sent.text);
                    }
                }
            }
        }
    }

    /// Keep unsent text beside the message field, with its recipient. No seat means everyone.
    fn give_back(&mut self, number: usize, id: &str, seat: &str, text: &str) {
        let key = (id.to_owned(), RETURNED, format!("{number:09}{seat}"));
        self.text.insert(key, Draft::new(false, text));
    }

    /// Settle the + form, which opened with the text `before`. Other text leaves the
    /// message in the field alone, another seat for the same text redirects it.
    /// Returns the number of the addition.
    fn supplemented(
        &mut self,
        id: &str,
        seat: &str,
        text: &str,
        before: &str,
        sent: bool,
    ) -> usize {
        self.written += 1;
        let key = (id.to_owned(), 'm', String::new());
        let own = self.text.get(&key);
        if text != before && own.is_some_and(|d| !d.note && !d.values[0].is_empty()) {
            if !sent {
                self.give_back(self.written, id, seat, text);
            }
            return self.written;
        }
        let own = self.text.remove(&key);
        if !sent && !seat.is_empty() && text.trim_start().starts_with('@') {
            // The field takes one address only.
            self.give_back(self.written, id, seat, text);
        } else if !sent {
            let text = if seat.is_empty() {
                text.to_owned()
            } else {
                format!("@{} {text}", seat.to_uppercase())
            };
            let draft = match own {
                // Saved from the form: its settings and history limit stay with the text.
                Some(mut own) if own.after.is_some() => {
                    own.values[0] = text;
                    own
                }
                _ => Draft {
                    note: true,
                    ..Draft::new(false, &text)
                },
            };
            self.text.insert(key, draft);
        }
        self.written
    }

    /// Oldest first: key, seat and text.
    fn waiting<'a>(&'a self, id: &'a str) -> impl Iterator<Item = (&'a str, &'a str, &'a str)> {
        self.text
            .iter()
            .filter(move |((room, kind, _), _)| room == id && *kind == RETURNED)
            .map(|((_, _, key), draft)| (key.as_str(), &key[9..], draft.values[0].as_str()))
    }

    pub(in crate::ui) fn returned(&self, id: &str) -> bool {
        self.waiting(id).next().is_some()
    }

    pub(in crate::ui) fn pending(&self, view: &Value) -> bool {
        self.text
            .get(&(field(&view["id"]).to_owned(), 'm', String::new()))
            .is_some_and(|draft| !draft.inline)
    }

    pub(in crate::ui) fn message(&self, id: &str) -> &str {
        self.text
            .get(&(id.to_owned(), 'm', String::new()))
            .map_or("", |draft| &draft.values[0])
    }

    /// The unsent texts of a room that takes no more messages.
    pub(in crate::ui) fn stranded(&mut self, view: &Value) -> Option<String> {
        let id = field(&view["id"]);
        let mut texts: Vec<_> = self
            .waiting(id)
            .map(|(_, seat, text)| {
                let to = returned_to(view, seat, text);
                (format!("Addition for {to}\n"), text.to_owned())
            })
            .collect();
        for ((room, kind, detail), draft) in &self.text {
            if room == id && *kind != RETURNED {
                let title = match (kind, detail.is_empty()) {
                    ('m', true) => "Your message\n",
                    _ => "Another draft\n",
                };
                texts.push((title.into(), draft.values[0].clone()));
            }
        }
        for ((room, title, _), (_, values)) in &self.fresh {
            if room == id {
                texts.push((format!("{title}\n"), values[0].clone()));
            }
        }
        self.text.retain(|(room, ..), _| room != id);
        self.fresh.retain(|(room, ..), _| room != id);
        texts.retain(|(_, text)| !text.trim().is_empty());
        match texts.as_slice() {
            [] => None,
            [(title, text)] if title == "Your message\n" => Some(text.clone()),
            _ => Some(
                texts
                    .iter()
                    .map(|(a, b)| a.clone() + b)
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            ),
        }
    }

    pub(in crate::ui) fn input(&mut self, id: &str) -> &mut String {
        &mut self.draft(id).values[0]
    }

    fn draft(&mut self, id: &str) -> &mut Draft {
        self.text
            .entry((id.to_owned(), 'm', String::new()))
            .or_insert_with(|| Draft::new(true, ""))
    }
}

/// Whom an addition that came back is for. The owner may have addressed one
/// participant in the form since.
fn returned_to(view: &Value, seat: &str, text: &str) -> String {
    let seat = (!seat.is_empty()).then_some(seat);
    address::shown(view, text, seat).unwrap_or("everyone".into())
}

const CHANGED: &str = "Names changed in this room. Check who gets it, then send again.";

/// Whether the text still reaches whom the owner saw. Another terminal may have
/// renamed someone since `view` was read.
// ponytail: a rename in the moment between this and the send still slips through.
// Closing that needs the engine to compare the name together with the seat.
fn same_recipient(fresh: &Value, view: &Value, text: &str, chosen: Option<&str>) -> bool {
    match (
        address::recipient(fresh, text, chosen),
        address::recipient(view, text, chosen),
    ) {
        (Ok(now), Ok(seen)) => now == seen,
        _ => false,
    }
}

pub(super) fn supplement(
    home: &Path,
    view: &Value,
    drafts: &mut Drafts,
) -> Result<Option<(String, String)>> {
    let id = field(&view["id"]).to_owned();
    // An address in the message field names the seat.
    let own = drafts.message(&id).to_owned();
    let (seat, before) = match address::recipient(view, &own, None) {
        Ok(to) => (to.seat.map_or(String::new(), |(_, seat)| seat), to.text),
        Err(_) => (String::new(), own),
    };
    let mut values = vec![before.clone(), seat.to_uppercase()];
    let mut hint = "F5 sends to running fresh clients. No turn used. Leave the seat blank for all.";
    let mut current = view.clone();
    let (to, now, seen) = loop {
        let mut now = false;
        let Some(edited) = edit_fields(
            "Add detail",
            hint,
            &[
                ("Addition", values[0].clone()),
                ("Seat (A to H, optional)", values[1].clone()),
            ],
            Submit::Addition(&mut now, &current),
        )?
        else {
            return Ok(None);
        };
        values = edited;
        let chosen = Some(values[1].trim()).filter(|s| !s.is_empty());
        hint = match address::recipient(&current, &values[0], chosen) {
            Ok(to) => match call(home, Action::Show { id: id.clone() }) {
                Ok(fresh) if !same_recipient(&fresh, &current, &values[0], chosen) => {
                    current = fresh;
                    CHANGED
                }
                // Without a second look nothing is sent, but the text is kept.
                seen => break (to, now, seen),
            },
            Err(_) if chosen.is_none() => {
                "Recipient unclear. Enter a seat, or start the text with @all for everyone."
            }
            Err(_) => "Nobody has that seat. Tab changes it. Leave it blank for all.",
        };
    };
    let seat = &to.seat.map_or(String::new(), |(_, seat)| seat);
    let text = &to.text;
    let sent = if now {
        seen.and_then(|_| {
            call(
                home,
                Action::Add {
                    id: id.clone(),
                    text: text.clone(),
                    seat: (!seat.is_empty()).then(|| seat.clone()),
                    after: view["jobs"]
                        .as_array()
                        .and_then(|jobs| jobs.last())
                        .map(|j| field(&j["job"]).to_owned()),
                },
            )
        })
        .map(Some)
    } else {
        Ok(None)
    };
    let number = drafts.supplemented(&id, seat, text, &before, matches!(sent, Ok(Some(_))));
    if let Some(reply) = sent? {
        drafts.additions.push(Addition {
            number,
            room: id.clone(),
            pending: reply["added"]
                .as_array()
                .context("Check the room for this addition.")?
                .clone(),
            late: Vec::new(),
            text: text.clone(),
        });
        return Ok(Some((id, "Addition waiting for confirmation.".into())));
    }
    let fresh = call(home, Action::Show { id: id.clone() })?;
    let message = if fresh["phase"] != "open" && fresh["phase"] != "blind" {
        "Thread closed. Nothing sent."
    } else if fresh["paused"] == true {
        "Paused. Draft kept locally. Nothing sent."
    } else if fresh["phase"] == "blind" {
        "Draft kept here. Review it with m after reveal. Nothing sent."
    } else if fresh["jobs"]
        .as_array()
        .is_some_and(|j| j.iter().all(|v| v["state"] == "done"))
    {
        if commands(&fresh, false).iter().any(|(k, _)| *k == 'm') {
            "Round ended while editing. Nothing sent. Review your draft with m."
        } else {
            "Round ended. Draft kept. Check limits with l before a new round."
        }
    } else {
        "Draft kept here. Press m after replies or x to interrupt. Nothing sent."
    };
    Ok(Some((id, message.into())))
}

/// The additions that came back, oldest first, then the owner's own message.
pub(super) fn review(
    home: &Path,
    view: &Value,
    native: bool,
    drafts: &mut Drafts,
) -> Result<Option<(String, String)>> {
    let id = field(&view["id"]);
    let mut rows = Vec::new();
    let mut picks = Vec::new();
    for (key, seat, text) in drafts.waiting(id) {
        let to = returned_to(view, seat, text);
        rows.push((format!("Addition for {to}"), text.to_owned()));
        let seat = (!seat.is_empty()).then_some(seat);
        picks.push(Some(json!({"key":key,"seat":seat})));
    }
    let own = drafts.message(id);
    if !own.trim().is_empty() {
        rows.push(("Your message".into(), own.to_owned()));
        picks.push(None);
    }
    let pick = if rows.len() == 1 {
        0
    } else {
        let Some(i) = setup::choose("Unsent drafts   ·   nothing is sent yet", rows)? else {
            return Ok(None);
        };
        i
    };
    let key = picks[pick].as_ref().map_or('m', |_| RETURNED);
    write(home, view, key, native, drafts, None, picks[pick].as_ref())
}

pub(super) fn work_root() -> Result<Option<PathBuf>> {
    Ok(env::var_os("GLADSHEIM_WORK")
        .map(PathBuf::from)
        .map(fs::canonicalize)
        .transpose()?)
}

pub(super) fn write(
    home: &Path,
    view: &Value,
    key: char,
    native: bool,
    drafts: &mut Drafts,
    focus: Option<usize>,
    preset: Option<&Value>,
) -> Result<Option<(String, String)>> {
    let opening = matches!(key, 'o' | '3' | 'g' | 'i' | 'n' | 'G' | 't');
    let saved = preset.filter(|_| opening);
    let point = preset.filter(|_| !opening);
    let count = match key {
        'o' => 1,
        '3' | 'n' | 'i' => saved
            .and_then(|g| g["size"].as_u64())
            .unwrap_or(if key == '3' { 3 } else { 2 }) as usize,
        _ if opening => 2,
        _ => view["participants"].as_array().map_or(2, Vec::len),
    };
    ensure!(
        (1..=gladsheim_core::participants::SEATS.len()).contains(&count),
        "unsupported group size"
    );
    let id = if opening {
        String::new()
    } else {
        field(&view["id"]).to_owned()
    };
    let jobs = if opening {
        &[][..]
    } else {
        view["jobs"].as_array().context("missing turns")?.as_slice()
    };
    let mut revisit = None;
    let mut opposing = None;
    let quote = if matches!(key, 'c' | 'r') {
        match counterpoint(view, focus, key == 'r', native)? {
            None => return Ok(None),
            Some(Selection::Fresh(index, part, material, other)) => {
                return fresh::write(
                    home,
                    view,
                    fresh::Ask::Check(index, part, material, other),
                    drafts,
                );
            }
            Some(Selection::Answer(index, part, other)) => {
                opposing = other;
                Some((&jobs[index], part))
            }
            Some(Selection::Revisit(index)) => {
                revisit = Some(&jobs[index]);
                let p = &jobs[index]["point"];
                if let Some(a) = p.get("against") {
                    opposing = Some((
                        jobs.iter()
                            .position(|j| j["job"] == a["source"])
                            .context("Opposing statement unavailable")?,
                        a["paragraph"].as_u64().context("missing paragraph")? as usize,
                    ));
                }
                let source = jobs
                    .iter()
                    .find(|j| j["job"] == p["source"])
                    .context("Claim unavailable")?;
                Some((source, p["paragraph"].as_u64().map(|n| n as usize)))
            }
        }
    } else {
        None
    };
    let mut step = None;
    let recipient = match key {
        '!' => {
            let seats: Vec<_> = gladsheim_core::participants::SEATS[..count]
                .iter()
                .copied()
                .filter(|s| {
                    !native
                        || !view["participants"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|p| p["seat"] == **s && p["session"] == true)
                })
                .collect();
            let mut menu: Vec<_> = seats
                .iter()
                .map(|s| {
                    (
                        name(view, s),
                        "One fresh turn using this seat's profile. Published replies only.".into(),
                    )
                })
                .collect();
            let extra = decide::entries(view);
            let held = seats.is_empty();
            if !native && held {
                bail!(
                    "All seats are in use. Start the engine with --enable-native for a one-off moderator."
                );
            }
            let independent = (
                "Independent moderator".into(),
                "No seat needed. Choose a model for one turn. Published replies only.".into(),
            );
            if held {
                menu.push(independent.clone());
            }
            let first_step = menu.len();
            menu.extend(extra);
            let one_off = menu.len();
            if native && !held {
                menu.push(independent);
            }
            let Some(i) = setup::choose("Forseti   ·   choose a moderator for one turn", menu)?
            else {
                return Ok(None);
            };
            if i < seats.len() {
                Some(seats[i])
            } else if i < first_step || i == one_off {
                return fresh::write(home, view, fresh::Ask::Moderate, drafts);
            } else if i == first_step
                && let Some(why) =
                    decide::open(view).and_then(|step| decide::stuck(view, &step, native))
            {
                return decide::stop(home, view, why);
            } else {
                let Some((mode, seat)) = decide::pick(view, i - first_step, &seats, native)? else {
                    return Ok(None);
                };
                let Some(seat) = seat else {
                    ensure!(
                        native,
                        "Start the engine with --enable-native for a fresh step."
                    );
                    let ask = match mode {
                        decide::Mode::Begin => fresh::Ask::Step,
                        decide::Mode::Answer(hint) => fresh::Ask::Answer(hint),
                    };
                    return fresh::write(home, view, ask, drafts);
                };
                step = Some(mode);
                Some(seat)
            }
        }
        'r' => Some(field(&quote.unwrap().0["seat"])),
        'a' => Some("a"),
        'b' => Some("b"),
        'f' => Some("c"),
        RETURNED => point.and_then(|p| p["seat"].as_str()),
        'c' if revisit.is_some() => Some(field(&revisit.unwrap()["seat"])),
        'c' => Some(if count > 1 && quote.unwrap().0["seat"] == "a" {
            "b"
        } else {
            "a"
        }),
        _ => None,
    };
    let one_only = (key == 'm' || key == RETURNED && recipient.is_none())
        && view["remaining"].as_u64().unwrap_or(0) < count as u64;
    let order = match (key, reading::order(view)) {
        ('w', _) | (_, "d20") => Order::D20,
        (_, "together") => Order::Together,
        _ => Order::RoundRobin,
    };
    let (title, hint, label) = match key {
        '!' if step.is_some() => decide::form(step.as_ref().unwrap()),
        '!' => (
            "Forseti",
            "Fixed brief: state, agreement, disagreement, gaps, then one question or decision draft. Fresh session, published replies only.",
            "Focus   ·   optional",
        ),
        '@' => (
            "Mention in room",
            "@name, @role or @all. Replies are public in this room.",
            "Message",
        ),
        'o' => (
            "Ask one",
            "A single participant. No project files.",
            "Your question",
        ),
        '3' => (
            "Group chat",
            "Everyone sees the replies. Adjust each profile before sending.",
            "Message to all",
        ),
        'h' if count != 2 => (
            "Conversation",
            "Replies stay in this room.",
            if count == 1 {
                "Reply"
            } else {
                "Message to all"
            },
        ),
        'g' => (
            "New chat",
            "Open conversation. Both see your message. No project files.",
            "Message to both",
        ),
        'i' => (
            "Brainstorm",
            "Share ideas and build on earlier suggestions. No project files.",
            "What would you like ideas for?",
        ),
        't' => (
            "Topic review",
            "Two independent opinions. Share just your proposal, then reveal both.",
            "Proposal or question to review",
        ),
        'G' => (
            "Git chat",
            "Both see committed files. Choose together for simultaneous answers.",
            "Question about this checkout",
        ),
        'n' => (
            "Git review",
            "Independent opinions on this checkout. Only committed files are included.",
            "Review question",
        ),
        'h' => (
            "Moderator   ·   edit the next question",
            "Both participants reply. Send only if the question is useful.",
            "Suggested question   ·   Ctrl-U clear",
        ),
        RETURNED if one_only => (
            "Addition",
            "Use @name to ask one participant. There are too few turns left to ask everyone.",
            "Message to everyone",
        ),
        RETURNED if recipient.is_none() => (
            "Addition",
            "Everyone replies to this message. Start with @name to ask one participant.",
            "Message to everyone",
        ),
        RETURNED => (
            "Addition",
            if count == 2 {
                "Only this participant replies. Both see the exchange on their next turn."
            } else {
                "Only this participant replies. Everyone sees the exchange on their next turn."
            },
            "Message",
        ),
        'm' if one_only => (
            "Ask one participant",
            "Use @name to ask one participant. There are too few turns left to ask everyone.",
            "Message",
        ),
        'm' if count == 1 => ("Conversation", "Replies stay in this room.", "Reply"),
        'm' | 'w' => (
            match order {
                Order::Together => "Together",
                Order::RoundRobin => "Round robin",
                Order::D20 => "D20",
            },
            match order {
                Order::Together => TOGETHER,
                Order::RoundRobin => {
                    "Participants take turns. Each sees the earlier answers in this round."
                }
                Order::D20 => {
                    "A D20 roll sets the order. Each participant sees the earlier answers in this round."
                }
            },
            if count == 2 {
                "Message to both participants"
            } else {
                "Message to all"
            },
        ),
        'c' => (
            "Cross-check",
            "One participant checks the quote. The exchange is visible in this room.",
            "Your question   ·   Ctrl-U clear",
        ),
        _ => (
            "Mention in room",
            if count == 2 {
                "Only this participant replies. Both see the exchange on their next turn."
            } else {
                "Only this participant replies. Everyone sees the exchange on their next turn."
            },
            "Follow-up question",
        ),
    };
    let audience = recipient.map(|seat| format!("{title}   ·   {}", name(view, seat)));
    let purpose = match key {
        'n' | 'G' => "review",
        't' => "topic",
        'i' => "brainstorm",
        _ => "chat",
    };
    let last = if opening && saved.is_none() {
        call(
            home,
            Action::LastLineup {
                purpose: purpose.into(),
                size: count,
            },
        )?
    } else {
        Value::Null
    };
    let group = saved.unwrap_or(&last);
    let draft_key = (
        if saved.is_some() {
            // A transcript grows with the room it comes from.
            let mut stable = group.clone();
            if stable["transcript"] == true {
                stable["roles"] = Value::Null;
            }
            format!("{key}:group:{stable}")
        } else {
            id.clone()
        },
        key,
        revisit
            .map(|j| field(&j["job"]).to_owned())
            .or_else(|| {
                point
                    .filter(|_| key == RETURNED)
                    .map(|p| field(&p["key"]).to_owned())
            })
            .or_else(|| quote.map(|(j, p)| format!("{}:{p:?}:{opposing:?}", field(&j["job"]))))
            .or_else(|| recipient.map(|seat| decide::draft(seat, &step, jobs)))
            .or_else(|| point.map(|p| format!("P{}{}", p["number"], field(&p["draft"]))))
            .unwrap_or_default(),
    );
    let git_opening = opening && matches!(key, 'G' | 'n');
    let mut config = if git_opening {
        crate::presets::Config::default()
    } else {
        crate::presets::Config::load(home)?
    };
    let choices = config.choices();
    let mut plan = if opening {
        let base = config.opening(key)?;
        if saved.is_some() || (base == Setup::default() && group["roles"].is_object()) {
            serde_json::from_value(group["roles"].clone())?
        } else {
            base
        }
    } else if view["setup"].is_object() {
        serde_json::from_value(call(home, Action::RoomSetup { id: id.clone() })?)?
    } else {
        Setup::default()
    };
    if key == 'h'
        && plan.step < plan.guide.len()
        && let Some(previous) = plan.previous_step
    {
        let mut prior = plan.clone();
        prior.step = previous;
        let options = guide::choices(&prior, view)?;
        if !options.iter().any(|o| o.next == plan.step + 1) {
            let Some(i) = setup::choose(
                "Evidence changed   ·   revise the next step",
                options
                    .iter()
                    .map(|o| (o.reason.clone(), o.consequence.clone()))
                    .collect(),
            )?
            else {
                return Ok(None);
            };
            plan = prior;
            guide::advance(&mut plan, options[i].next);
        }
    }
    if key == 'h' && plan.step == plan.guide.len() {
        let Some(guide) = setup::pick_guide(&config)? else {
            return Ok(None);
        };
        plan.guide = guide.guide;
        plan.routes = guide.routes;
        plan.step = 0;
        plan.previous_step = None;
    }
    if key == 'h' {
        ensure!(
            view["remaining"].as_u64().unwrap_or_default() >= count as u64,
            "Not enough turns for everyone"
        );
        while let Some(q) = plan.guide.get(plan.step) {
            if !guide::repeated(view, q) {
                break;
            }
            let options = guide::choices(&plan, view)?;
            let index = if options.len() == 1 {
                0
            } else {
                let Some(i) = setup::choose(
                    "Previous question answered   ·   choose the next step",
                    options
                        .iter()
                        .map(|o| (o.reason.clone(), o.consequence.clone()))
                        .collect(),
                )?
                else {
                    return Ok(None);
                };
                i
            };
            guide::advance(&mut plan, options[index].next);
        }
        ensure!(
            plan.step < plan.guide.len(),
            "Guide complete. No new question to send."
        );
    }
    // The brief is the contract's and stays out of the form: the owner edits a focus only.
    // Asking here refuses a seat that cannot moderate before anything is typed.
    if let ('!', Some(seat)) = (key, recipient) {
        gladsheim_core::forseti::moderation(view, seat, None)?;
    }
    let initial = drafts
        .text
        .get(&draft_key)
        .filter(|d| key != 'h' || d.setup == plan)
        .map(|d| d.values[0].clone())
        .unwrap_or_else(|| {
            if key == '@' {
                "@".into()
            } else if let Some(p) = point {
                p["draft"]
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| moderation::question(p))
            } else if key == 'h' {
                plan.guide[plan.step].clone()
            } else if let Some(prior) = revisit {
                field(&prior["point"]["question"]).into()
            } else if key == 'c' {
                "Check this claim against the evidence. Would you revise your answer? Why?".into()
            } else {
                String::new()
            }
        });
    plan.restrict(count);
    let can_edit = recipient.is_none() && key != 'h';
    let selected = quote.and_then(|(j, part)| {
        let text = j["answer"].as_str()?;
        match part {
            None => Some(text),
            Some(n) => gladsheim_core::paragraphs(text).get(n - 1).copied(),
        }
    });
    let both;
    let selected = if let Some((i, n)) = opposing {
        let text = gladsheim_core::paragraphs(field(&jobs[i]["answer"]))[n - 1];
        both = format!(
            "{}\n\nOpposing statement · answer {} paragraph {n}\n{text}",
            selected.unwrap_or_default(),
            i + 1
        );
        Some(both.as_str())
    } else {
        selected
    };
    let mut editor = setup::Editor {
        view,
        mentions: matches!(key, 'm' | 'w' | '@') || key == RETURNED && recipient.is_none(),
        inline_enter: drafts.inline_enter,
        // Sending a guided question advances the setup and invalidates grants.
        notebook: native && !opening && !matches!(key, '!' | 'c' | 'h'),
        test: false,
        flexible_group: key == '3'
            && native
            && saved.is_none_or(|g| g.get("name").is_none() && g.get("from").is_none()),
        git_chat: key == 'G' || (!opening && reading::title(view) == "Git chat"),
        together: matches!(order, Order::Together),
        keep_draft: false,
        jobs,
        editable: can_edit,
        native,
        recipient,
        step: step.as_ref(),
        quote: selected,
        check: if key == 'c' {
            let seats = &gladsheim_core::participants::SEATS[..count];
            let to = seats
                .iter()
                .position(|&s| Some(s) == recipient)
                .context("unknown speaker")?;
            Some(setup::Check {
                target: to,
                original: false,
                names: seats.iter().map(|s| name(view, s)).collect(),
                profiles: seats
                    .iter()
                    .map(|s| {
                        address::client(jobs, s)
                            .map(|job| profile_spec(&job["native"]))
                            .unwrap_or_else(|| config.profile(s, String::new()))
                    })
                    .collect(),
            })
        } else {
            None
        },
        purpose: if opening {
            purpose
        } else {
            field(&view["purpose"])
        },
        revision: if opening {
            None
        } else {
            Some(field(&view["revision"]))
        },
        count,
        home,
        target: if git_opening {
            let mut t = repositories::Target::default();
            t.count = count;
            t.fallback = plan.clone();
            if saved.is_some() && group["profiles"].is_object() {
                t.edits.setup = Some(plan.clone());
            }
            Some(t)
        } else {
            None
        },
        config: &mut config,
        session: None,
        plan,
    };
    let profile_labels: Vec<_> = gladsheim_core::participants::SEATS
        .iter()
        .map(|&seat| {
            let name = format!("Profile {}", seat.to_uppercase());
            if opening && saved.is_none() && choices.profiles.contains_key(seat) {
                format!("{name}   ·   {}", choices.source)
            } else {
                name
            }
        })
        .collect();
    let bridge = (!opening).then(|| view["mattermost"].as_str()).flatten();
    let label = if bridge.is_some() {
        channel_label(key, &step)
    } else {
        label
    };
    let mut fields = vec![(label, initial)];
    let mut prior = None;
    if native {
        let defaults = if opening {
            call(home, Action::LastProfiles)?
        } else {
            Value::Null
        };
        for (seat, label) in gladsheim_core::participants::SEATS
            .iter()
            .copied()
            .zip(&profile_labels)
            .take(count)
        {
            if recipient.is_some_and(|r| r != seat) {
                continue;
            }
            let profile = if let Some(t) = editor.target.as_mut() {
                let fallback = group["profiles"][seat]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| profile_spec(&defaults[seat]));
                if saved.is_some() && group["profiles"][seat].is_string() {
                    t.edits.profiles.insert(seat.into(), fallback.clone());
                }
                t.remembered.push(fallback.clone());
                fallback
            } else if opening {
                if let Some(spec) = group["profiles"][seat].as_str() {
                    if saved.is_some() {
                        spec.into()
                    } else {
                        editor.config.profile(seat, spec.into())
                    }
                } else {
                    editor.config.profile(seat, profile_spec(&defaults[seat]))
                }
            } else if let Some(job) = address::client(jobs, seat) {
                let profile = profile_spec(&job["native"]);
                // A pass keeps the profile, but only the latest turn can be resumed.
                if key != '!'
                    && recipient.is_some()
                    && quote.is_none()
                    && editor.plan.history_start == 0
                    && resumable(view, job)
                    && previous_native(jobs, seat).is_some()
                {
                    prior = Some(field(&job["job"]).to_owned());
                    editor.session = Some(profile.clone());
                }
                profile
            } else {
                editor.config.profile(seat, String::new())
            };
            fields.push((label.as_str(), profile));
        }
        if prior.is_some() {
            fields.push((
                "Session   fresh with shared history / resume previous session",
                "fresh".into(),
            ));
        }
    }
    let settings = fields.len();
    if opening {
        match key {
            'n' | 'G' => {
                if key == 'G' {
                    fields.push((
                        "First speaker   ·   together / rotate / d20",
                        group["order"].as_str().unwrap_or("rotate").into(),
                    ));
                }
                let root = gladsheim_core::repository_root(&env::current_dir()?).ok();
                let mut repo = root
                    .as_deref()
                    .map(|p| p.to_str().context("non UTF-8 repository"))
                    .transpose()?
                    .unwrap_or_default()
                    .to_owned();
                let mut revision = "HEAD".to_owned();
                if root.is_none() && !drafts.text.contains_key(&draft_key) {
                    let Some(selection) = repositories::choose(home, true)? else {
                        return Ok(None);
                    };
                    (repo, revision) = selection;
                }
                fields.push(("Local Git repository", repo));
                fields.push(("Revision   ·   BASE..REV adds the diff", revision));
            }
            '3' | 'g' | 'i' => fields.push((
                "First speaker   ·   together / rotate / d20",
                group["order"].as_str().unwrap_or("together").into(),
            )),
            _ => (),
        }
        fields.push((
            "Turn budget   ·   one turn per answer",
            choices.limits.turns.to_string(),
        ));
        fields.push(("Hours", choices.limits.hours.to_string()));
    }
    let after = jobs.last().map(|j| field(&j["job"]).to_owned());
    // Review saved settings before sending from the input field.
    let direct = key == 'm'
        && drafts.inline_enter
        && !unframed()
        && !drafts.text.get(&draft_key).is_some_and(|draft| {
            draft.after.is_some()
                && (draft.setup != editor.plan
                    || draft
                        .values
                        .iter()
                        .skip(1)
                        .ne(fields.iter().skip(1).map(|(_, v)| v)))
        });
    if let Some(draft) = drafts.text.get(&draft_key)
        && !direct
        && (key != 'h' || draft.setup == editor.plan)
        && draft.after == after
        && draft.values.len() == fields.len()
    {
        for ((_, value), old) in fields.iter_mut().zip(&draft.values) {
            value.clone_from(old);
        }
        editor.target = draft.target.clone();
        if let Some(t) = editor.target.as_mut() {
            t.reopen();
        }
        let transcript = (group["transcript"] == true)
            .then(|| editor.plan.sources.pop())
            .flatten();
        editor.plan = draft.setup.clone();
        if let Some(new) = transcript {
            refresh(&mut editor.plan.sources, new);
        }
        // The room may have renamed someone since the draft was kept.
        let names = editor.check.take().map(|c| c.names);
        editor.check = draft.check.clone();
        if let (Some(check), Some(names)) = (editor.check.as_mut(), names) {
            check.names = names;
        }
        editor.test = draft.test;
    }
    if let Some(t) = editor.target.as_mut() {
        let mut values: Vec<_> = fields.iter().map(|(_, v)| v.clone()).collect();
        if t.sync(home, editor.config, &mut editor.plan, &mut values, false)
            .is_ok()
        {
            for ((_, v), value) in fields.iter_mut().zip(values) {
                *v = value;
            }
        }
    }
    let help = if !native {
        "Enter queue for CLI"
    } else if one_only {
        "Enter send to one"
    } else if count >= 3 && recipient.is_none() {
        "Enter send to all"
    } else if count == 1 || recipient.is_some() {
        "Enter send"
    } else {
        "Enter send to both"
    };

    let note;
    let hint = if !can_edit && !editor.plan.sources.is_empty() {
        note = format!(
            "Includes {} shared sources. {}",
            editor.plan.sources.len(),
            hint
        );
        &note
    } else {
        hint
    };
    let mut transition = None;
    let route;
    let hint = if key == 'h' {
        let options = guide::choices(&editor.plan, view)?;
        let selected = if options.len() == 1 {
            0
        } else {
            let Some(i) = setup::choose(
                "Equal priority   ·   choose what follows this question",
                options
                    .iter()
                    .map(|o| {
                        (
                            o.reason.clone(),
                            format!(
                                "Then {}. Enter previews the question. No turns spent yet.",
                                o.consequence
                            ),
                        )
                    })
                    .collect(),
            )?
            else {
                return Ok(None);
            };
            i
        };
        let option = &options[selected];
        transition = Some(option.next);
        route = format!(
            "Q{} · {} → {} · {} turns now",
            editor.plan.step + 1,
            option.reason,
            option.consequence,
            count
        );
        &route
    } else {
        hint
    };
    let original_plan = editor.plan.clone();
    let original_check = editor.check.clone();
    let original_test = editor.test;
    let submit = Submit::Message(help, Some(&mut editor));
    let heading = audience.as_deref().unwrap_or(title);
    let draft_heading;
    let heading = if drafts
        .text
        .get(&draft_key)
        .is_some_and(|draft| !draft.inline)
    {
        draft_heading = format!("{heading}   ·   Unsent draft");
        &draft_heading
    } else {
        heading
    };
    let v = if direct {
        // Sent from the room's input field: the form's current values, unseen.
        fields.iter().map(|(_, value)| value.clone()).collect()
    } else if let Some(v) = edit_fields(heading, hint, &fields, submit)? {
        v
    } else {
        drafts.text.remove(&draft_key);
        return Ok(None);
    };
    // Looking at the context or a suggested question alone is not a draft.
    // Leaving an existing draft untouched also preserves its original audience.
    if editor.keep_draft
        && original_plan == editor.plan
        && original_check == editor.check
        && original_test == editor.test
        && v.iter().eq(fields.iter().map(|(_, value)| value))
    {
        return Ok(None);
    }
    drafts.text.insert(
        draft_key.clone(),
        Draft {
            inline: false,
            note: false,
            test: editor.test,
            target: editor.target.clone(),
            values: v.clone(),
            setup: editor.plan.clone(),
            check: editor.check.clone(),
            after: after.clone(),
        },
    );
    if editor.keep_draft {
        return Ok(None);
    }
    // Keep the draft and settings indexed by the original form, when trailing seats are empty.
    let count = editor.audience_size(&v);
    let (addressed, question) = if editor.mentions {
        ensure!(
            key != '@' || v[0].trim_start().starts_with('@'),
            "Start with @ and the participant name"
        );
        let to = address::recipient(view, &v[0], None)?;
        (to.seat, to.text)
    } else {
        (None, v[0].clone())
    };
    ensure!(
        !one_only || addressed.is_some(),
        "Too few turns left to ask everyone. Esc, then l adds turns. Your text stays here."
    );
    if addressed.is_some() {
        let original: Setup = if view["setup"].is_object() {
            serde_json::from_value(call(home, Action::RoomSetup { id: id.clone() })?)?
        } else {
            Setup::default()
        };
        ensure!(
            original == editor.plan,
            "Send room changes to everyone before a mention"
        );
    }
    let recipient = editor
        .check
        .as_ref()
        .map(|c| gladsheim_core::participants::SEATS[c.target])
        .or(addressed.as_ref().map(|(_, seat)| seat.as_str()))
        .or(recipient);
    let material = editor.check.as_ref().map(|c| {
        if c.original {
            gladsheim_core::MaterialChoice::Original
        } else {
            gladsheim_core::MaterialChoice::Argument
        }
    });

    if let Some(next) = transition {
        guide::advance(&mut editor.plan, next);
    }
    // A decision step: the contract builds the request. A stop sends nothing.
    let stepped = match (&step, recipient) {
        (Some(mode), Some(seat)) => match decide::action(view, seat, mode, &question)? {
            Ok(action) => Some(action),
            Err(notice) => {
                crate::decide::stop(home, view)?;
                drafts.text.remove(&draft_key);
                return Ok(Some((id, notice)));
            }
        },
        _ => None,
    };
    let setup = (editor.plan != Setup::default() || !opening && view["setup"].is_object())
        .then(|| Box::new(editor.plan));
    let result = (|| -> Result<Value> {
        // Old engines silently ignore unknown JSON fields. Reject them before creating a room.
        if setup.is_some() && (opening || view["setup"].is_null()) {
            call(home, Action::RoomSetup { id: id.clone() })
                .context("Room setup requires an updated engine. Restart Gladsheim")?;
        }
        let action = if opening {
            let root = work_root()?;
            let budget = v[v.len() - 2].parse()?;
            let seconds = v[v.len() - 1].parse::<i64>()? * 3600;
            match key {
                'G' => {
                    let (revision, base) = setup::ranged(&v[settings + 2]);
                    Action::ProjectChat {
                        test: None,
                        test_sources: None,
                        setup,
                        question,
                        order: match v[settings].as_str() {
                            "together" => Order::Together,
                            "rotate" => Order::RoundRobin,
                            _ => Order::D20,
                        },
                        repo: Path::new(&v[settings + 1])
                            .canonicalize()
                            .context("Cannot open repository")?,
                        revision,
                        base,
                        root,
                        budget,
                        seconds,
                    }
                }
                'n' => {
                    let (revision, base) = setup::ranged(&v[settings + 1]);
                    let test = if editor.test {
                        let sha =
                            gladsheim_core::resolve_commit(Path::new(&v[settings]), &revision)?;
                        let info = call(
                            home,
                            Action::ProjectTest {
                                revision: sha.clone(),
                            },
                        )?;
                        let mut scan = gladsheim_core::secrets::scan("question", &question);
                        scan.committed = true;
                        if let Some(base) = &base {
                            scan.review(Path::new(&v[settings]), base, &sha)?;
                        }
                        if let Some(plan) = &setup {
                            for role in plan.roles().into_iter().take(count).flatten() {
                                scan.inspect("role", &role.brief);
                            }
                            if let Some(criteria) = &plan.criteria {
                                scan.inspect("criteria", criteria);
                            }
                            for source in &plan.sources {
                                let label = scan.redact("source name", &source.label);
                                scan.inspect(&label, &source.text);
                            }
                        }
                        if !setup::confirm_review(
                            "Run project test and start review".into(),
                            format!("{}\n{}", scan.notice(), field(&info["preview"])),
                        )? {
                            anyhow::bail!("Review cancelled");
                        }
                        Some(
                            info["stamp"]
                                .as_str()
                                .context("missing test permission")?
                                .to_owned(),
                        )
                    } else {
                        None
                    };
                    Action::New {
                        test,
                        test_sources: None,
                        template: None,
                        criteria: None,
                        question,
                        repo: Path::new(&v[settings])
                            .canonicalize()
                            .context("Cannot open repository")?,
                        revision,
                        base,
                        root,
                        budget,
                        seconds,
                        checkpoints: gladsheim_core::Mode::Off,
                        reviewer: if count == 2 {
                            vec![]
                        } else {
                            gladsheim_core::participants::SEATS[..count]
                                .iter()
                                .map(|s| s.to_uppercase())
                                .collect()
                        },
                        setup,
                    }
                }
                't' => Action::Topic {
                    setup,
                    brief: question.clone(),
                    question,
                    root,
                    budget,
                    seconds,
                },
                _ => Action::Chat {
                    advice: false,
                    members: if count == 2 {
                        vec![]
                    } else {
                        gladsheim_core::participants::SEATS[..count]
                            .iter()
                            .map(|s| s.to_uppercase())
                            .collect()
                    },
                    setup,
                    question,
                    brainstorm: key == 'i',
                    order: match v[settings].as_str() {
                        "together" => Order::Together,
                        _ if count == 1 => Order::RoundRobin,
                        "rotate" => Order::RoundRobin,
                        _ => Order::D20,
                    },
                    root,
                    budget,
                    seconds,
                },
            }
        } else if let Some(action) = stepped {
            action
        } else if let Some(seat) = recipient {
            if key == '!' {
                gladsheim_core::forseti::moderation(view, seat, Some(&question))?
            } else if let Some((source, paragraph)) = quote {
                let against = opposing.map(|(i, n)| format!("{}:{n}", field(&jobs[i]["job"])));
                let repeat = gladsheim_core::recheck::repeated_check(
                    view,
                    field(&source["job"]),
                    paragraph,
                    against.as_deref(),
                    &question,
                    material,
                );
                if let Some(n) = repeat
                    && !setup::confirm_check(
                        "Send again?".into(),
                        format!("Nothing changed since turn {n}."),
                    )?
                {
                    anyhow::bail!("Check cancelled");
                }
                Action::Check {
                    approve: None,
                    again: repeat.is_some(),
                    id,
                    source: field(&source["job"]).into(),
                    seat: seat.into(),
                    question,
                    paragraph,
                    against,
                    material,
                    after,
                }
            } else {
                Action::Challenge {
                    id,
                    seat: seat.into(),
                    question,
                    criterion: false,
                    shared_context: true,
                    after,
                }
            }
        } else {
            Action::Discuss {
                guard: transition.map(|_| guide::guard(view)).transpose()?,
                setup,
                guide: None,
                id,
                question,
                after,
                order: Some(order),
            }
        };
        let mut submission = gladsheim_core::send::Submission {
            mattermost: bridge.map(str::to_owned),
            message: action,
            token: String::new(),
            profiles: if native {
                if let Some((i, _)) = &addressed {
                    vec![v[i + 1].clone()]
                } else {
                    v[1..=if recipient.is_some() { 1 } else { count }].to_vec()
                }
            } else {
                vec![]
            },
            resume: prior.filter(|_| v[2] == "resume"),
            label: Default::default(),
        };
        let hash = submission.fingerprint()?;
        submission.token = drafts
            .retries
            .entry(hash.clone())
            .or_insert_with(|| uuid::Uuid::new_v4().to_string())
            .clone();
        // After every question to the owner, so nothing but the send follows.
        if !opening && recipient.is_some() {
            let id = field(&view["id"]).to_owned();
            let fresh = call(home, Action::Show { id })?;
            let chosen = recipient.filter(|_| addressed.is_none());
            ensure!(same_recipient(&fresh, view, &v[0], chosen), CHANGED);
        }
        let reply = call(home, Action::Send(Box::new(submission)))?;
        drafts.retries.remove(&hash);
        Ok(reply)
    })()
    .map_err(|e| {
        let shortcut = reopen(key, saved, point);
        if key == 'h' {
            return e.context("Press h to preview again");
        }
        let kept = format!("Draft kept. Press {shortcut} and reopen the same action to edit");
        // The notice is one line. What the owner has to check must not be cut off.
        if e.to_string() == CHANGED {
            return anyhow::anyhow!("{CHANGED} {kept}");
        }
        e.context(kept)
    })?;
    drafts.text.remove(&draft_key);
    let mut notice = field(&result["notice"]).to_owned();
    if matches!(key, 'G' | 'n') && repositories::remember(home, &v[v.len() - 4]).is_err() {
        notice.push_str(" Sent, but could not save recent repository.");
    }
    Ok(Some((field(&result["id"]).to_owned(), notice)))
}

/// A kept draft gets the transcript just previewed. It comes first in the draft. Answers
/// of one round can arrive in another order, so the old text need not be its beginning.
/// Another thread with the same name has lines that this one lacks.
fn refresh(sources: &mut [gladsheim_core::meeting::Source], new: gladsheim_core::meeting::Source) {
    let lines: std::collections::HashSet<_> = new.text.lines().collect();
    if let Some(old) = sources
        .first_mut()
        .filter(|old| old.label == new.label && old.text.lines().all(|l| lines.contains(l)))
    {
        *old = new;
    }
}

/// The message field of a room that posts to its Mattermost thread.
fn channel_label(key: char, step: &Option<decide::Mode>) -> &'static str {
    match step {
        None if key == '!' => {
            "Focus   ·   optional   ·   brief and reply go to the original Mattermost thread"
        }
        Some(decide::Mode::Begin) => {
            "Your question   ·   optional   ·   step and reply go to the original Mattermost thread"
        }
        _ => "Shared · question and replies go to the original Mattermost thread",
    }
}

/// The key that leads back to a kept draft.
fn reopen(key: char, group: Option<&Value>, point: Option<&Value>) -> char {
    match (group, point) {
        _ if key == RETURNED => 'm',
        // Only a changed group carries the room it came from.
        (Some(g), _) if g["from"].is_string() => '2',
        (Some(_), _) => 'z',
        // Highlights bring their own text.
        (_, Some(p)) if p["draft"].is_string() => ';',
        (_, Some(_)) => 'j',
        _ => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_send_names_the_key_that_reopens_the_draft() {
        let group = json!({"size":1,"roles":{}});
        let changed = json!({"size":1,"roles":{},"from":"room"});
        let point = json!({"number":1});
        let highlight = json!({"number":"Question · A","draft":"Why?"});
        assert_eq!(reopen('g', Some(&group), None), 'z');
        assert_eq!(reopen('o', Some(&changed), None), '2');
        assert_eq!(reopen('m', None, Some(&point)), 'j');
        assert_eq!(reopen('m', None, Some(&highlight)), ';');
        assert_eq!(reopen('m', None, None), 'm');
        assert_eq!(reopen(RETURNED, None, Some(&point)), 'm');
    }

    #[test]
    fn a_kept_draft_takes_the_transcript_that_was_previewed() {
        let source = |label: &str, text: &str| gladsheim_core::meeting::Source {
            label: label.into(),
            text: text.into(),
        };
        let mut sources = [source("Thread · Q", "B\ntwo"), source("notes", "mine")];
        refresh(&mut sources, source("Thread · Q", "A\none\n\nB\ntwo"));
        assert_eq!(sources[0].text, "A\none\n\nB\ntwo");
        assert_eq!(sources[1].text, "mine");
        // The owner replaced it with another thread of that name.
        let mut other = [source("Thread · Q", "A\nelsewhere")];
        refresh(&mut other, source("Thread · Q", "A\none"));
        assert_eq!(other[0].text, "A\nelsewhere");
        // The owner removed it from the draft.
        refresh(&mut sources[1..], source("Thread · Q", "again"));
        assert_eq!(sources[1].text, "mine");
    }

    #[test]
    fn the_add_form_keeps_the_settings_of_a_draft() {
        let mut drafts = Drafts::default();
        let mut own = Draft::new(false, "typed");
        own.after = Some("last".into());
        own.setup.history_start = 2;
        let key = ("r".to_owned(), 'm', String::new());
        drafts.text.insert(key.clone(), own);
        drafts.supplemented("r", "", "typed", "typed", false);
        drafts.supplemented("r", "b", "typed", "typed", false);
        assert_eq!(drafts.message("r"), "@B typed");
        let kept = &drafts.text[&key];
        assert_eq!((kept.setup.history_start, kept.note), (2, false));
        // Another addition still stays apart, and a sent one takes the draft along.
        drafts.supplemented("r", "", "other", "typed", false);
        assert_eq!(left(&drafts), [("", "other")]);
        drafts.supplemented("r", "b", "typed", "typed", true);
        assert!(!drafts.text.contains_key(&key));
    }

    #[test]
    fn a_linked_decision_step_keeps_its_question_optional() {
        // The editor accepts an empty field by this word.
        assert!(channel_label('!', &None).contains("optional"));
        assert!(channel_label('!', &Some(decide::Mode::Begin)).contains("optional"));
        for label in [
            channel_label('m', &None),
            channel_label('!', &Some(decide::Mode::Answer(String::new()))),
        ] {
            assert!(!label.contains("optional"));
        }
    }

    fn sent(drafts: &mut Drafts, pending: &[u64], text: &str) {
        drafts.written += 1;
        drafts.additions.push(Addition {
            number: drafts.written,
            room: "r".into(),
            pending: pending.iter().map(|n| json!(n)).collect(),
            late: Vec::new(),
            text: text.into(),
        });
    }

    fn left(drafts: &Drafts) -> Vec<(&str, &str)> {
        drafts.waiting("r").map(|(_, s, t)| (s, t)).collect()
    }

    #[test]
    fn late_seats_are_named_in_seat_order() {
        let mut drafts = Drafts::default();
        sent(&mut drafts, &[1, 2], "for all running");
        let mut notice = String::new();
        let mut view = json!({"id":"r","participants":[{"seat":"a"},{"seat":"b"}],"jobs":[
            {"seat":"a","additions":[{"seq":1,"state":"waiting"}]},
            {"seat":"b","additions":[{"seq":2,"state":"too late"}]}
        ]});
        drafts.check_additions(&view, &mut notice);
        view["jobs"][0]["additions"][0]["state"] = json!("too late");
        drafts.check_additions(&view, &mut notice);
        assert!(notice.contains("too late for A, B"), "{notice}");
    }

    #[test]
    fn late_additions_keep_their_recipients() {
        let mut drafts = Drafts::default();
        sent(&mut drafts, &[1, 2], "for all running");
        sent(&mut drafts, &[3], "for c");
        *drafts.input("r") = "@a new draft".into();
        let mut notice = String::new();
        let mut view = json!({"id":"r","participants":[{"seat":"a"},{"seat":"b"},{"seat":"c"}],"jobs":[
            {"seat":"a","additions":[{"seq":1,"state":"taken in"}]},
            {"seat":"b","additions":[{"seq":2,"state":"waiting"}]},
            {"seat":"c","additions":[{"seq":3,"state":"waiting"}]}
        ]});
        drafts.check_additions(&view, &mut notice);
        assert!(notice.contains("taken in"));
        assert!(!drafts.returned("r"));
        view["jobs"][1]["additions"][0]["state"] = json!("too late");
        view["jobs"][2]["additions"][0]["state"] = json!("too late");
        // Another open room neither takes nor loses them.
        drafts.check_additions(&json!({"id":"other","jobs":view["jobs"]}), &mut notice);
        assert!(!drafts.returned("r") && !drafts.returned("other"));
        drafts.check_additions(&view, &mut notice);
        drafts.check_additions(&view, &mut notice);
        assert!(notice.contains("too late for C"));
        assert_eq!(left(&drafts), [("b", "for all running"), ("c", "for c")]);
        assert_eq!(drafts.message("r"), "@a new draft");
        assert!(!drafts.pending(&view));
        assert!(!drafts.returned("other"));
    }

    #[test]
    fn a_closed_room_hands_back_every_unsent_text() {
        let view = json!({"id":"r","participants":[{"seat":"a"},{"seat":"b"}]});
        let mut drafts = Drafts::default();
        drafts.input("r").push_str("My message");
        drafts.give_back(1, "r", "b", "Correction");
        drafts.give_back(2, "other", "", "Elsewhere");
        let reply = ("r".to_owned(), 'a', "a".to_owned());
        drafts.text.insert(reply, Draft::new(false, "Reply to A"));
        let fresh = ("r".to_owned(), "Independent check", String::new());
        let values = vec!["Is it so?".to_owned(), "claude:fixture:low".to_owned()];
        drafts.fresh.insert(fresh, (Value::Null, values));
        let text = drafts.stranded(&view).unwrap();
        for part in [
            "Addition for B",
            "Correction",
            "My message",
            "Reply to A",
            "Independent check\nIs it so?",
        ] {
            assert!(text.contains(part), "{text}");
        }
        assert!(!text.contains("Elsewhere"));
        assert_eq!(drafts.stranded(&view), None);
        drafts.input("r").push_str("My message");
        assert_eq!(drafts.stranded(&view).unwrap(), "My message");
    }

    #[test]
    fn an_answer_belongs_to_the_step_it_was_written_for() {
        // The same question can come back with its options in another order.
        let step = Some(decide::Mode::Answer("Who runs the test?".into()));
        let key = |job: &str| decide::draft("a", &step, &[json!({"job":job})]);
        assert_ne!(key("first"), key("second"));
    }

    #[test]
    fn an_addition_everyone_missed_returns_once() {
        let mut drafts = Drafts::default();
        sent(&mut drafts, &[1, 2], "@a late");
        let mut view = json!({"id":"r","participants":[{"seat":"a"},{"seat":"b"}],"jobs":[
            {"seat":"a","additions":[{"seq":1,"state":"too late"}]},
            {"seat":"b","additions":[{"seq":2,"state":"waiting"}]}
        ]});
        let mut notice = String::new();
        drafts.check_additions(&view, &mut notice);
        assert!(!drafts.returned("r"));
        view["jobs"][1]["additions"][0]["state"] = json!("too late");
        drafts.check_additions(&view, &mut notice);
        assert_eq!(left(&drafts), [("", "@a late")]);
        assert_eq!(drafts.message("r"), "");
    }

    #[test]
    fn returned_additions_keep_the_order_they_were_sent_in() {
        let mut drafts = Drafts::default();
        sent(&mut drafts, &[1], "first");
        sent(&mut drafts, &[2], "second");
        let mut view = json!({"id":"r","participants":[{"seat":"a"},{"seat":"b"}],"jobs":[
            {"seat":"a","additions":[{"seq":1,"state":"waiting"}]},
            {"seat":"b","additions":[{"seq":2,"state":"too late"}]}
        ]});
        let mut notice = String::new();
        drafts.check_additions(&view, &mut notice);
        assert_eq!(left(&drafts), [("b", "second")]);
        view["jobs"][0]["additions"][0]["state"] = json!("too late");
        drafts.check_additions(&view, &mut notice);
        assert_eq!(left(&drafts), [("a", "first"), ("b", "second")]);
    }

    #[test]
    fn the_add_form_leaves_another_message_alone() {
        let view = json!({"id":"r"});
        let mut drafts = Drafts::default();
        *drafts.input("r") = "@a mine".into();
        drafts.supplemented("r", "b", "for b", "mine", true);
        assert_eq!((drafts.message("r"), left(&drafts)), ("@a mine", vec![]));
        // Not sent: kept beside the message, with the seat.
        drafts.supplemented("r", "b", "for b", "mine", false);
        drafts.supplemented("r", "", "for all", "mine", false);
        assert_eq!(drafts.message("r"), "@a mine");
        assert_eq!(left(&drafts), [("b", "for b"), ("", "for all")]);
        // The message itself was sent as the addition.
        drafts.supplemented("r", "a", "mine", "mine", true);
        assert_eq!(drafts.message("r"), "");
        // Without another message the field keeps the text and its address.
        drafts.supplemented("r", "b", "note", "", false);
        assert_eq!(drafts.message("r"), "@B note");
        assert!(drafts.pending(&view));
        drafts.supplemented("r", "", "edited", "note", false);
        assert_eq!((drafts.message("r"), left(&drafts).len()), ("edited", 2));
        // The same text for another seat is still the same message.
        *drafts.input("r") = "typed".into();
        drafts.supplemented("r", "b", "typed", "typed", true);
        assert_eq!((drafts.message("r"), left(&drafts).len()), ("", 2));
        // Text that starts with @ keeps its seat apart, where it can be sent as it is.
        drafts.supplemented("r", "b", "@QA check", "", false);
        assert_eq!(drafts.message("r"), "");
        assert_eq!(left(&drafts)[2], ("b", "@QA check"));
    }

    #[test]
    fn an_unclear_address_never_means_everyone() {
        let view = json!({"participants":[{"seat":"a","label":"Ada"},{"seat":"b","label":"Bo"}],
            "setup":{"a":"QA","b":"QA"}});
        let to = |text: &str, seat: &str| {
            let chosen = Some(seat).filter(|s| !s.is_empty());
            let to = address::recipient(&view, text, chosen).ok()?;
            Some((to.seat.map_or(String::new(), |(_, seat)| seat), to.text))
        };
        let some = |seat: &str, text: &str| Some((seat.to_owned(), text.to_owned()));
        assert_eq!(to("check", ""), some("", "check"));
        assert_eq!(to("@all check", ""), some("", "check"));
        assert_eq!(to("@bo check", ""), some("b", "check"));
        assert_eq!(to("check", "B"), some("b", "check"));
        assert_eq!(to("@QA check", "a"), some("a", "@QA check"));
        for (text, seat) in [
            ("@QA check", ""),
            ("@ghost check", ""),
            ("@a", ""),
            ("check", "c"),
        ] {
            assert_eq!(to(text, seat), None, "{text}");
        }
    }
}
