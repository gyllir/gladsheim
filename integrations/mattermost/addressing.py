"""Look up a saved group or pin a paragraph for one role. No model calls."""

import re

import texts
from texts import t
from transport import Blocked


SEATS = "abcdefgh"


def command_words(text, maxsplit=2):
    words = text.split(None, maxsplit)
    if words and words[0].lower() == "!glad":
        words[0] = "!glad"
    return words


def name(job):
    voice = job.get("voice") or {}
    if voice.get("kind") == "check":
        return t("Independent check")
    if voice:
        return "Forseti"
    return job["seat"].upper()


def active_seats(view):
    return [p["seat"] for p in view["participants"]]


FENCE = re.compile(r"(?m)^( {0,3})(`{3,}|~{3,})([^\n]*)")
INLINE = re.compile(r"(?<![\\`])(`+)(?!`).+?(?<!`)\1(?!`)|@(?!\u200b)|!\[")


def safe(text):
    def escape(match):
        if match[1]:
            return match[0]
        return "@\u200b" if match[0] == "@" else "! ["

    lines = []
    fence = ""
    for line in text.splitlines(keepends=True):
        marker = FENCE.match(line)
        if marker and fence:
            if marker[2].startswith(fence) and not marker[3].strip():
                fence = ""
        elif marker and (marker[2].startswith("~") or "`" not in marker[3]):
            fence = marker[2]
        elif not fence:
            line = INLINE.sub(escape, line)
        lines.append(line)
    return "".join(lines)


def criterion_table(text):
    if texts.current == "en":
        return safe(text)
    lines = []
    for line in text.splitlines():
        if line.startswith("Criterion | "):
            line = t("Criterion") + line[len("Criterion"):]
        elif line.startswith("Owner note:"):
            line = t("Owner note: A reviewer gave pass with an unmet criterion.")
        else:
            cells, sep, title = line.partition(" · ")
            labels = {"met":t("met"), "not met":t("not met"), "not checked":t("not checked")}
            line = " | ".join(labels.get(cell, cell) for cell in cells.split(" | ")) + sep + title
        lines.append(line)
    return safe("\n".join(lines))


def step_text(step, blind, *, duration=False):
    label = t("Step {steps}", steps=step['steps'])
    if blind or not step.get("last"):
        return label
    last = safe(step["last"].replace("`", "'"))
    last = {"Writing":t("Writing"), "Thinking":t("Thinking"), "Editing files":t("Editing files")}.get(last, last)
    if retry := re.fullmatch(r"Provider overloaded, attempt (\d+) of (\d+)", last):
        last = t("Provider overloaded, attempt {attempt} of {total}", attempt=retry[1], total=retry[2])
    label += f" · `{last}`"
    if duration:
        label += t(" · for {quiet} s", quiet=step['quiet'])
    return label


def secret_notice(data):
    scan = data.get("secrets")
    if not scan:
        return ""
    kinds = {"private key": t("private key"), "URL password": t("URL password"),
             "literal credential": t("literal credential")}
    labels = {"question": t("Question"), "quote": t("Quote"), "opposing quote": t("Opposing quote"),
              "history": t("History"), "prompt": t("Prompt"), "criterion": t("Criterion"),
              "material": "Material", "export": "Export", "pull request": t("Pull request"),
              "task": t("Assignment"), "criteria": t("Criteria"), "scope": t("Scope"), "command": t("Command"), "role": t("Role"),
              "Follow-up": t("Follow-up question"), "Decision": t("Decision"), "Evidence": t("Evidence"), "Remaining objection": t("Remaining objection")}
    if not scan["count"]:
        # One short line, or nobody reads the warning.
        return t("No known credential patterns found.") + (
            t(" Only the supplied diff was checked in Git history.") if scan["committed"] else "") + "\n"
    places = t("1 place") if scan["count"] == 1 else t("{count} places", count=scan['count'])
    lines = [t("**Warning · Possible credentials in {places}**", places=places)]
    for place in scan["places"]:
        path, kind = place["file"], place["kind"]
        if texts.current != "en":
            path, kind = labels.get(path, path), kinds.get(kind, kind)
        lines.append(safe(f"{path}:{place['line']} {kind}"))
    if scan["committed"]:
        lines.append(t("Only the supplied diff is checked in Git history."))
    lines.append(t("Only known patterns are detected. No warning does not guarantee safety."))
    return "\n".join(lines) + "\n"


def model_note(job):
    run = job.get("native") or {}
    if not run.get("family_mismatch"):
        return ""
    return t("Warning: different model family · ") + ", ".join(run["models"])


def coverage_text(item):
    if texts.current == "en" and item.get("coverage_text"):
        return item["coverage_text"]
    coverage = item.get("coverage") or {}
    if not coverage:
        return t("No coverage reported.")
    remaining = coverage.get("not_checked", t("unspecified"))
    if remaining == "nothing":
        remaining = t("nothing")
    return (t(
        "Checked: {checked}\nNot checked: {remaining}",
        checked=coverage.get('checked', t("unspecified")), remaining=remaining,
    ))


def details(job, *, notes=True):
    """What a reader needs to know beside the answer. `notes` stays off for an answer that began without them."""
    lines = [model_note(job)]
    run = job.get("native") or {}
    # The engine adds its note only for another name than the requested one.
    if notes and run.get("model_note") and not lines[0]:
        lines.append(t("Reported model · ") + ", ".join(run["models"]))
    if job.get("sources"):
        lines.append(t("For this message only · ") + ", ".join(s["label"] for s in job["sources"]))
    if (job.get("native") or {}).get("compacted"):
        lines.append(t("Session compacted."))
    if notes and job.get("unasked"):
        lines.append(t("No turn for the question to {seats}. Limit per message or turn budget reached.",
                       seats=", ".join(seat.upper() for seat in dict.fromkeys(job["unasked"]))))
    # The answer itself ends with its coverage. Only a missing one needs a word.
    if job.get("coverage") == {}:
        lines.append(coverage_text(job))
    point = job.get("point") or {}
    other = point.get("against")
    if other:
        lines.append(t(
            "P{number} · {author} paragraph {paragraph} and {other_author} paragraph {other_paragraph}",
            number=point['number'], author=point['author'].upper(), paragraph=point['paragraph'],
            other_author=other['author'].upper(), other_paragraph=other['paragraph'],
        ))
    return "".join("\n" + safe(line) for line in lines if line)


def against(pin):
    other = pin.get("against")
    return ["--against", f"{other['source']}:{other['paragraph']}"] if other else []


def limit_text(notices):
    """Only per-request notices. Provider diagnostics and balances stay private."""
    lines = []
    for notice in notices:
        who = "Claude" if notice["provider"] == "claude" else "Codex"
        if "step" in notice:
            who = t("Step {step} · {who}", step=notice['step'], who=who)
        elif "seat" in notice:
            who = f"{notice['seat'].upper()} · {who}"
        window = {"five_hour": t("5-hour limit"), "seven_day": t("Weekly limit"),
                  "seven_day_overage_included": t("Weekly limit including extra usage"),
                  "seven_day_opus": t("Opus weekly limit"), "seven_day_sonnet": t("Sonnet weekly limit"),
                  "other_primary": t("Primary limit"), "other_secondary": t("Secondary limit"),
                  "credits": t("Credits")}.get(notice["window"], t("Usage limit"))
        state = {"warning": t("warning"), "exhausted": t("exhausted"),
                 "rejected": t("request refused")}[notice["status"]]
        reset = notice.get("reset_utc") or t("unknown")
        lines.append(f"{who} · {window} · {state} · Reset {reset}")
    return "\n".join(lines)


def names(group):
    return [(group["roles"].get(s) or {}).get("name", s.upper()) for s in SEATS[:group["size"]]]


def describe(bridge):
    rows = [
        f"**{g['name']}** · "
        + " / ".join(
            f"{role} ({g['profiles'][seat]})" for seat, role in zip(SEATS, names(g))
        )
        for g in bridge.call("lineups") if g["complete"]
    ]
    if not rows:
        return t("Press z in the room after the answers to save a group.")
    hint = (t(
        "Start a conversation with `!glad group Name | Question`. Change one model for this start with "
        "`!glad group Name H=provider:model:effort | Question`. Edit the saved group in the terminal."
    ))
    if bridge.projects:
        project = next(iter(bridge.projects))
        hint += (t(
            " For independent Git reviews use `!glad group-review {project} Name | Question`. Everyone gets "
            "a Git working copy with history. See !glad repos for other projects.",
            project=project,
        ))
    return safe("\n".join(rows + [hint]))


def published(bridge, job, root=None):
    """Whether this answer reached the channel, with a root also that very thread."""
    if root:
        threads = {thread for (thread,) in bridge.db.execute(
            "SELECT s.root FROM sent_answers s JOIN outbox o ON o.id=s.key WHERE s.job=? AND o.receipt IS NOT NULL",
            (job.get("job"),))}
        # Answers from an older bridge have no recorded thread.
        if threads and root not in threads:
            return False
    return (
        job.get("answer")
        and not job.get("omission")
        and (
            job.get("delivery_status") == "sent"
            # A later part without a receipt may never have arrived. While the parts are kept,
            # only the last receipt says that all of them did. The terminal has a status instead.
            or bridge.one(
                "SELECT 1 FROM outbox WHERE id LIKE ?1||'-0' AND receipt IS NOT NULL"
                " AND NOT EXISTS(SELECT 1 FROM outbox WHERE id LIKE ?1||'-%' AND receipt IS NULL)"
                " AND (id NOT LIKE 'parts-%' OR EXISTS(SELECT 1 FROM outbox WHERE id LIKE 'complete-'||?1)"
                " OR ?2 IS NULL AND NOT EXISTS(SELECT 1 FROM drafts WHERE prefix LIKE ?1))",
                "%-" + job["job"], job.get("delivery_status"),
            )
        )
    )


def preview(bridge, root, view, op, text, say, post, signature):
    """Show the paragraph the engine pinned for this thread. It keeps the pin,
    its deadline and what must stay unchanged until the question is sent."""
    thread = ("--thread", bridge.thread(root))
    origin = ("--origin", post["id"] + ":" + signature(post))
    room = view["id"]
    if op == "quote" and text.startswith("+ ") and not request(bridge, root, view, post):
        say(t("Select a paragraph first and wait for the preview."))
        return
    select = lambda target: bridge.call("cite", "set", *thread, *origin, room, "--", target)
    pin = (select(text) if op == "quote" else
           bridge.call("cite", "switch", *thread, *origin, "--material", op, room, *(["--", text] if text else [])))
    # The engine read the room later than this bridge. What came in between was never checked here.
    moved = lambda: not pin.get("refused") and pin["after"] != view["jobs"][-1]["job"]
    if (op == "quote" and not pin.get("refused") and not moved()
            and not published(bridge, view["jobs"][pin["answer"]-1], root)):
        # The latest answer of the room is in another thread. This one may have its own.
        own = [(j.get("answer_seq") or 0, i) for i, j in enumerate(view["jobs"], 1)
               if j.get("shared") is not False and published(bridge, j, root)]
        # With a number of the owner's own this names nobody, and the first selection stays refused.
        if own and not (nearest := select(f"{text} {max(own)[1]}")).get("refused"):
            pin = nearest
    if moved():
        pin = dict(refused="stale")
    def refuse(why):
        bridge.call("cite", "drop", *thread)
        say(safe(why))
    why = pin.get("refused")
    if why == "recipient":
        refuse(t("Choose one role. ") + ", ".join(f"{p['seat'].upper()} · {p['name']}" for p in pin["people"])
               + t(". Try `!glad quote A 2.1`."))
    elif why:
        refuse({"same": t("Choose another paragraph for the opposing view."),
                "answer": t("Only answers posted here can be quoted."),
                "paragraph": t("Missing paragraph. Use `!glad quote A 2.1` to see the first paragraph of answer 2."),
                "no_source": t("No original code in this room. Start a Git review with an enabled project."),
                "none": t("Select a published paragraph with `!glad quote A 2.1` first."),
                "stale": t("Preview expired. Select again with !glad quote.")}.get(
                    why, t("Cannot ask one participant now. Check `!glad status`.")))
    if why:
        return
    source = view["jobs"][pin["answer"] - 1]
    # Only this channel knows which answers its readers have seen.
    other = pin.get("against")
    if not published(bridge, source, root) or (other and not published(bridge, view["jobs"][other["answer"] - 1], root)):
        refuse(t("Only answers posted here can be quoted."))
        return
    # The question of the last check comes back with it. It may have been asked at the terminal.
    if pin["question"] and not published(bridge, view["jobs"][-1], root):
        refuse(t("Select a published paragraph with `!glad quote A 2.1` first."))
        return
    body = preview_text(bridge, view, pin)
    if len(body) > 3800:
        refuse(t("Paragraph too long to preview. Select it in the terminal."))
        return
    if not say(safe(body)):
        raise Blocked("Missing quote preview")


def preview_text(bridge, view, pin):
    source = view["jobs"][pin["answer"] - 1]
    seat, question = pin["seat"], pin["question"]
    person = next(p for p in view["participants"] if p["seat"] == seat)
    role = (view.get("setup") or {}).get(seat) or person["label"]
    other = pin.get("against")
    if other:
        second = view["jobs"][other["answer"] - 1]
        comparison = (t(
            "\n\n**Opposing view · Answer {answer} · {seat} · Paragraph {paragraph}**\n",
            answer=other['answer'], seat=name(second), paragraph=other['paragraph'],
        )
                      + "\n".join("> " + s for s in other["excerpt"].splitlines())
                      + t("\nWhich claim holds up against the evidence? Both may fail."))
    else:
        comparison = t(
            "\nWithout an opposing view the reviewer will try to refute the claim. Select a second paragraph "
            "with `!glad quote + 2.1`."
        )
    body = (
        t(
            "**Answer {answer} · {seat} · Paragraph {paragraph} of {of}**\n",
            answer=pin['answer'], seat=name(source), paragraph=pin['paragraph'], of=pin['of'],
        )
        + "\n".join("> " + s for s in pin["excerpt"].splitlines())
        + comparison
        + t(
            "\n\nOnly **{role}** answers. {participants}\n",
            role=role,
            participants=t("Both roles and everyone in the private thread can read along.") if len(view['participants'])==2 else t("The answer appears in the private thread."),
        )
        + t(
            "Send `!glad ask Question` in the thread or `!glad cancel`. Change the selection with `!glad "
            "quote Role Answer.Paragraph`."
        )
    )
    body += (t("\nThis seat uses a running session with its own history.") if person.get("session") else "")
    body += t(
        "\n`!glad fresh Question` asks for an independent review with the same profile, without session "
        "history or role."
    )
    if bridge.conversation:
        body += t(" A plain message in this thread asks the question directly.")
    scope = t("Original code at commit ") + pin["revision"] if pin["material"] == "original" else t("Only the argument in the excerpt")
    if other and pin["material"] != "original":
        scope = t("Only the two claims")
    body += t("\n{scope} · {profile}. No other attachments.", scope=scope, profile=pin['profile'] or t("Session"))
    if view.get("purpose") == "review":
        body += t("\nSwitch with `!glad original Role` or `!glad argument Role`.")
    if question:
        body += t(
            "\nRepeat the last question with `!glad ask` or enter a new one.\n> {question}",
            question=question.replace(chr(10), chr(10)+'> '),
        )
    return secret_notice(pin) + body


def request(bridge, root, view, question):
    """The pinned paragraph, if the engine still holds it and its post is unchanged."""
    pin = bridge.call("cite", "show", "--thread", bridge.thread(root))
    if pin.get("refused") or pin["room"] != view["id"]:
        return None
    if any(not published(bridge, view["jobs"][item["answer"]-1], root) for item in (pin, pin.get("against")) if item):
        return None
    post, _, stamp = pin["origin"].partition(":")
    try:
        bridge.checked(root, post, stamp)
        key = "notice-"+post
        if not bridge.one("SELECT 1 FROM outbox WHERE id=?", key):
            return None
        # An existing intent only permits recovery of the exact preview.
        body = safe(preview_text(bridge, view, pin))
        receipt = bridge.send(root, key, body)
        card = bridge.channel.get(receipt)
        if (card.get("user_id") != bridge.channel.bot or card.get("root_id") != root
                or card.get("message") != body or card.get("edit_at") or card.get("delete_at")
                or not card.get("create_at") or question["create_at"] <= card["create_at"]):
            return None
    except Blocked:
        return None
    return pin
