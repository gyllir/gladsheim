"""Private one-owner Mattermost pilot. The local engine owns every turn."""
import argparse
import difflib
import hashlib
import itertools
import json
import os
import re
from pathlib import Path
import secrets
import sqlite3
import subprocess
import sys
import time
import tempfile

import addressing
import assignment
import projects
import sources
import steps
import fresh
import successor
import texts
from texts import t
from transport import Blocked, Channel, InvalidPost, Uncertain, identifier, transient, unposted


def tool_warning():
    return t("A tool failed. The review may be incomplete.")


def tally_help():
    return t(
        "`!glad tally` shows contributions and usage by profile across all rooms. Use `!glad tally 30` for "
        "the last 30 days."
    )

# One command per line. New commands get a line in their group, never another sentence.


def manual_groups():
    return [
        (t("Start in the channel"), [
            (t("issue URL Question"), t("preview a public GitHub issue or pull request as a source")),
            (t("chat Question"), t("A and B answer in turn")),
            (t("solo Question"), t("only A receives your text")),
            (t("brainstorm Topic"), t("gather ideas")),
            (t("review Proposal"), t("independent opinions hidden until reveal")),
            ("groups", t("list and start saved groups")),
            (t("group NAME | Question"), t("start with a saved group")),
        ]),
        (t("Ask and answer in the thread"), [
            (t("next Question"), t("ask everyone. Plain text works in conversation mode")),
            (t("a Question"), t("ask only A")),
            (t("b Question"), t("ask only B")),
            (t("c Question"), t("ask only C. Also works for D through H")),
            (t("@A Question"), t("address by seat or name")),
            (t("name B Skeptic"), t("rename seat B and keep its history")),
            (t("change-group NAME"), t("preview a new group with the existing history in this thread")),
            (t("d20 Question"), t("roll for order")),
            (t("order round-robin"), t("set the order from now on. Also `together` or `d20`")),
            ("vm on", t("let the agents run commands and tests in disposable virtual machines")),
            ("vm off", t("run the agents without a virtual machine again")),
            ("reveal", t("reveal answers together. List 2 to 20 criteria on separate lines for individual verdicts")),
            (t("reveal partial"), t("permanently omit missing answers after confirmation")),
            ("add Text", t("add to running turns. `add B Text` targets only B")),
            ("correct Text", t("save a correction for later")),
        ]),
        (t("Control and inspect"), [
            ("status", t("status, order and context per seat")),
            (t("catch-up"), t("new answers since last read and open points")),
            ("highlights", t("questions, objections, proposals and repetitions")),
            (t("compare"), t("changes since the previous revision")),
            (t("extend 20"), t("add 20 turns")),
            (t("extend 24h"), t("add 24 hours")),
            ("pause", t("pause the conversation")),
            ("resume", t("resume the conversation")),
            ("resume at reset", t("schedule one more turn after a usage limit")),
            ("resume cancel", t("cancel the scheduled continuation")),
            ("pass A", t("record no answer for an uncertain turn after the client ends")),
            ("unrequest", t("withdraw a pending one-off request")),
            ("interrupt", t("cancel only this round")),
            ("stop", t("end the conversation")),
            ("board", t("show or move the channel overview")),
            ("board off", t("end the overview")),
            ("inbox", t("due points and decisions first, then open points, completed reviews and assignments")),
            ("waiting", t("open points, steps, completed reviews and assignments here")),
            ("tally 30", t("contributions and usage by profile over the last 30 days")),
            ("context", t("shared sources")),
            ("defaults", t("profiles and limits for new conversations")),
            ("readers", t("confirm readers after a change")),
            ("help all", t("list all commands")),
        ]),
        (t("Check claims"), [
            ("quote B 2.1", t("select a paragraph. `quote + 1.1` adds an opposing view")),
            ("quote A 1.1", t("ask A about paragraph 1 of answer 1, even if A wrote it")),
            (t("points"), t("all points with excerpts, status, earlier rejections and missing locations")),
            (t("ask P1 P3 | Question"), t("ask A about up to five open points. Question optional. For B start with ask B P1 P3")),
            (t("ask Question"), t("check the selected paragraph")),
            (t("fresh Question"), t("ask a fresh client to check the selected paragraph")),
            (t("recheck P2 criterion Text"), t("check a point again. Also `question` or `material`")),
            (t("defer P1 | Reason"), t("defer a point")),
            (t("defer P1 until 2027-01-15 | Reason"), t("defer a point with a revisit date")),
            (t("decide Decision until 2027-01-15 | Evidence"), t("decide with a revisit date")),
            (t("revisit 2027-01-15"), t("change the decision revisit date")),
            (t("revisit none"), t("clear the revisit date")),
        ]),
        (t("Make a decision"), [
            ("step start B", t("Forseti asks one question at a time")),
            ("step 1", t(
                "number or text. Yes and No select matching options. Use ok for the recommendation, "
                "or yes if no option is named Yes"
            )),
            ("step stop", t("end decision steps. Just say stop in conversation mode")),
            ("forseti A", t("summarize agreement, disagreement and gaps")),
            ("forseti fresh A", t("same with a fresh moderator")),
            (t("guide NAME"), t("next guide step")),
            (t("decide Decision | Evidence"), t("close the topic")),
            ("why", t("history and reasons")),
            ("adr P1 P2", t("draft from selected points without saving a file")),
            ("export", t("post the detailed decision record here")),
            (t("export reader"), t("post a reader copy without internal identifiers")),
            (t("continue"), t("list linked conversations")),
            (t("continue Question"), t("follow up on the decision, then `continue yes` or `continue no`")),
        ]),
        (t("Plan with Forseti in the channel"), [
            (t("advice B Goal | Question"), t("suggest a process, roles and a main question")),
            (t("clarify Answer"), t("answer Forseti's question")),
            ("adopt", t("start the conversation with this plan")),
        ]),
    ]


def manual_code():
    return [
        (t("Discuss code"), [
            ("repos", t("select enabled projects")),
            (t("group-review NAME Group | Question"), t("review a project with a saved group")),
            (t("source NAME --issue URL Question"), t("include a GitHub issue or pull request")),
            (t("source NAME Question"), t("review a project independently")),
            (t("source NAME --base main Question"), t("review changes since `main`. Check for credential warnings")),
            (t("source NAME --test Question"), t("run the approved project test first")),
            (t("source NAME --template Diagnosis Question"), t("check possible causes independently")),
            (t("source NAME --template \"Requirements and rules\" Question"), t("check requirements and project rules separately")),
        ]),
        (t("Assign changes in the Git thread"), [
            (t("work Codex implements, Claude reviews"), t("draft an assignment. Approve with ✅")),
            (t("fix red-green Assignment"), t("also run the project test on the base with the changed tests")),
            (t("work --template NAME Assignment"), t("use template criteria. `--criteria TEXT` takes precedence")),
            (t("fix Assignment"), t("direct correction without a decision")),
            ("work", t("assignment status, current step and duration")),
            (t("work accept | Reason"), t("inspect the diff and accept with ✅. Reason optional")),
            ("work answer Text", t("answer in the same thread and continue with one more call")),
            ("work stop", t("decline or end")),
            (t("work adopt | Message"), t("adopt accepted work as a branch. Commit message optional")),
        ]),
    ]


ALIASES = {"w20": "d20", "mehr": "extend", "weiter": "continue", "vergleich": "compare",
           "neu": "catch-up", "punkte": "points", "wechsel": "change-group"}
CARD_REPLIES = {"pick", "start", "refresh", "back", "cancel", "retry", "adjust", "drop",
                "confirm", "reject", "fixed", "flag", "original", "argument", "discard"}
HIDDEN = {"link", "repo", "project", "invite", "share", "withdraw", "grant", "release",
          "watch", "read", "unwatch"}
# Only command names are needed for routing. Render help in the channel language on demand.
COMMANDS = {ALIASES.get(word, word) for _, rows in manual_groups() + manual_code()
            for cmd, _ in rows for word in [cmd.split()[0].lower()]}
KNOWN = COMMANDS | {"mention", "stell", "stelle", *addressing.SEATS} | CARD_REPLIES | HIDDEN


def point_status():
    return {"open": t("open"), "deferred": t("deferred"), "confirmed": t("confirmed"), "rejected": t("rejected"), "fixed": t("fixed")}


def highlights():
    return {"Question": t("Question"), "Objection": t("Objection"), "Proposal": t("Proposal"), "Repeated": t("Repeated"),
              "State": t("State"), "Agreement": t("Agreement"), "Disagreement": t("Disagreement"), "Gap": t("Gap"),
              "No reply": t("No reply"), "Standstill": t("Standstill"), "Uncertain": t("Uncertain"), "Decide": t("Decide"),
              "Criterion": t("Criterion"), "Recommended": t("Recommended"), "Not usable": t("Not usable"),
              "Basis": t("Basis"), "Missing fact": t("Missing fact"), "Blocks": t("Blocks"), "Back to you": t("Back to you")}


def date_hint():
    return t("Choose today or a later date, such as 2030-01-15 or 15.01.2030.")


def iso_day(text):
    day = re.fullmatch(r"(\d{1,2})\.(\d{1,2})\.(\d{4})", text)
    return f"{day[3]}-{day[2]:0>2}-{day[1]:0>2}" if day else text


def place_note(text):
    label, sep, reason = text.partition(": ")
    label = label.replace("place not found in this commit", t("place not found in this commit"))
    return label.replace("earlier rejected as P", t("earlier rejected as P")) + sep + reason


def revisit_label(item):
    if not item.get("revisit"):
        return ""
    return (t(" · due on ") if item.get("due") else t(" · revisit on ")) + item["revisit"]


def german_record(report):
    """Translate record labels. Leave the quoted evidence and answers intact."""
    if texts.current == "en":
        return report
    labels = {
        **point_status(), "Revisit": t("Revisit"), "Owner": t("Owner"), "Objection": t("Objection"), "Acceptance": t("Acceptance"),
        "No answer (missing)": t("No answer (missing)"), "No answer (passed)": t("No answer (passed)"), "Session compacted": t("Session compacted"),
        "Criterion verdicts": t("Criterion verdicts"), "Assignment criterion verdicts": t("Assignment criterion verdicts"),
        "Criterion": t("Criterion"), "Supplement": t("Supplement"), "No response recorded.": t("No response recorded."),
        "Supplement omitted from reader copy.": t("Supplement omitted from reader copy."),
        "Last check used an argument, not the commit": t("Last check used an argument, not the commit"),
        "Decision record": t("Decision record"), "Question": t("Question"), "Decision": t("Decision"), "Evidence": t("Recorded evidence"),
        "Architecture decision record (draft)": t("Architecture decision record (draft)"),
        "Evidence as recorded by the decision maker": t("Evidence as recorded by the decision maker"), "No project revision": t("No project revision"),
        "Decision owner (declared)": t("Decision owner (declared)"), "Scope": t("Scope"), "Remaining objection": t("Remaining objection"),
        "Follow-up": t("Follow-up"), "Acceptance criteria": t("Acceptance criteria"), "Review record": t("Review record"),
        "Rationale": t("Rationale"), "Consequences and follow-up": t("Consequences and follow-up"), "Dissent": t("Dissent"),
        "Options to evaluate": t("Options to evaluate"), "Open questions": t("Open questions"),
        "Evidence and objections": t("Evidence and objections"), "Reviewer response": t("Reviewer response"),
        "Pending human decision": t("Pending human decision"), "Decision expired": t("Decision expired"), "Unassigned": t("Unassigned"), "Pending": t("Pending"),
        "To evaluate": t("To evaluate"), "No unresolved points in this selection.": t("No unresolved points in this selection."),
        "See individual points. Overall dissent has not been recorded.": t("See individual points. Overall dissent has not been recorded."),
        "Shared question": t("Shared question"), "Speaking order": t("Speaking order"), "Answer": t("Answer"),
        "Follow-up question": t("Clarification"), "Current assessment": t("Current assessment"), "Perspective": t("Perspective"),
        "Sources for this message only": t("Sources for this message only"),
        "Room sources from this turn": t("Room sources from this turn"), "Coverage": t("Coverage"),
        "Unshared exchange omitted.": t("Unshared exchange omitted."),
        "No changes to the recorded fields.": t("No changes to the recorded fields."),
        "No overall objection recorded. See individual findings for disagreements.": t("No overall objection recorded. See individual findings for disagreements."),
        "Source files and private notes are not attached. Check cited evidence before relying on it.":
            t("Source files and private notes are not attached. Check cited evidence before relying on it."),
        "Isolation: trusted local account, separate Git clones, no sandbox.":
            t("Isolation: trusted local account, separate Git clones, no sandbox."),
    }
    def translate(line):
        prefix = line[:len(line) - len(line.lstrip("# "))]
        if line.startswith((" ", "-", "+")):
            return line
        value = line[len(prefix):]
        if value.startswith(("place not found in this commit", "earlier rejected as P")):
            return prefix + place_note(value)
        if value.startswith("Revisit "):
            return prefix + t("Revisit on ") + value[8:]
        if value in labels:
            return prefix + labels[value]
        if value.endswith(" changed"):
            field = value[:-8]
            return labels.get(field, field.replace(" evidence", t(" evidence")).replace(" objection", t(" objection"))) + t(" changed")
        if re.fullmatch(r"P[0-9]+ · [a-z]+", value):
            point, status = value.split(" · ")
            return prefix + point + " · " + point_status().get(status, status)
        if value.startswith("Answer · Turn "):
            return value.replace("Answer · Turn ", t("Answer · Turn ")).replace(" · paragraph ", t(" · paragraph "))
        if value.startswith("Owner addition · Turn "):
            _, turn, seat, state = value.split(" · ")
            return t(
                "Owner addition · Turn {turn} · {seat} · {state}",
                turn=turn[5:], seat=seat, state=addition().get(state, state),
            )
        for key, title in (("Room question to", t("Room question to")), ("Question about", t("Question about")),
                           ("Quoted from", t("Quoted from")), ("Source", t("Source")), ("Opposing source", t("Opposing source")),
                           ("Evidence basis", t("Evidence basis")), ("Unresolved when decided", t("Unresolved when decided")),
                           ("Assessment", t("Assessment")), ("Current assessment", t("Current assessment")),
                           ("Earlier assessment", t("Earlier assessment")), ("Coverage", t("Coverage")),
                           ("Decision", t("Decision")), ("Room", t("Room")), ("Reviewer", t("Reviewer")), ("Seat", t("Seat")),
                           ("Previous", t("Previous")), ("Current", t("Current")), ("Earlier only", t("Earlier only")),
                           ("Current only", t("Current only")), ("Evidence revision", t("Evidence revision"))):
            if value.startswith(key + " "):
                value = title + value[len(key):]
                break
        return prefix + (value.replace(" · Turn ", t(" · Turn ")).replace(" at ", t(" at ")).replace(" · revision ", t(" · revision "))
                         .replace(" · paragraph ", t(" · paragraph ")).replace(" · basis ", t(" · basis "))
                         .replace(" · last check without an answer · argument only", t(" · last check without an answer · argument only"))
                         .replace(" · last check without an answer · ", t(" · last check without an answer · "))
                         .replace("(room revision)", t("(room revision)")).replace("Reviewer ", t("Reviewer ")))
    report = re.sub(r"(?m)^(## Criterion verdicts|Assignment criterion verdicts)\n\n((?:    .+\n)+)",
                    lambda m: m[1]+"\n\n"+"\n".join("    "+line for line in addressing.criterion_table(
                        "\n".join(line[4:] for line in m[2].splitlines())).splitlines())+"\n", report)
    return "\n".join(map(translate, report.split("\n")))


def manual(groups):
    return "\n".join("##### " + title + "\n" + "\n".join(f"- `!glad {command}` · {effect}" for command, effect in rows)
                     for title, rows in groups)


def point_question(item):
    return {"specification":t("Not checkable · missing specification"),
            "written project rules":t("Not checkable · missing written project rules")}.get(
                item.get("missing_source"), {"Is this finding right, and does it still hold?": t("Is this finding right, and does it still hold?")}.get(
                    item.get("question"), addressing.safe(item.get("question") or "")))


def tally_posts(data):
    days = data["days"]
    period = t("all time") if days is None else (t("last 24 hours") if days == 1 else t("last {days} days", days=days))
    title = t("**Contributions by profile · {period}**", period=period)
    if not data["rows"]:
        yield title + t("\n\nNo answers or findings.")
        return
    post = title
    for fields, labels in [
        ("findings confirmed fixed rejected deferred open alone no_location not_checkable",
         t("Findings|Confirmed|Fixed|Rejected|Deferred|Open|Alone|No location|Not checkable")),
        ("turns writer reviewer pass fix question input cached output reported_usd tool_issues unanswered",
         t("Turns|Writer steps|Review steps|Pass|Fix|Question|Input|Cached input|Output|USD|Tool issues|Unanswered")),
    ]:
        fields = fields.split()
        header = t("\n\n|Profile|{labels}|\n|", labels=labels) + "---|" * (len(fields) + 1)
        first = True
        for row in data["rows"]:
            profile = row["profile"]
            if profile == "running session":
                if "turns" in fields:
                    continue
                profile = t("Running session")
            cells = ["–" if row[k] is None else f"{row[k]:.4f}".replace(".", "," if texts.current == "de" else ".") if k == "reported_usd"
                     else str(row[k]) for k in fields]
            line = f"\n|`{profile}`|" + "|".join(cells) + "|"
            if len((post + (header if first else "") + line).encode()) > 3500:
                yield post
                post, first = title, True
            post += (header if first else "") + line
            first = False
    legend = (t(
        "Fixed also counts as confirmed. Each finding counts for the first profile with its latest visible "
        "verdict. Alone means confirmed in a room with at least two participants where no other profile "
        "reported a finding on the same or adjacent lines in the same file. No location counts findings "
        "without a location. Hidden points stay hidden. Deleted rooms are excluded.\n\nTurns count in the "
        "room. The three review verdicts apply to assignments. Tool issues count per call. Usage includes "
        "interrupted calls and superseded and stopped rooms. Input includes cached tokens. Only reported "
        "values count. A dash means missing data. Each call in a resumed session counts once. The original "
        "call sets the period. Assignment steps use the assignment start."
    ))
    if len((post + "\n\n" + legend).encode()) > 3500:
        yield post
        post = title
    yield post + "\n\n" + legend


def now():
    return int(time.time()*1000)


def since(seconds):
    for unit, size in ((t("days"), 86400), ("h", 3600)):
        if seconds >= 2 * size:
            return t("{value} {unit} ago", value=seconds // size, unit=unit)
    return t("{value} min ago", value=seconds // 60)


def order_labels():
    return {"draft": t("Draft"), "held": t("held"), "paused": t("paused"),
         "uncertain": t("outcome uncertain"), "complete": t("complete, awaiting acceptance")}


def addition():
    return {"waiting": t("waiting for confirmation"), "taken in": t("taken in"), "too late": t("too late")}


def additions(jobs, selected=None):
    lines = []
    for job in jobs:
        if job.get("shared") is False:
            continue
        for entry in job.get("additions", []):
            if selected is not None and entry["seq"] not in selected:
                continue
            line = t(
                "{seat} · Addition {seq} · {state}",
                seat=addressing.name(job), seq=entry['seq'], state=addition()[entry['state']],
            )
            if entry["state"] == "too late":
                if entry.get("text"):
                    line += " · " + addressing.safe(entry["text"][:120])
                line += t(" · After the round send it as a question with `!glad next Text`.")
            lines.append(line)
    return "\n".join(lines)


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


# One thread per room. Once the opening thread shows another room, the newest follow-up stands in.
ROOM_THREADS = """
    SELECT root,room,stamp,topic FROM (
        SELECT a.*,row_number() OVER (PARTITION BY a.room ORDER BY
            a.root=a.topic OR a.root IN (SELECT root FROM review_threads) DESC,l.rowid DESC) AS place
        FROM active_threads a LEFT JOIN links l ON l.root=a.root)
    WHERE place=1"""


class ChangedTopic(InvalidPost):
    """The new message is valid but the opening post has changed."""


class PreparationFailed(Blocked):
    """The engine declined this request before any room or turn was saved."""

    def describe(self):
        info = self.args[0]
        def local(key):
            return re.sub(r"[^a-zA-Z0-9._:/ +~-]", "_", str(info[key]))[:250]
        hint = {
            "space": t("Insufficient space or quota. Free space or check your quota."),
            "access": t("Check the working directory. Allow creating, writing, renaming and deleting files."),
            "unknown": t("Space requirements unknown. Check the disk and local Git objects."),
            "lfs": t("Git LFS content missing. Choose a self-contained revision."),
            "git": t("Update Git on the engine host to 2.45 or later."),
            "submodules": t("Missing submodules. Choose a self-contained revision."),
        }.get(info["kind"], t("Copy failed. Check source, revision and permissions."))
        if info["kind"] == "changed":
            hint = sources.checkout_change(info)
        label = f"**{local('host')}** · " + hint
        if info.get("copy"):
            label += t(" Copy {copy} of {copies}.", copy=info['copy'], copies=info['copies'])
        if info.get("estimate") is not None and info.get("available") is not None:
            mib = 1024**2
            label += (t(
                " {available} MiB free before copying. Estimated {estimate} MiB needed for {copies} copies.",
                available=info['available']//mib, estimate=(info['estimate']+mib-1)//mib,
                copies=info['copies'],
            ))
        return label + t("\nWorking directory `{directory}` · No model started.", directory=local('directory'))


def build():
    """Release and source state of the Gladsheim binary this bridge calls."""
    try:
        return subprocess.run([os.environ.get("GLADSHEIM_BIN", "gladsheim"), "--version"], stdin=subprocess.DEVNULL,
                              capture_output=True, text=True, timeout=10).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return ""


def engine(*args, timeout=40, files=None, on_slow=None):
    env = dict(os.environ)
    env.pop("CREDENTIALS_DIRECTORY", None)
    if args[0] in ("adr", "compare", "export", "reading-copy", "catch-up", "highlights", "show", "why"):
        args = ("--channel-report", *args)
    command = [os.environ.get("GLADSHEIM_BIN", "gladsheim"), "--json", *args]
    if on_slow:
        # Keep the original CLI request alive through its 90-second engine timeout.
        with subprocess.Popen(command, env=env, stdin=subprocess.DEVNULL,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
            try:
                try:
                    out, err = child.communicate(timeout=timeout)
                except subprocess.TimeoutExpired:
                    on_slow()
                    out, err = child.communicate(timeout=60)
            except BaseException:
                child.kill()
                raise
            process = subprocess.CompletedProcess(command, child.returncode, out, err)
    else:
        process = subprocess.run(command, env=env, stdin=None if files else subprocess.DEVNULL,
                                 input=json.dumps(files, ensure_ascii=False).encode() if files else None,
                                 capture_output=True, timeout=timeout)
    if process.returncode:
        try:
            error = json.loads(process.stdout)
        except (ValueError, UnicodeError):
            error = {}
        if isinstance(error, dict) and error.get("v") == 1 and isinstance(error.get("workspace_problem"), dict):
            raise PreparationFailed(error["workspace_problem"])
        error = Blocked("Check local engine and turn state")
        error.detail = process.stderr.decode(errors="replace").strip().removeprefix("Error: ")[:500]
        login = re.search(r"(claude|codex) is not signed in with the owner's subscription on ([\w.-]+)\. ", error.detail)
        if login:
            error.login = t("Not sent. No turn used. {client} on {host}.", client=login[1], host=login[2]) + " " + t("Sign in again.")
        if "Codex needs a ChatGPT login in auth.json" in error.detail:
            if host := re.search(r" Host ([\w.-]+)\. Nothing started", error.detail):
                error.login = assignment.codex_login() + " · " + host[1]
            error.detail = assignment.codex_login()
        raise error
    reply = json.loads(process.stdout)
    if reply.get("v") != 1:
        raise Blocked("Unsupported engine version")
    return reply["data"]


def signature(p):
    return digest([p.get(k) for k in ("id", "channel_id", "root_id", "user_id", "message",
                                     "edit_at", "create_at", "file_ids", "type")])


def standing(view):
    return {"together":t("Together"), "d20":t("D20 each round")}.get(
        view["next_order"], t("Round robin, ") + str(view.get("first") or "a").upper() + t(" starts"))


# The engine names the reason (`can`), this channel words it.


def continuation(view):
    if reason := view.get("continuation_reason"):
        return t("Continuation cancelled.") + " " + continuation_problem(reason)
    item = view["continuation"]
    who = (t("Step {number}", number=item["step"]) if "step" in item
           else t("Seat {letter}", letter=item["seat"].upper()))
    return t("Scheduled · {who} · {profile} · {local} local ({utc} UTC) · one more turn. Cancel with `!glad resume cancel`.",
             who=who, profile=item["profile"], local=item["local"], utc=item["utc"])


def continuation_problem(detail):
    reasons = {
        "No current turn": t("No current turn was refused because of a usage limit."),
        "More than one seat": t("More than one seat reached a usage limit."),
        "No scheduled continuation": t("No continuation is scheduled."),
        "No reset time": t("The provider reported no reset time."),
        "Deadline": t("The deadline is too early. Check `!glad extend`."),
        "budget": t("Check the remaining turn budget."),
        "Native execution": t("Native execution is disabled."),
        "already scheduled": t("A continuation is already scheduled."),
        "Cancelled by owner": t("Cancelled by owner."),
        "paused": t("Paused."),
        "Room stopped": t("Room stopped."),
        "Room decided": t("Room decided."),
        "permission changed": t("Work permission changed."),
        "changed": t("The room, profile or assignment changed."),
        "answered or passed": t("The turn was answered or passed."),
        "six hours": t("More than six hours late."),
        "Could not start": t("The client could not start."),
    }
    return next((message for key, message in reasons.items() if key in detail),
                t("Check the usage limit and continuation with `!glad status`."))


def turn_problem(job):
    if start := job.get("not_sent"):
        reason = t("Not sent. No turn used. {client} on {host}.",
                   client=start["provider"], host=addressing.safe(start["host"]))
        if job.get("login_required"):
            return reason + " " + (t("Sign in to Docker Sandboxes.") if job.get("vm") else t("Sign in again."))
        if job.get("failure") == "sandbox":
            return reason + " " + (t("The VM could not start.") if job.get("vm") else assignment.codex_sandbox())
        return reason + " " + t("The client could not start.")
    if job.get("omission") == "missing":
        reason = t("No answer received.")
        if job.get("provider_message"):
            reason += " " + t("Provider: {message}", message=addressing.safe(job["provider_message"]))
        if job.get("login_required"):
            reason += " " + (t("Sign in to Docker Sandboxes.") if job.get("vm") else t("Sign in again."))
        if job.get("failure") == "empty":
            reason += " " + t("The client returned an empty answer.")
        if job.get("failure") == "usage_limit" and not job.get("limits"):
            reason += " " + t("Usage limit reached.")
        return reason
    if job["state"] == "uncertain" and not job.get("voice"):
        return t("Check delivery. If no answer arrived, use `!glad pass {seat}` after the client ends.",
                 seat=job["seat"].upper())
    return ""


def stalled(view):
    """After an interruption the turns behind it stay ready, but nothing starts them any more."""
    jobs = [j for j in view["jobs"] if not j.get("voice")]
    if ((view.get("can") or {}).get("interrupt") != "ok" or Bridge.answering(view, jobs)
            or any(j["state"] == "uncertain" for j in jobs)
            or not any(j["state"] == "ready" and not j.get("not_sent") for j in jobs)):
        return ""
    seats = [j["seat"].upper() for j in jobs if j["state"] in ("ready", "waiting")]
    return t("Not started: {seats}. If nothing happens, end this round with `!glad interrupt`, then use `!glad resume`.",
             seats=", ".join(seats))


def refused(view=None):
    return {
        "busy": view and stalled(view) or t("Message not queued. The current round is still running."),
        "paused": t("Paused. Resume with `!glad resume`."),
        "blind": t("Opinions hidden. Reveal together with `!glad reveal`."),
        "closed": t("Closed. Start a new topic with `!glad chat Question`."),
        "expired": t("Conversation time expired. Extend with `!glad extend 24h`."),
        "budget": t("Too few turns left. Add turns with `!glad extend 20`."),
    }


class Approvals:
    """One-time approvals live in the engine: it decides deadline, single use and content."""

    def __init__(self, call):
        self.call = call

    def grant(self, scope, binding, ttl=600, replace=False):
        return self.call("approval", "grant", "--scope", scope, "--binding", binding, "--ttl", str(ttl),
                         *(["--replace"] if replace else []))["code"]

    def redeem(self, code, scope, binding):
        self.call("approval", "redeem", code, "--scope", scope, "--binding", binding)

    def check(self, code, scope, binding):
        self.call("approval", "redeem", code, "--scope", scope, "--binding", binding, "--check")

    def withdraw(self, scope):
        self.call("approval", "withdraw", "--scope", scope)


class Bridge:
    def call(self, *args, **options):
        try:
            return self.engine(*args, **options)
        except (Blocked, OSError, ValueError, subprocess.SubprocessError) as error:
            error.side = "Engine"
            raise

    def __init__(self, channel, config, state, call=engine):
        self.channel = channel
        self.desktop_home = None
        self.last = {}
        self.addition_posts = {}
        self.work_posts = {}
        self.engine = call
        self.desktop = config.get("desktop", True)
        if not isinstance(self.desktop, bool):
            raise Blocked("Expected a boolean for desktop")
        # `profiles` stays readable: it is part of the scope of rooms opened with it.
        if config.get("shared_defaults") is not True:
            raise SystemExit("The bridge has no recipients of its own. Set shared_defaults to true; "
                             "`gladsheim configure --import-room FILE` takes over a room's existing pair first.")
        self.projects = config.get("projects", {})
        self.room_projects = dict(self.projects)
        self.source_views = {}
        self.sources_checked = 0
        aliases = set()
        for name, spec in self.projects.items():
            alias = projects.github_alias(spec)
            if "github_snapshot" in spec:
                if ("github" in spec or "github_pinned" in spec or len(spec.get("revision",""))!=40
                        or type(spec.get("reserve_mib")) is not int or spec["reserve_mib"]<=0):
                    raise Blocked("Pin one public commit and specify a positive reserve_mib")
            if "github_pinned" in spec or "github" in spec or "github_snapshot" in spec:
                if (("github_pinned" in spec and "github" in spec)
                        or not isinstance(alias, str) or not projects.SLUG.fullmatch(alias)
                        or alias.casefold() in aliases or alias.split("/")[1] in (".", "..")):
                    raise Blocked("Choose one unique GitHub mapping per project")
                aliases.add(alias.casefold())
            if (not re.fullmatch(r"[a-zA-Z0-9_.-]+", name)
                    or not Path(spec["path"]).is_absolute()
                    or not re.fullmatch(r"[a-f0-9]{40}(?:[a-f0-9]{24})?", spec["revision"])):
                raise Blocked("Pin each allowed project by absolute path and full commit")
        self.conversation = config.get("conversation", False)
        if not isinstance(self.conversation, bool):
            raise Blocked("Expected a boolean for conversation")
        self.state_file = Path(state) if str(state) != ":memory:" else Path(tempfile.mkdtemp()) / "memory"
        self.approvals = Approvals(call)
        self.db = sqlite3.connect(state, isolation_level=None)
        self.db.execute("CREATE TABLE IF NOT EXISTS readers(id TEXT PRIMARY KEY)")
        channel.readers = {r[0] for r in self.db.execute("SELECT id FROM readers")}
        self.db.executescript("""
            CREATE TABLE IF NOT EXISTS work_threads(room TEXT PRIMARY KEY,root TEXT,ticket TEXT);
            CREATE TABLE IF NOT EXISTS work_cards(room TEXT PRIMARY KEY,root TEXT,msg TEXT,signature TEXT,
                card TEXT,stamp TEXT,body TEXT,created INTEGER);
            CREATE TABLE IF NOT EXISTS mobile(
                code_hash TEXT PRIMARY KEY, room TEXT, issued INTEGER, snapshot TEXT,
                root TEXT UNIQUE, stamp TEXT, closed INTEGER DEFAULT 0);
            CREATE TABLE IF NOT EXISTS desktop_posts(room TEXT PRIMARY KEY, root TEXT UNIQUE, stamp TEXT);
            CREATE TABLE IF NOT EXISTS desktop_origins(room TEXT PRIMARY KEY,root TEXT,stamp TEXT);
            CREATE TABLE IF NOT EXISTS sent_answers(room TEXT,root TEXT,job TEXT,key TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS previews(
                post TEXT PRIMARY KEY,root TEXT,code TEXT UNIQUE,stamp TEXT,created INTEGER,
                consumed INTEGER DEFAULT 0);
            CREATE TABLE IF NOT EXISTS shown_points(
                root TEXT, room TEXT, num INTEGER, version INTEGER, guard TEXT NOT NULL,
                PRIMARY KEY(root,room,num));
            CREATE TABLE IF NOT EXISTS asides(room TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS queued(room TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS preparation(root TEXT PRIMARY KEY,stamp TEXT,request TEXT);
            CREATE TABLE IF NOT EXISTS cursor(scope TEXT PRIMARY KEY,ts INTEGER);
            CREATE TABLE IF NOT EXISTS board(scope TEXT PRIMARY KEY,post TEXT,checked INTEGER);
            CREATE TABLE IF NOT EXISTS inbox(id TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS received(id TEXT PRIMARY KEY,stamp TEXT,created INTEGER,room TEXT,last_job TEXT);
            CREATE TABLE IF NOT EXISTS rooms(root TEXT PRIMARY KEY,room TEXT UNIQUE,stamp TEXT);
            CREATE TABLE IF NOT EXISTS pending(id TEXT PRIMARY KEY,root TEXT UNIQUE,
                stamp TEXT,jobs TEXT,stage TEXT);
            CREATE TABLE IF NOT EXISTS room_status(
                root TEXT PRIMARY KEY,msg TEXT,stamp TEXT,jobs TEXT,receipt TEXT,completed TEXT);
            CREATE TABLE IF NOT EXISTS outbox(id TEXT PRIMARY KEY,receipt TEXT);
            CREATE TABLE IF NOT EXISTS drafts(prefix TEXT PRIMARY KEY,msg TEXT,posts TEXT);
            CREATE TABLE IF NOT EXISTS questions(id TEXT PRIMARY KEY,room TEXT,root TEXT,post TEXT,stamp TEXT);
            CREATE TABLE IF NOT EXISTS edits(root TEXT PRIMARY KEY,post TEXT,since INTEGER);
            CREATE TABLE IF NOT EXISTS checkouts(room TEXT PRIMARY KEY,history INTEGER);
            CREATE TABLE IF NOT EXISTS notices(id TEXT PRIMARY KEY,root TEXT,msg TEXT,stamp TEXT,body TEXT,tries INTEGER DEFAULT 0);
            CREATE TABLE IF NOT EXISTS conversation(singleton INTEGER PRIMARY KEY,since INTEGER);
            CREATE TABLE IF NOT EXISTS links(root TEXT PRIMARY KEY,topic TEXT,stamp TEXT);
            CREATE VIEW IF NOT EXISTS threads AS
                SELECT root,room,stamp,root AS topic FROM rooms
                UNION ALL SELECT l.root,r.room,l.stamp,l.topic FROM links l JOIN rooms r ON r.root=l.topic;
            CREATE TABLE IF NOT EXISTS proposals(root TEXT PRIMARY KEY,data TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS review_threads(root TEXT PRIMARY KEY,room TEXT UNIQUE);
            CREATE VIEW IF NOT EXISTS active_threads AS
                SELECT t.root,coalesce(r.room,t.room) AS room,t.stamp,t.topic
                FROM threads t LEFT JOIN review_threads r USING(root);
        """)
        if self.one("SELECT 1 FROM sqlite_master WHERE name='choices'"):
            # Recipients moved to the engine. Only which rooms are asides stays here.
            self.db.execute("INSERT OR IGNORE INTO asides SELECT room FROM choices WHERE json_extract(settings,'$.advice')")
        sources.setup(self.db)
        successor.setup(self.db)
        # Intake can change without losing the pinned channel, profiles or rooms.
        scope = digest({k: v for k, v in config.items() if k not in ("language","handover","conversation", "projects", "shared_defaults", "desktop")})
        self.db.execute("INSERT INTO cursor SELECT ?,? WHERE NOT EXISTS(SELECT 1 FROM cursor)",
                        (scope, now()))
        self.scope = scope
        if self.one("SELECT scope FROM cursor") != scope:
            raise Blocked("Keep a separate database per origin, profile pair and audience")

        if self.conversation:
            self.db.execute("INSERT OR IGNORE INTO conversation VALUES(1,?)", (now(),))
        else:
            self.db.execute("DELETE FROM conversation")
        self.since = self.one("SELECT since FROM conversation")
        # Single user: one owner works here, others only read the channel.
        if "handover" in config:
            raise SystemExit("handover was removed: Gladsheim is single-user. Delete the key from the bridge config.")
        self.channel.desktop_origin = self.desktop_origin
        if self.desktop:
            self.link_desktop()

    def desktop_origin(self, post):
        return (post.get("user_id")==self.channel.bot and post.get("channel_id")==self.channel.channel
                and not post.get("root_id") and not post.get("delete_at") and not post.get("edit_at")
                and self.one("SELECT stamp FROM desktop_posts WHERE root=?",post["id"])==signature(post))

    def export_desktop(self):
        if not self.desktop_home:
            return
        for path in sorted(self.desktop_home.glob("share-*.request"))[:8]:
            match=re.fullmatch(r"share-([0-9a-f-]{36})\.request",path.name)
            if not match:
                continue
            room=match[1]
            status="changed"
            root=stamp=None
            try:
                request=json.loads(path.read_text())
                if (not isinstance(request,dict) or not self.desktop or not self.conversation or request.get("scope")!=self.scope
                        or not 0 < request["expires"]-time.time() <= 60):
                    continue
                self.channel.check()
                if not self.current_catalog():
                    continue
                data=self.call("chat-preview",room)
                if (getattr(self.channel,"name",self.channel.channel)!=self.desktop_name
                        or data["room"]!=room or data["scope"]!=self.scope or data["channel"]!=self.channel.channel
                        or data["destination"]!=self.destination or data["digest"]!=request.get("digest")
                        or request["expires"]<=time.time()):
                    continue
                project=data["project"]
                if project and self.projects.get(project["name"],{}).get("revision")!=project["revision"]:
                    continue
                self.channel.check()
                # One attempt per room even across a crash or a lost create receipt.
                status="uncertain"
                if not self.db.execute("INSERT OR IGNORE INTO desktop_posts(room) VALUES(?)",(room,)).rowcount:
                    continue
                receipt="desktop-root-"+room
                try:
                    root=self.channel.post_thread(data["header"],receipt)
                except Blocked as error:
                    if unposted(error):
                        self.db.execute("DELETE FROM desktop_posts WHERE room=?",(room,))
                        status="changed"
                    raise
                post=self.channel.get(root)
                if (post.get("user_id")!=self.channel.bot or post.get("channel_id")!=self.channel.channel
                        or post.get("message")!=data["header"] or post.get("root_id") or post.get("edit_at")
                        or post.get("props",{}).get("gladsheim_receipt")!=receipt):
                    continue
                stamp=signature(post)
                self.db.execute("UPDATE desktop_posts SET root=?,stamp=? WHERE room=?",(root,stamp,room))
                for item in data["messages"]:
                    job,text=item["job"],item["text"].rstrip()
                    for key, part in self.parts(f"desktop-history-{job}", text):
                        self.checked(root,root,stamp)
                        self.publish_answer(root,room,job,key,part)
                self.checked(root,root,stamp)
                if not self.current_catalog() or self.call("chat-preview",room,"--bind-digest",data["digest"])["digest"]!=data["digest"]:
                    continue
                self.bind(root,room,stamp,False)
                if data.get("assignment"):
                    self.db.execute("INSERT OR REPLACE INTO work_threads VALUES(?,?,?)",(room,root,data["assignment"]))
                self.link_desktop()
                status="linked"
            except (Blocked,OSError,ValueError,TypeError,KeyError,subprocess.SubprocessError):
                pass
            finally:
                if status=="uncertain" and root and stamp:
                    try:
                        self.checked(root,root,stamp)
                        self.channel.check_reply(root)
                        self.channel.reply(root,t("Transfer unconfirmed. Check the history here and in the terminal. No automatic resend."),"desktop-uncertain-"+room)
                    except (Blocked,OSError,ValueError,TypeError,KeyError,subprocess.SubprocessError):
                        pass
                with tempfile.NamedTemporaryFile(mode="w",dir=path.parent,delete=False) as out:
                    out.write(status)
                os.replace(out.name,path.with_suffix(".status"))
                path.unlink(missing_ok=True)

    def offer(self, room, include_reply=False):
        """One channel, one use. Never turn a private conversation into a writable thread."""
        progress = self.call("progress", room)
        preview, pin = self.mobile_text(room) if include_reply else ("", None)
        code = secrets.token_hex(8)
        self.db.execute("DELETE FROM mobile WHERE root IS NULL AND issued<?", (now()-600000,))
        self.db.execute("INSERT INTO mobile(code_hash,room,issued,snapshot) VALUES(?,?,?,?)",
                        (digest(code), room, now(), pin))
        return code, self.checkpoint(progress), preview

    def mobile_text(self, room, *, notes=True):
        view = self.call("show", room)
        # Simultaneous answers arrive in any order. Private exchanges stay in the terminal.
        jobs = [j for j in view["jobs"] if j.get("answer") and not j.get("omission") and j.get("shared") is not False]
        job = max(reversed(jobs), key=lambda j: j.get("answer_seq") or 0, default=None)
        if not job or view["phase"] not in ("open","decided","superseded"):
            raise Blocked("No published reply")
        text = addressing.safe(job["seat"].upper()+" · "+job["answer"])
        text += addressing.details(job, notes=notes)
        return text, digest([view["revision"], job["job"], text])

    @staticmethod
    def checkpoint(info):
        # This is the engine's receipt. A chat receipt only confirms publication.
        left = (t("1 turn left") if info["remaining"] == 1
                else t("{count} turns left", count=info["remaining"]))
        if info.get("testing"):
            return t("Checkpoint {checkpoint} · Project test running · {left}", checkpoint=info["checkpoint"], left=left)
        deadline = time.strftime(t("%Y-%m-%d %H:%M %Z"),time.localtime(info["deadline"]))
        extended = re.fullmatch(r"extend \+(\d+) turns \+(\d+) hours", info["step"])
        point = re.fullmatch(r"(P\d+) (confirmed|rejected|deferred|fixed)", info["step"])
        # Other steps have internal names. The state of the room then says enough.
        step = {"no answer": t("No answer received."), "Test did not finish": t("Test did not finish"),
                "project test finished": t("project test finished"),
                "project setup failed": t("project setup failed"), "done": t("answer received"),
                "reserved": t("answer in progress"), "created": t("created"), "reveal": t("revealed"),
                "partial reveal": t("revealed"), "manual_recovery": t("answer received"),
                "claimed": t("answer in progress"), "started": t("answer in progress"),
                "uncertain": t("outcome uncertain"), "pass": t("No answer received."),
                "discuss": t("question sent"), "challenge": t("question sent"), "check": t("question sent"),
                "criterion": t("question sent"), "interrupt": t("round interrupted"),
                "decision": t("decided"), "pause": t("paused"), "resume": t("resumed"),
                "stop": t("stopped"), "superseded": t("replaced"),
                "continuation scheduled": t("Continuation scheduled."),
                "continuation started": t("Continuation started.")}.get(info["step"])
        if extended:
            step = t("extended (+{turns} turns, +{hours} h)", turns=extended[1], hours=extended[2])
        elif point:
            step = point[1] + " " + point_status()[point[2]]
        elif info["step"].startswith("continuation dropped: "):
            step = t("Continuation cancelled.")
        phase = {"blind": t("answers hidden"), "open": t("open"), "decided": t("decided"),
                 "stopped": t("stopped"), "superseded": t("replaced")}.get(info["phase"], info["phase"])
        return (t(
            "Checkpoint {checkpoint} · {state}",
            checkpoint=info['checkpoint'], state=" · ".join(dict.fromkeys(filter(None, (step, phase)))),
        )
                + (t(" · paused") if info["paused"] else "")
                + t("\n{left} · until {deadline}", left=left, deadline=deadline)
                + f"\nRevision {info['revision']}")

    def mobile(self, p, root, op, question, say):
        msg = p["id"]
        stamp = signature(p)
        if msg == root and op == "watch":
            self.db.execute(
                "UPDATE mobile SET root=?,stamp=? WHERE code_hash=? AND root IS NULL "
                "AND issued BETWEEN ? AND ? AND closed=0",
                (root,stamp,digest(question),now()-600000,min(now(),p["create_at"]+30000)))
        row = self.db.execute(
            "SELECT room,issued,snapshot,stamp,closed FROM mobile WHERE root=?", (root,)
        ).fetchone()
        if not row:
            if op != "watch":
                return False
            say(t("Invalid read code. Create a new preview in the terminal."))
            return True
        room, issued, snapshot, original, closed = row
        if original != signature(self.channel.get(root)):
            raise Blocked("Changed watch request")
        if closed or not 0 <= now()-issued < 86400000:
            say(t("This read-only view is closed."))
            return True
        if op == "unwatch" and not question:
            self.db.execute("UPDATE mobile SET closed=1 WHERE root=?", (root,))
            say(t("Read-only view closed. Shared copies remain in the thread."))
            return True
        if op == "read" and snapshot and not question:
            try:
                reply, current = self.mobile_text(room)
                if current != snapshot:
                    # A code from an older bridge stands for the text without the notes.
                    reply, current = self.mobile_text(room, notes=False)
            except Blocked:
                reply, current = "", None
            if reply and current == snapshot:
                for key, part in self.parts(f"watch-{msg}", reply, limit=3000):
                    self.checked(root,msg,stamp)
                    if original != signature(self.channel.get(root)):
                        raise Blocked("Changed watch request")
                    self.send(root, key, part)
                return True
        summary = self.checkpoint(self.call("progress",room))
        self.checked(root,msg,stamp)
        if original != signature(self.channel.get(root)):
            raise Blocked("Changed watch request")
        detail = t("Read only. Refresh with !glad status or close with !glad unwatch.")
        if snapshot:
            detail += t(" !glad read shows the shared answer.")
        if op == "read":
            detail = t("No current approval. Check the answer again in the terminal.")
        elif op not in ("status","watch"):
            detail = t("No action taken. ")+detail
        say(summary+"\n"+detail)
        return True

    def current_catalog(self):
        data=json.loads((self.desktop_home/"mattermost.json").read_text())
        return (isinstance(data,dict) and data.get("scope")==self.scope
                and data.get("projects")==catalog_pins(self.projects))

    def link_desktop(self):
        # Reconnect only rooms with an acknowledged engine origin.
        rows = self.db.execute("""
            SELECT room,root,stamp FROM active_threads
            WHERE room NOT IN (SELECT room FROM desktop_origins)
              AND (root=topic OR room IN (SELECT room FROM review_threads))
            UNION SELECT room,root,stamp FROM rooms
            WHERE room NOT IN (SELECT room FROM desktop_origins)
        """).fetchall()
        for room, root, stamp in rows:
            try:
                if self.call("show", room).get("mattermost") != self.scope:
                    print("Missing room binding. Open the original conversation before sharing.",file=sys.stderr)
                    continue
                self.call("bind-chat", room, self.scope)
            except Blocked as error:
                if "room was deleted" in getattr(error, "detail", ""):
                    continue
                raise
            self.db.execute("INSERT INTO desktop_origins VALUES(?,?,?)", (room,root,stamp))

    def call_owner(self, text):
        return f"@{self.channel.api('/users/'+self.channel.owner)['username']} {text}"

    def publish_assignment(self, item):
        key=item["notice"]
        root=None
        if "assignment" in item:
            room,ticket=item["room"],item["assignment"]["ticket"]
            root=self.one("SELECT root FROM work_threads WHERE room=? AND ticket=?",room,ticket)
            if root:
                stamp=self.one("SELECT stamp FROM active_threads WHERE root=? AND room=?",root,room)
            else:
                # An assignment started at the terminal has no thread of its own.
                origin=self.db.execute("SELECT root,stamp FROM desktop_origins WHERE room=?",(room,)).fetchone()
                root,stamp=origin or (None,None)
            shown,current=self.db.execute("SELECT room,stamp FROM active_threads WHERE root=?",(root,)).fetchone() or (None,None)
            try:
                if not shown:
                    raise Blocked("Thread changed")
                self.checked(root,root,stamp or current)
                question=self.db.execute("SELECT root,post,stamp FROM questions WHERE room=? LIMIT 1",(room,)).fetchone()
                if question:
                    # A review inside a conversation starts with its own question, not with the opening post.
                    self.checked(*question)
            except (Blocked,OSError) as error:
                if not transient(error):
                    self.call("chat-receipt",self.scope,key,"held")
                return
            if shown!=room:
                # After !glad back the thread belongs to the conversation again.
                # Nothing can be accepted under the new post, so it names the room instead.
                root=None
                item={**item,"local":room[:8]}
        text=self.call_owner(assignment.notice(item))
        if not root:
            self.channel.check()
        # Claim this occasion before either post. A lost reply must never repeat it.
        self.call("chat-receipt",self.scope,key,"uncertain")
        try:
            if root:
                self.db.execute("INSERT OR REPLACE INTO work_threads VALUES(?,?,?)",(room,root,ticket))
                self.send(root,key,text)
            else:
                post=self.channel.post_thread(text,key)
        except (Blocked,OSError) as error:
            # The outbox names every attempt that may have reached Mattermost.
            if unposted(error) or root and not self.one("SELECT 1 FROM outbox WHERE id=?",key):
                self.call("chat-receipt",self.scope,key,"queued")
            raise
        if not root:
            # Remember it, so a reply gets an answer instead of silence.
            self.db.execute("INSERT OR IGNORE INTO desktop_posts VALUES(?,?,?)",
                            (key,post,signature(self.channel.get(post))))
        self.call("chat-receipt",self.scope,key,"sent")

    def publish_desktop(self):
        if not self.desktop_home and not self.one("SELECT 1 FROM desktop_origins LIMIT 1"):
            return
        held = set()
        queue = self.call("chat-queue", self.scope)
        # An answer leaves the queue for good with its receipt, also when the engine's reply was lost.
        # The engine lists 50 answers at most, so a full list says nothing about the rest.
        if left := {prefix for prefix, in self.db.execute("SELECT prefix FROM drafts WHERE msg IS NULL")}:
            waiting = {f"desktop-{item['job']}" for item in queue if "job" in item}
            for prefix in left - waiting if len(waiting) < 50 else ():
                self.db.execute("DELETE FROM drafts WHERE prefix=?", (prefix,))
        for item in queue:
            if "notice" in item:
                self.publish_assignment(item)
                continue
            if not self.desktop:
                continue
            room, job = item["room"], item["job"]
            if room in held:
                continue  # Later answers of this room wait for the earlier one.
            origin = self.db.execute("SELECT root,stamp FROM desktop_origins WHERE room=?", (room,)).fetchone()
            if not origin:
                continue
            root, stamp = origin
            view = self.call("show",room)
            entry = next(j for j in view["jobs"] if j["job"] == job)
            status = "held"
            if (view.get("mattermost") == self.scope and entry.get("delivery_status") == "queued"
                    and view["phase"] in ("open","decided","superseded","stopped")
                    and entry.get("answer") and not entry.get("omission")):
                try:
                    self.checked(root,root,stamp)
                    if self.one("SELECT room FROM active_threads WHERE root=?",root) != room:
                        raise Blocked("Thread changed")
                    seat = addressing.name(entry)
                    question = entry.get("display_question") or entry["question"].split("\n\nPublished contribution by ",1)[0]
                    index = view["jobs"].index(entry)+1
                    answer = steps.published(self, room, entry) or entry["answer"]
                    asker = entry.get("asked_by")
                    report = asker == entry["seat"]
                    material = self.turn_material(self.launched(view), entry)
                    text = (t("**{seat} reports**{material}\n{answer}", seat=seat, material=material, answer=answer) if report else
                            t(
                                "**{asker} asked {seat}** · Answer {index} · {question}\n\n**{seat}**{material}\n"
                                "{answer}",
                                asker=asker.upper(), index=index, question=question, seat=seat, material=material, answer=answer,
                            ) if asker else
                            t(
                                "**From the terminal** · Answer {index} · {question}\n\n**{seat}**{material}\n"
                                "{answer}",
                                index=index, question=question, seat=seat, material=material, answer=answer,
                            ))
                    text += addressing.details(entry, notes=not self.older(f"desktop-{job}"))
                    if entry.get("additions"):
                        text += "\n" + additions([entry])
                    if entry.get("tool_issue"):
                        text = tool_warning() + "\n" + text
                    if entry.get("limits"):
                        text = addressing.limit_text(entry["limits"]) + "\n" + text
                    text = addressing.safe(text)
                    # Nobody waits for a report, so it calls the owner. Only this name is live.
                    first = self.call_owner("") if report else ""
                    for key, part in self.kept(f"desktop-{job}", None, self.parts(f"desktop-{job}", text, first=first)):
                        self.checked(root,root,stamp)
                        status = "uncertain"
                        self.publish_answer(root,room,job,key,part)
                    status = "sent"
                except Blocked as error:
                    if transient(error):
                        # The turn stays queued. The next pass searches for a lost part first.
                        held.add(room)
                        continue
                    # Missing originals and ambiguous receipts are never reposted.
            self.call("chat-receipt",self.scope,job,status)
            self.db.execute("DELETE FROM drafts WHERE prefix=?", (f"desktop-{job}",))

    def one(self, sql, *args):
        row = self.db.execute(sql, args).fetchone()
        return row[0] if row else None

    def defaults(self, project=None, *, seats="ab"):
        """Recipients and limits a new conversation starts with. The engine refuses incomplete ones."""
        return self.call("defaults", "--seats", seats,
                         *(["--source", json.dumps(project, sort_keys=True)] if project else ["--global"]))

    @staticmethod
    def launched(view):
        """What the engine opened this room with."""
        launch = view["launch"]
        source = launch.get("source") or t("Room")
        choice = dict(launch, source={"successor":t("Follow-up conversation")}.get(source,source),
                      pair=[p or t("Session") for p in launch["pair"]])
        project = launch.get("project") or {}
        choice["revision"] = (view.get("material") or {}).get("project_revision", project.get("revision"))
        # A recheck has its own turn. A later recheck moves its input into the point's history.
        inputs = {}
        for point in view.get("points", []):
            if point.get("material") and point.get("check_job"):
                inputs[point["check_job"]] = point["input_revision"] if point["material"] == "original" else None
            for old in point.get("past", []):
                if old.get("check_job"):
                    inputs[old["check_job"]] = old["basis"]["commit"]
        choice["inputs"] = inputs
        return choice

    @staticmethod
    def turn_material(choice, job):
        voice = job.get("voice") or {}
        kind = voice.get("kind") if not voice.get("checkout") else None
        if job.get("point_questions"):
            return t(" · selected claims only, no Git working copy")
        if kind == "moderation":
            return t(" · shared history, no Git working copy")
        if kind == "step":
            return t(" · shared history and sources, no Git working copy")
        revision = choice["revision"]
        point = job.get("point") or {}
        if point.get("material"):
            revision = point["input_revision"] if point["material"] == "original" else None
        elif job["job"] in choice["inputs"]:
            revision = choice["inputs"][job["job"]]
        elif job.get("reassessment"):
            return t(" · unknown basis")
        elif not revision:
            return ""
        if not revision:
            return t(" · claim only, no Git working copy")
        name = (choice.get("project") or {}).get("name")
        return " · Git · " + (name + " · " if name else "") + revision[:12]

    @staticmethod
    def describe(choice):
        roster=" · ".join(f"{icon} {seat.upper()} {profile}" for icon,seat,profile in
                          zip("👀🧠🔵🟢🟡🟠🟣⚪",addressing.SEATS,choice["pair"]))
        label = f"{roster} · {choice['source']}"
        if choice.get("turns"):
            turns = t("1 turn") if choice["turns"] == 1 else t("{turns} turns", turns=choice["turns"])
            hours = t("1 hour") if choice["hours"] == 1 else t("{hours} hours", hours=choice["hours"])
            if choice.get("seconds"):
                hours = t("{minutes} minutes", minutes=-(-choice["seconds"] // 60))
            label += f" · {turns} · {hours}"
        return label

    def context(self, room, *, detailed):
        """Describe only the material currently supplied to the participants."""
        view = self.call("show", room) if room else {}
        material = view.get("material")
        if room and not material:
            return t("Context unknown. Update the local engine."), True
        revision = (material or {}).get("project_revision")
        name = ((view.get("launch") or {}).get("project") or {}).get("name")
        label = f"{name} · " if name else ""
        if not detailed:
            return (t("Checked out · {label}{revision}", label=label, revision=revision) if revision else t("No repository checked out.")), bool(revision)
        choice = self.seated(self.launched(view), view) if room else self.defaults()
        purpose = (material or {}).get("purpose", "chat")
        title = {"topic":t("Text review"), "chat":t("Conversation"), "brainstorm":t("Brainstorm"),
                 "review":t("Git review")}.get(purpose, t("Conversation"))
        opening = (material or {}).get("opening")
        if revision and opening == "ordered":
            title = t("Git conversation")
        lines = ["**"+title+" · "+(t("current") if room else t("Preview"))+"**"]
        for seat, profile in zip(addressing.SEATS,choice["pair"]):
            role = view.get("setup",{}).get(seat) or ("Reviewer" if purpose in ("review","topic") else t("Participant"))
            role = re.sub(r"[^\w .-]", "_", role)
            lines.append(f"{seat.upper()} · {profile} · {role}")
        if revision:
            # Rooms from the terminal or an older bridge have no record.
            history = self.one("SELECT history FROM checkouts WHERE room=?", room)
            lines.append(t("One Git working copy each · {label}{revision}", label=label, revision=revision) if history is None else
                         t("One Git working copy each with history · {label}{revision}", label=label, revision=revision) if history else
                         t("One Git working copy each of this commit, no earlier history · {label}{revision}", label=label, revision=revision))
        else:
            lines.append(t("Only conversation text and shared sources. No project checked out."))
        count = (material or {}).get("shared_sources",0)
        lines.append(t(
            "Additional shared sources: {count}. The group is asked to read them. Other client access is "
            "unknown.",
            count=count,
        ))
        if revision and opening == "ordered":
            first = view["jobs"][0].get("discussion") or {}
            lines.append(t("Open round. Everyone answered at the same time. No reveal needed.")
                         if str(first.get("summary")).startswith("Together") else
                         t("Open round. The second answer considers the first. No reveal needed."))
        elif revision and opening == "independent" and view.get("phase") == "open":
            lines.append(t("First opinions were independent and then revealed."))
        elif purpose in ("review","topic") and view.get("phase") == "blind":
            lines.append(t(
                "Everyone sees the same sources. Gladsheim holds drafts until approval. Operating system "
                "access is unchecked."
            ))
        return "\n".join(lines), bool(revision)

    def guide(self, root, channel, *, current=True):
        """What fits this conversation now. Everything else is in manual_groups()."""
        channel = channel and self.conversation
        topic = projects.current_topic(self) if channel else root
        room = self.one(f"SELECT room FROM {'rooms' if channel else 'active_threads'} WHERE root=?",topic)
        title, here = "**Gladsheim**", []
        if current and room:
            try:
                view = self.call("show",room)
            except (Blocked, OSError, subprocess.SubprocessError):
                view = {}
            revision = (view.get("material") or {}).get("project_revision")
            phase = view.get("phase")
            if view.get("material"):
                title += t(" · Current · ") + ("Git " + revision[:12] if revision else t("Text without checkout"))
            else:
                title += t(" · status unknown")
            if view.get("paused") and phase in ("blind","open"):
                title += t(" · paused")
                here = [("resume",t("resume")), ("stop",t("end"))]
            elif phase == "blind":
                title += t(" · independent answers")
                here = [("reveal",t("reveal together")), ("add Text",t("add to running turns"))]
                if view.get("can", {}).get("partial"):
                    here.append((t("reveal partial"),t("omit missing answers after confirmation")))
            elif phase == "open":
                here = [(t("next Question"),t("ask everyone") + (t(". Or just keep writing") if self.conversation else "")),
                        (t("a Question"),t("ask only A")), (t("d20 Your question"),t("roll for order")),
                        ("add Text",t("add to running turns")), ("forseti A",t("summarize status")),
                        (t("decide Decision | Evidence"),t("close"))]
            elif phase == "decided":
                title += t(" · decided")
                here = [(t("continue Question"),t("preview a follow-up to this decision")),
                        (t("revisit 2027-01-15"),t("change the revisit date or clear with !glad revisit none")),
                        (t("export reader"),t("post a reader copy"))]
                if revision:
                    here = [(t("work Codex implements, Claude reviews"),t("draft an assignment")),
                            ("work accept",t("review and accept completed work")), *here]
            if not here:
                here = [("status",t("check status"))]
        if not room:
            try:
                title += " · " + self.describe(self.defaults())
            except (Blocked, OSError, subprocess.SubprocessError):
                pass  # `!glad defaults` names the reason.
        fresh_start = [(t("chat Question"),t("new conversation with up to four text files")),
                       (t("issue URL Question"),t("include a public GitHub issue or pull request"))]
        if self.projects:
            fresh_start += [("repos",t("discuss code")), (t("source NAME Question"),t("review a project independently"))]
        body = title + "\n" + manual(([(t("Continue here"), here)] if here else []) + [(t("Start again"), fresh_start)])
        if not self.projects:
            body += t("\nNo Git project enabled.")
        return body + t("\n\nAll commands with `!glad help all`.")

    def parts(self, prefix, text, *, head="", limit=3500, block=None, first=""):
        """Use source offsets. Only old attempts keep the old cuts for exact receipt recovery."""
        opening = "```" + block + "\n" if block is not None else ""
        closing = "\n```" if opening else ""
        start = 0
        parts = []
        while start < len(text) and self.one("SELECT 1 FROM outbox WHERE id=?", f"{prefix}-{start}"):
            body = head + (first if not start else "") + opening + text[start:start+limit] + closing
            yield f"{prefix}-{start}", body
            start += limit
        if start >= len(text):
            return
        # A translation can move a cut or make the whole post fit. Never give
        # an earlier attempt a new receipt key, even if its receipt is missing.
        attempted = sorted(int(key.rsplit("-", 1)[1]) for key, in self.db.execute(
            "SELECT id FROM outbox WHERE id GLOB ?", (f"parts-{prefix}-*",)))
        if not start and len(head + first + opening + text + closing) <= limit:
            if attempted:
                raise Blocked("Post boundaries changed")
            yield prefix+"-0", head + first + opening + text + closing
            return

        # Track fences in the original text so a hard cut never creates a new delimiter.
        room = limit - len(head) - len(t("Part {number} of {total}\n\n", number=len(text), total=len(text)))
        fences = [(0, opening, closing)]
        fence = ""
        for m in addressing.FENCE.finditer(text if block is None else ""):
            spaces, token, info = m.groups()
            if not fence and token[0] == "`" and "`" in info:
                continue  # Code within the line, see addressing.safe.
            if not fence and len(m[0]) + len(token) + 8 < room:
                fence = token
                fences.append((m.end(), m[0]+"\n", "\n"+spaces+token))
            elif fence and token.startswith(fence) and not info.strip():
                fence = ""
                fences.append((m.end(), "", ""))
        reserve = max(len(close) for _, _, close in fences)
        index = 0
        while index+1 < len(fences) and fences[index+1][0] <= start:
            index += 1
        previous = start // limit
        while start < len(text):
            before = fences[index][1]
            if start and text[start-1] != "\n" and not before:
                line = text.rfind("\n", 0, start)+1
                if text.startswith("    ", line):
                    before = "    "
            lead = "" if start else first
            end = min(len(text), start + room - len(lead) - len(before) - reserve)
            if end <= start:
                raise Blocked("Post header too long")
            if end < len(text):
                for sep in ("\n\n", "\n", " "):
                    at = text.rfind(sep, start, end)
                    if sep == "\n" and index+1 < len(fences) and fences[index+1][0] == at:
                        # Keep a lone opening fence with the first line of code.
                        if text[start:at]+"\n" == fences[index+1][1]:
                            continue
                    if at > start and text[start:at].strip():
                        end = at + len(sep)
                        break
            while index+1 < len(fences) and fences[index+1][0] <= end:
                index += 1
            # A cut through inline code leaves its mentions and images outside of code.
            parts.append((start, lead + addressing.safe(before + text[start:end] + fences[index][2])))
            start = end
        if attempted != [offset for offset, _ in parts[:len(attempted)]]:
            raise Blocked("Post boundaries changed")
        for n, (offset, body) in enumerate(parts, previous+1):
            yield f"parts-{prefix}-{offset}", head + t(
                "Part {number} of {total}\n\n",
                number=n, total=previous+len(parts),
            ) + body

    def older(self, prefix):
        """Whether an older bridge began this answer. It kept no copy, so its format must come out again."""
        return bool(not self.one("SELECT 1 FROM drafts WHERE prefix=?", prefix) and self.one(
            "SELECT 1 FROM outbox WHERE id=? OR id GLOB ?", prefix+"-0", f"parts-{prefix}-*"))

    def kept(self, prefix, msg, parts):
        """The posts of one answer, kept before the first is sent and until its round ends.
        Without a msg the answer came from the terminal and they stay until its receipt.
        A later text, format or language never moves a cut."""
        saved = self.one("SELECT posts FROM drafts WHERE prefix=?", prefix)
        if not saved:
            saved = json.dumps(list(parts))
            self.db.execute("INSERT INTO drafts VALUES(?,?,?)", (prefix, msg, saved))
        return json.loads(saved)

    def send(self, root, key, text):
        if not self.one("SELECT 1 FROM outbox WHERE id=?", key):
            self.channel.check_reply(root)
        # Only the POST can leave delivery uncertain.
        if self.db.execute("INSERT OR IGNORE INTO outbox VALUES(?,NULL)", (key,)).rowcount:
            try:
                receipt = self.channel.reply(root, text, key)
            except Blocked as error:
                if unposted(error):
                    # The next pass may send it.
                    self.db.execute("DELETE FROM outbox WHERE id=? AND receipt IS NULL", (key,))
                raise
        else:
            receipt = self.one("SELECT receipt FROM outbox WHERE id=?", key)
            if receipt:
                return receipt
            receipt = self.channel.recover(root, key, text)
        self.db.execute("UPDATE outbox SET receipt=? WHERE id=?", (receipt, key))
        return receipt

    def tell(self, root, key, text):
        """Send a notice about a card. False if nothing was posted and it can be tried again.
        A post whose delivery stays uncertain counts as told, or its card would stop every tick."""
        try:
            self.send(root, key, text)
        except (Blocked, OSError, ValueError):
            return self.one("SELECT 1 FROM outbox WHERE id=?", key) is not None
        return True

    def notice(self, key, root, msg, stamp, body):
        """Queue a notice about a round once. Sent apart from the answers, so it cannot hold them back."""
        self.db.execute("""INSERT OR IGNORE INTO notices(id,root,msg,stamp,body)
            SELECT ?1,?2,?3,?4,?5 WHERE NOT EXISTS(SELECT 1 FROM outbox WHERE id=?1)""", (key, root, msg, stamp, body))

    def publish_answer(self,root,room,job,key,body):
        self.db.execute("INSERT OR IGNORE INTO sent_answers VALUES(?,?,?,?)",(room,root,job,key))
        self.send(root,key,body)

    def publication_status(self,root,room,view):
        """Answers of this room in one thread. Without a root, in its threads with the newest answers."""
        rows=self.db.execute("SELECT s.root,s.job,o.receipt FROM sent_answers s JOIN outbox o ON o.id=s.key "
                             "WHERE s.room=?1 AND (?2 IS NULL OR s.root=?2) ORDER BY s.rowid DESC",(room,root)).fetchall()
        threads=list(dict.fromkeys(thread for thread,_,_ in rows))
        positions={j["job"]:str(i) for i,j in enumerate(view["jobs"],1)}
        missing=set()
        lines=[]
        checked=0
        # Each thread costs requests while other commands wait, so there are few and one failure ends them.
        for thread in threads[:3]:
            try:
                available=self.channel.published(thread)
            except (Blocked,OSError,ValueError):
                lines.append(t("Cannot verify thread history. No automatic retry."))
                break
            checked+=1
            missing|={positions.get(job,"?") for place,job,id in rows if place==thread and id and id not in available}
        if checked<len(threads) and len(threads)>1:
            lines.append(t("Checked {count} of {total} threads, newest answers first.",count=checked,total=len(threads)))
        if missing:
            lines.append(t("Missing answer in the thread: ")+", ".join(sorted(missing))+t(". Check locally. No repost."))
        if any(not receipt for _,_,receipt in rows):
            lines.append(t("Delivery uncertain. No resend without confirmation."))
        return "".join("\n"+line for line in lines)

    def correction(self,room,root,view,*,channel=False):
        """The engine keeps the draft and refuses it after a newer answer;
        the bridge only checks that the Mattermost post it came from is unchanged."""
        draft=self.call("correction","show",room)
        if not draft:
            return None
        msg,_,stamp=draft["origin"].partition(":")
        if channel:
            # A channel command means the topic, so its draft may come from any of the threads.
            root=self.channel.get(msg).get("root_id") or msg
            if self.one("SELECT room FROM threads WHERE root=?",root)!=room:
                raise InvalidPost("Draft of another topic")
        self.checked(root,msg,stamp)
        return draft["text"]

    def foreign_draft(self, room, root):
        try:
            draft = self.call("correction", "show", room)
            post = self.channel.get(draft["origin"].partition(":")[0]) if draft else {}
        except Blocked as error:
            if isinstance(error, InvalidPost) or "earlier answer" in getattr(error, "detail", ""):
                return False  # Outdated or without its post, so no thread can send it any more.
            raise
        return bool(post) and (post.get("root_id") or post["id"]) != root

    @staticmethod
    def opening(view):
        """The first turn of each seat, and turns that repeat one after a usage limit."""
        count = len(view["participants"])
        return view["jobs"][:count] + [j for j in view["jobs"][count:] if j.get("repeat")]

    def unpublished(self, view):
        """Initial answers that are revealed but never reached the thread."""
        return [j for j in self.opening(view)
                if j.get("answer") and not j.get("omission") and j.get("shared") is not False
                and not self.one("SELECT 1 FROM sent_answers s JOIN outbox o ON o.id=s.key "
                                 "WHERE s.room=? AND s.job=?", view["id"], j["job"])
                and not addressing.published(self, j)]

    def checked(self, root, post_id, stamp, readers=None, *, opening=None):
        """Check a post and what it stands on. Only relink passes the opening post it is about to accept."""
        self.channel.check(readers)
        post = self.channel.get(post_id)
        if (signature(post) != stamp or post.get("props", {}).get("from_webhook")
                or (post["user_id"] != self.channel.owner
                and not (post_id==root and self.desktop_origin(post)))
                or (post.get("root_id") or post_id) != root):
            raise InvalidPost("Changed source")
        original = opening or self.one("SELECT stamp FROM active_threads WHERE root=?", root)
        topic = self.one("SELECT topic FROM links WHERE root=?", root)
        try:
            first = self.channel.get(root) if root != post_id else post
            if topic and signature(self.channel.get(topic)) != self.one("SELECT stamp FROM rooms WHERE root=?", topic):
                raise InvalidPost("Changed topic")
        except InvalidPost as error:
            raise ChangedTopic("Opening post unavailable") from error
        if ((first["user_id"] != self.channel.owner and not self.desktop_origin(first)) or first.get("root_id")
                or (original and original != signature(first))):
            raise ChangedTopic("Changed thread")
        # Whatever stood here before the edit was accepted belongs to the old opening post.
        edit = self.db.execute("SELECT post,since FROM edits WHERE root=?", (root,)).fetchone()
        if edit and not opening and post_id not in (root, edit[0]) and post["create_at"] <= edit[1]:
            raise ChangedTopic("Older than the edited opening post")
        # An approval in its own post stands for the question it approved.
        question = self.db.execute("SELECT root,post,stamp FROM questions WHERE id=?1 AND post!=?1", (post_id,)).fetchone()
        if question:
            self.checked(*question, readers)

    def unchanged(self, room, root, p):
        """Whether the approved question of this review still stands. The command that reveals the
        review is bound to it too, because later posts are checked against that command."""
        self.db.execute("INSERT OR IGNORE INTO questions SELECT ?,room,root,post,stamp FROM questions "
                        "WHERE room=? LIMIT 1", (p["id"], room))
        try:
            self.checked(root, p["id"], signature(p))
        except InvalidPost:
            return False
        return True

    def relink(self, root, p):
        """Let !glad refresh check the owner's edit of a proposal that continued the topic from the channel.
        Every earlier message in its thread stays refused, also when the refresh ends without a preview.
        An outdated refresh changes nothing, and neither does one whose check fails halfway."""
        state = "SELECT l.stamp,l.topic,r.stamp FROM links l JOIN rooms r ON r.root=l.topic WHERE l.root=?"
        before = self.db.execute(state, (root,)).fetchone()
        try:
            opening = self.channel.get(root)
        except InvalidPost:
            return False
        if not before or opening.get("edit_at", 0) > p["create_at"]:
            return False  # Edited again after the refresh was sent.
        stamp = signature(opening)
        try:
            self.checked(root, p["id"], signature(p), opening=stamp)
        except ChangedTopic:
            return False
        # The requests above take time, so nothing is locked until here and everything is compared again.
        with self.db:
            self.db.execute("BEGIN IMMEDIATE")
            if (self.db.execute(state, (root,)).fetchone() != before
                    or not -30000 <= now()-p["create_at"] <= 120000
                    or self.one("SELECT 1 FROM pending WHERE root=? AND stage!='asked'", root)
                    or not self.one("SELECT 1 FROM proposals WHERE root=?1 AND json_extract(data,'$.origin')=?1", root)
                    # A retried refresh can run after a newer one. The time only moves forward.
                    or self.one("SELECT 1 FROM edits WHERE root=? AND since>=?", root, p["create_at"])):
                return False
            self.db.execute("UPDATE links SET stamp=? WHERE root=?", (stamp, root))
            self.db.execute("INSERT OR REPLACE INTO edits VALUES(?,?,?)", (root, p["id"], p["create_at"]))
        return True

    @staticmethod
    def seated(choice, view):
        # A seat held by a running session shows as such; its stand-in profile runs nothing.
        # Disconnected session: nobody waits for that seat's turn right now.
        held = {p["seat"]: t("Session") if p.get("listening") else t("Session disconnected")
                for p in view.get("participants", []) if p.get("session")}
        return dict(choice, pair=[held.get(s, p) for s, p in zip(addressing.SEATS, choice["pair"])])

    def activity(self, choice, jobs, stage, paused=False, end=None, *, live=False):
        active = set()
        lines = []
        for j in jobs:
            seat = j["seat"]
            if j.get("voice"):
                profile, icon = j["voice"]["profile"], "🔎"
            else:
                profile = choice["pair"][addressing.SEATS.index(seat)]
                icon = "👀🧠🔵🟢🟡🟠🟣⚪"[addressing.SEATS.index(seat)]
            state = j["state"]
            partial = None
            if state == "done" and not j.get("omission"):
                label = t("✓ done")
            elif j.get("omission"):
                label = t("No answer received.")
            elif end or state == "uncertain":
                label = end or t("cancelled")
            elif j.get("native", {}).get("state") == "started":
                active.add(seat)
                label = t("working …")
                step = j.get("progress")
                if step:
                    if live and stage != "blind" and step.get("last"):
                        partial = step.get("partial")
                    label += " · " + addressing.step_text(step, stage == "blind")
            elif paused:
                label = t("paused")
            elif state == "waiting":
                label = t("waiting for ") + next((x["seat"].upper() for x in jobs if x["state"]!="done"), "Start")
            else:
                label = {t("Session"): t("waiting for the session"),
                         t("Session disconnected"): t("disconnected, will answer after reconnecting"),
                         }.get(profile, t("starting …"))
            profile = t("Session") if profile == t("Session disconnected") else profile
            role = " · "+addressing.safe(j["role"]) if j.get("role") else ""
            material = self.turn_material(choice, j)
            lines.append(f"{icon} **{addressing.name(j)}**{role} · `{profile}`{material} · {label}")
            if partial:
                tail = addressing.safe(partial[-600:].replace("`", "'"))
                tail = tail.replace("://", ":\u200b//").replace("](", "]\u200b(")
                lines.append(t("{seat} is writing. Answer unfinished", seat=addressing.name(j)))
                lines.extend("> ` " + line + " `" for line in tail.splitlines())
                lines.append("")
            if j.get("additions"):
                lines.append(additions([j]))
            if j.get("limits"):
                lines.append(addressing.limit_text(j["limits"]))
        title = t("Independent opinions") if stage == "blind" else " → ".join(
            addressing.name(j) for j in jobs)
        if not end and any(j["state"] != "done" for j in jobs):
            title += t(" · paused") if paused else " · `!glad stop`"
        summary=jobs[0].get("discussion",{}).get("summary") if jobs else None
        if summary:
            order=summary.split("   ·   ",1)[0].replace("Round robin",t("Round robin")).replace("D20",t("D20"))
            title=order+" · "+title
        if not end and any(j["state"]!="done" for j in jobs):
            lines.append(t(
                "Add with `!glad add Text` or only for B with `!glad add B Text`. Draft a correction with "
                "`!glad correct Text`."
            ))
            if stage!="blind" and not paused:
                lines.append(t("Cancel only this round with `!glad interrupt`. Spent turns still count."))
        title += " · " + choice["source"]
        return "**"+title+"**\n"+"\n".join(lines), active

    def update(self, msg, root, stamp, body, active, *, live=False):
        receipt = self.one("SELECT receipt FROM outbox WHERE id=?", "notice-"+msg)
        if not receipt:
            return False
        fingerprint = digest(body)
        previous, after = self.last.get(msg, (None, 0))
        if previous == fingerprint or live and time.monotonic() < after:
            return True
        try:
            self.checked(root, msg, stamp)
            if self.channel.progress(root, msg, receipt, body, active, live=live) is False:
                return False
            self.last[msg] = fingerprint, time.monotonic() + 3 if live else 0
            return True
        except (Blocked, OSError, ValueError):
            print("Progress unavailable. Check channel and service permissions.", file=sys.stderr)
            return False

    def handled(self, msg):
        # All inbox IDs from older bridges count as handled too.
        with self.db:
            self.db.execute("BEGIN IMMEDIATE")
            self.db.execute("DELETE FROM received WHERE id=?", (msg,))
            return self.db.execute("INSERT OR IGNORE INTO inbox VALUES(?)", (msg,)).rowcount

    def incoming(self, p, *, deferred=False):
        text = p.get("message", "").strip()
        attached = bool(p.get("file_ids"))
        if (p.get("user_id") != self.channel.owner or p.get("channel_id") != self.channel.channel
                or p.get("type") or p.get("edit_at") or p.get("delete_at")
                or p.get("props", {}).get("from_webhook") or (not text and not attached)):
            return
        words = addressing.command_words(text)
        plain = words[:1] != ["!glad"]
        # A waiting question was accepted before. It runs even if this bridge takes only commands now.
        if plain and not deferred and (not self.conversation or p["create_at"] <= self.since
                      or text.lower().startswith(("!glad", "/"))):
            return
        msg = identifier(p["id"])
        root = identifier(p.get("root_id") or msg)
        if self.one("SELECT 1 FROM desktop_posts WHERE root=? AND room LIKE 'work-%'", root):
            # The notice belongs to no room, so nothing here can start or accept anything.
            if self.handled(msg):
                self.send(root, "notice-"+msg, assignment.local_notice())
            return
        op = words[1].lower() if len(words) >= 2 else "help"
        question = words[2].strip() if len(words) > 2 else ""
        op = ALIASES.get(op, op)
        follow_ups = ("next", "d20", "mention", *addressing.SEATS, "link", "source", "context",
                      "status", "order", "vm", "extend", "pause", "resume", "stop", "reveal", "waiting", "why",
                      "work", "fix", "correct", "guide", "recheck", "interrupt", "discard")
        retry_job = None
        readers = not attached and words == ["!glad", "readers"]
        control = not plain and op in ("add", "pause", "resume", "stop", "interrupt", "reveal", "unrequest", "pass", "step", "order", "vm", "extend")
        short = (plain and msg != root and not deferred
                 and (text.lstrip("+-").isnumeric() or text.lower() in ("ok", "ja", "yes", "nein", "no", "stop")))
        if not deferred:
            if self.one("SELECT 1 FROM inbox WHERE id=?", msg):
                return
            follow = self.conversation and msg == root and (plain or op in follow_ups or op.startswith("@"))
            topic = projects.current_topic(self) if follow else root
            # A channel post goes to the conversation, not to a Git review in its thread.
            target = self.one(f"SELECT room FROM {'rooms' if follow else 'active_threads'} WHERE root=?", topic)
            saved = self.db.execute("SELECT stamp,room,last_job FROM received WHERE id=?", (msg,)).fetchone()
            if saved and (saved[0] != signature(p) or saved[1] != target):
                raise InvalidPost("Message or room changed")
            last = None if control or short else self.one(
                "SELECT json_extract(jobs,'$[#-1]') FROM pending JOIN active_threads USING(root)"
                " WHERE room=? AND stage!='asked'", target)
            if saved:
                if last and last != saved[2]:
                    raise InvalidPost("Round changed")
                retry_job = saved[2]
            elif not readers:
                self.db.execute("INSERT INTO received VALUES(?,?,?,?,?)",
                                (msg, signature(p), p["create_at"], target, last))
                # A desktop round may have no pending post. A crash during lookup leaves
                # the command unbound, so a retry cannot pick up a newer round.
                if (control or short) and target:
                    try:
                        jobs = self.call("show", target)["jobs"]
                        retry_job = jobs[-1].get("job") if jobs else None
                    except (Blocked, OSError, ValueError, subprocess.SubprocessError) as error:
                        if "room was deleted" in getattr(error, "detail", ""):
                            self.handled(msg)
                            raise
                    self.db.execute("UPDATE received SET last_job=? WHERE id=?", (retry_job, msg))
            if (control or short) and target and not retry_job:
                self.handled(msg)
                self.send(root, "notice-"+msg, t("Round unknown. Resend the command."))
                return

        def check_message():
            try:
                self.checked(root, msg, signature(p))
            except ChangedTopic:
                if not plain and op == "refresh" and not attached and self.relink(root, p):
                    return True
                if deferred or not target:
                    raise
                if (not plain and op == "stop" and not question and not attached
                        and not self.one("SELECT 1 FROM edits WHERE root=? AND since>=?", root, p["create_at"])):
                    return True
                self.handled(msg)
                self.send(root, "notice-"+msg, t("Opening post changed or deleted. Start a new topic with `!glad chat Question`."))
                return False
            return True

        found = None
        if readers:
            # A second check would approve a different set of readers.
            if deferred or not self.handled(msg):
                return
            try:
                if saved or not -30000 <= now()-p["create_at"] <= 120000:
                    raise Blocked("Expired reader approval")
                found = self.channel.members()
                self.checked(root, msg, signature(p), found)
            except InvalidPost:
                raise
            except (Blocked, OSError, ValueError):
                print("Reader check failed. Send !glad readers again.", file=sys.stderr)
                # This one-time notice contains no room data. Check the same audience again.
                self.channel.check_reply(root, found)
                self.channel.reply(root, t("Check failed. Resend `!glad readers`."), "notice-"+msg)
                return
        elif not check_message():
            return
        accepting = not plain and op == "work" and question.partition("|")[0].strip().lower() == "accept"
        answering = not plain and op == "work" and question.lower().split(None, 1)[:1] == ["answer"]
        order = None
        if not deferred and not readers:
            # A status read may be retried. Consume the command before the first diff post.
            if ((accepting or answering) and msg != root and target and not p.get("file_ids")
                    and -30000 <= now()-p["create_at"] <= 120000):
                order = self.call("work", target, "status")
            # Commit before the first change, even if its reply never arrives.
            if not self.handled(msg):
                return
            if saved and not -30000 <= now()-p["create_at"] <= 120000:
                self.send(root, "notice-"+msg, t("Command expired. It was not executed."))
                return
        if not text:
            self.send(root, "notice-"+msg, t("Send a question with text files. Describe images in words."))
            return
        if attached and (self.one("SELECT 1 FROM mobile WHERE root=?",root) or
                         not plain and not op.startswith("@") and op not in
                         ("chat","issue","review","brainstorm","solo","group","group-review","project",
                          "source","next","d20","mention",*addressing.SEATS)):
            self.send(root, "notice-"+msg, t("This command takes no files. Nothing started."))
            return
        if found is not None:
            self.db.execute("BEGIN IMMEDIATE")
            try:
                self.db.execute("DELETE FROM readers")
                self.db.executemany("INSERT INTO readers VALUES(?)", [(i,) for i in found])
                self.db.commit()
            except Exception:
                self.db.rollback()
                raise
            self.channel.readers = found

        def say(body):
            if deferred:
                self.update(msg, root, signature(p), body, set())
                self.last.pop(msg, None)
            else:
                return self.send(root, "notice-"+msg, body)

        if not plain and op not in KNOWN and not op.startswith(("@", "https://github.com/")):
            names = {cmd.split()[0].lower() for _, rows in manual_groups() + manual_code() for cmd, _ in rows}
            closest = difflib.get_close_matches(op, names, n=1)
            say(t("Unknown command. ") + (t("Did you mean `!glad {command}`? ", command=closest[0]) if closest else "")
                + t("All commands with `!glad help all`."))
            return
        if not plain and op == "board":
            if msg != root or question not in ("", "off"):
                say(t("Send !glad board or !glad board off in the channel."))
                return
            self.board(msg, off=bool(question))
            return
        if not plain and op == "readers":
            names = ", ".join(addressing.safe("@"+self.channel.api("/users/"+i)["username"])
                              for i in sorted(self.channel.readers)[:20])
            say(t(
                "Channel readers: {count} ({names}). They see everything here, including earlier history. "
                "Only your commands and reactions count. If membership changes, the service stops until you "
                "send `!glad readers` again.",
                count=len(self.channel.readers), names=names,
            )
                if self.channel.readers else t("Only you and the service can read this channel."))
            return
        if (not plain and op=="watch") or self.one("SELECT 1 FROM mobile WHERE root=?",root):
            if not -30000 <= now()-p["create_at"] <= 120000:
                say(t("Request expired. Refresh with !glad status in the thread."))
                return
            self.mobile(p,root,"text" if plain else op,question,say)
            return
        if msg == root and not plain and (op in ("export", "adr", "catch-up", "name", "change-group", "compare", "highlights", "points")
                                           or op == "reveal" and question):
            say(t("Send this in the conversation thread."))
            return
        if accepting or answering:
            if not -30000 <= now()-p["create_at"] <= 120000:
                say(t("Request expired. Check `!glad work`.") if answering else t("Request expired. Resend `!glad work accept`."))
                return
            room = self.one("SELECT room FROM active_threads WHERE root=?",root)
            assignment.request(self,room,root,p,op,question,signature,say,order)
            return
        heard = self.call("intent", "--", text if plain else question) if words != ["!glad"] else {}
        issues = []
        if not plain and op == "issue":
            parts = question.split(None, 1)
            if len(parts) != 2 or msg != root:
                say(t("Send `!glad issue URL Question` in the channel."))
                return
            issues = [parts[0]]
            op, question = "chat", parts[1]
        if plain and heard["why"] and not attached:
            reason = projects.explain(self, root, msg)
            if reason and not (msg != root and self.quoted(root)):
                say(reason)
                return
        if plain:
            op, question = "next", text
            if msg != root and (quote := self.quoted(root)):
                if attached and quote != "stale":
                    say(t("A question about a quote takes no files. Nothing sent. Ask without files or discard the quote with `!glad cancel`."))
                    return
                op = "ask"
            elif short and target and not attached:
                if saved:
                    jobs = self.call("show", target)["jobs"]
                latest = jobs[-1]
                if latest.get("forseti") == "step" and latest["state"] == "done" and not latest.get("step_stopped"):
                    step = steps.current(self, target)
                    if not step or step["job"] != retry_job:
                        say(t("Step no longer available. Nothing sent."))
                        return
                    if step["open"] and steps.short_reply(step, text):
                        op = "step"
            # Reserve only simple visibility questions. Explicit model commands
            # always win, even for the same wording.
            quoted = op == "ask"
            if heard["visibility"] and not attached and not quoted:
                op, question = "context", ""
            if heard["links"] and not attached and not quoted:
                if re.fullmatch(r"https://github.com/[^/\s]+/[^/\s]+/(?:issues|pull)/[0-9]+", text):
                    say(t("Load as a source with `!glad issue URL Question`. Nothing loaded yet."))
                    return
                op,question="link",text
        elif ((op in ("stell", "stelle", "link") and heard["links"]) or op.startswith("https://github.com/")):
            op, question = "link", text
        elif op == "link" and not question and (msg == root or not self.links(self.channel.get(root)["message"])):
            op = "context"
        elif op == "link" and (msg == root or question):
            say(t("Use !glad link with a GitHub URL or reply to the original link with !glad link."))
            return
        if (plain and text.startswith("@")) or (not plain and op.startswith("@")):
            op, question = "mention", text if plain else text.split(None, 1)[1]
        inventory = heard.get("inventory") and (plain and op == "next" or not plain and op == "chat")
        if (inventory and not attached and not issues) or (not plain and op == "repos"):
            op, question = "context", ""
        # A waiting question was accepted in time and may outlast a long round.
        if not deferred and now()-p["create_at"] > 120000 or p["create_at"] > now()+30000:
            say(t("Request too old or clocks out of sync. Resend it."))
            return
        if not plain and op == "repo":
            sources.command(self, root, question, say, lambda text: self.send(root, "source-"+msg, text))
            return
        if not plain and op == "tally":
            if question and (not re.fullmatch(r"[0-9]{1,10}", question) or not 1 <= int(question) <= 4294967295):
                say(t("Enter a positive number of days. ") + tally_help())
                return
            data = self.call("tally", *(["--days", question] if question else []))
            for index, body in enumerate(tally_posts(data)):
                self.checked(root, msg, signature(p))
                self.send(root, f"tally-{msg}-{index}", body)
            return
        if plain and op=="next" and not attached and heard["intent"]:
            op="work"
        # A renewal carries a specific question. Until approved, a follow-up
        # must not silently go to the previous (possibly text-only) topic.
        info = op in ("help","context","status") and not question
        if not deferred and self.conversation and (info or op in ("next","d20","cancel",*addressing.SEATS,"mention","work","fix")):
            pending = projects.renewal(self, None if msg == root else root)
            if pending:
                origin, ticket = pending
                if op == "cancel":
                    projects.prepare(self,p,origin,None,op,question,say,signature)
                else:
                    say(projects.pending_notice(self,ticket))
                return
            if info and op != "context":
                selected = projects.channel_selection(self) if msg == root else root
                data = self.one("SELECT data FROM proposals WHERE root=?",selected)
                ticket = json.loads(data) if data else {}
                if ticket.get("attach") and ticket.get("ready") and projects.selection_current(self,ticket):
                    say(projects.pending_notice(self,ticket))
                    return
        if plain and op == "next" and not attached and heard.get("closing") and not deferred:
            # A thumbs up on "passt" must not look like approval of waiting work.
            thread = self.one("SELECT root FROM work_threads WHERE room=?",target)
            if thread:
                order = self.call("work",target,"status")
                if order["state"] in ("draft","complete","held","uncertain"):
                    say(t("Nothing approved or accepted. ")+assignment.next_step(order)
                        +(t("\nAssignment thread: ")+self.channel.permalink(thread) if thread != root else ""))
                    return
            # A selected project takes the next question, so an older one waits for no answer here.
            selection = projects.channel_selection(self) if msg == root else root
            if (not target or not self.call("show", target).get("awaiting_answer")
                    or selection and projects.reply_action(self, selection, question) != "next"):
                acknowledge = getattr(self.channel, "acknowledge", None)
                if acknowledge:
                    try:
                        self.checked(root, msg, signature(p))
                        acknowledge(msg)
                    except (Blocked, InvalidPost, OSError, ValueError):
                        pass
                return
        if not deferred and op in ("next","d20","cancel",*addressing.SEATS,"mention"):
            selection = projects.channel_selection(self) if self.conversation and msg == root else None
            if self.conversation and msg == root and op in ("next","d20") and question:
                expired = None if attached else projects.expired_choice(self,selection)
                if expired:
                    previous, name = expired
                    projects.prepare(self,p,root,None,"renew-"+op,name,say,signature)
                    if self.one("SELECT 1 FROM proposals WHERE root=?",root):
                        self.db.execute("DELETE FROM proposals WHERE root=?",(previous,))
                    return
            if msg != root and op != "cancel":
                selection = root
            if selection:
                parent = self.one("SELECT room FROM active_threads WHERE root=?",selection)
                action = "cancel" if op == "cancel" else projects.reply_action(self,selection,question)
                if action == "choose":
                    say(t("Select the project number first or cancel with !glad cancel."))
                    return
                if attached and action != "next":
                    say(t("For files start a new conversation or review with the question."))
                    return
                if action != "next":
                    if op in (*addressing.SEATS,"mention"):
                        say(t("Ask both participants to start the project conversation. Then you can ask individuals."))
                        return
                    approved = projects.prepare(self,p,selection,parent,action,question,say,signature)
                    if approved:
                        self.start_review(approved,parent,root,p,say,order="d20" if op=="d20" else "round-robin")
                    return
        if plain and op == "next" and not attached and heard["usage"]:
            topic = projects.current_topic(self) if msg == root else root
            active = self.one("SELECT room FROM active_threads WHERE root=?",topic)
            if not active or not self.call("show",active)["launch"].get("project"):
                op, question = "help", ""
        if op == "groups":
            say(addressing.describe(self))
            return
        if op == "help" and question.lower() != "all":
            say(self.guide(root, msg == root, current=not plain))
            return
        if op == "defaults" and question.split(None, 1)[:1] == ["reset"]:
            name = question.split(None, 1)[1].strip() if len(question.split()) > 1 else ""
            name, _, now_word = name.partition(" ")
            project = self.projects.get(name)
            if not project:
                say(t("Reset project defaults with `!glad defaults reset NAME`. Available: ")
                    + (", ".join(self.projects) or t("no projects")))
                return
            # The engine binds the code to both states as shown and checks it again.
            word, _, code = now_word.strip().partition(" ")
            result = self.call("defaults", "--reset", "--repo", project["path"],
                               *(["--approve", code] if word in ("now", "jetzt") and code else ["--preview"]))
            if "approve" in result:
                show = lambda c: (", ".join(f"{k.upper()} {v}" for k, v in sorted((c.get("profiles") or {}).items()))
                                  + " · " + (t("1 turn") if (c.get("limits") or {}).get("turns") == 1
                                             else t("{turns} turns", turns=(c.get("limits") or {}).get("turns")))
                                  + " · " + (t("1 hour") if (c.get("limits") or {}).get("hours") == 1
                                             else t("{hours} hours", hours=(c.get("limits") or {}).get("hours")))
                                  + t(
                                      "\n  Roles: {roles}",
                                      roles=json.dumps(c.get('roles') or {}, ensure_ascii=False)[:300],
                                  )
                                  + t(
                                      "\n  Knowledge access: {knowledge}",
                                      knowledge=json.dumps(c.get('knowledge') or {}, ensure_ascii=False)[:300],
                                  ))
                say(addressing.safe(
                    t(
                        "**Reset defaults for {name}?**\nNow (project): {project}\nAfter reset (home): {home}\n",
                        name=name, project=show(result['project']), home=show(result['home']),
                    )
                    + (t("State changed since preview.\n") if now_word.strip() else "")
                    + t(
                        "The project file will be backed up on the host. Running assignments stay unchanged."
                        "\nConfirm with `!glad defaults reset {name} now {approve}`.",
                        name=name, approve=result['approve'],
                    )))
            elif result["reset"]:
                say(t(
                    "Project defaults for {name} reset and backed up on the host. Applies to new "
                    "assignments. Running assignments stay unchanged.",
                    name=name,
                ))
            else:
                say(t("{name} already uses home defaults. Nothing to do.", name=name))
            return
        if op in ("defaults","help"):
            project = self.projects.get(question) if op == "defaults" and question else None
            if op == "defaults" and question and not project:
                say(t("Unknown project. See !glad help."))
                return
            try:
                choice = self.describe(self.defaults(project))
            except Blocked:
                choice = t("Defaults unavailable. Check both profiles, project and limits with `gladsheim-room defaults`.")
                if op == "defaults":
                    say(choice)
                    return
            if op == "defaults":
                say(t("New assignments · ") + choice)
                return
            lines = [f"**Gladsheim** · {choice}"]
            if self.conversation:
                lines.append(t(
                    "Just keep writing. Channel messages use the latest topic. Thread replies stay in their "
                    "conversation. A simple thank you starts no round."
                ))
            lines.append(t("Attach up to four UTF-8 text files, 64 KiB total. No images. You always decide."))
            groups = manual_groups()
            if self.projects:
                groups[1:1] = manual_code()
                # The engine decides which projects may be changed (gladsheim source allow).
                writable = sorted(n for n, v in getattr(self, "source_views", {}).items() if v.get("work"))
                lines.append(t("Projects: ") + ", ".join(self.projects) + t(" · Changes allowed: ") + (", ".join(writable) or
                             t(
                                 "none, assignments remain dry runs. Enable on the host with `gladsheim "
                                 "source allow NAME --profile ...`"
                             )))
            else:
                lines.append(t("No Git project enabled. For code reviews the operator sets up a copy and a commit."))
            say("\n".join(lines) + "\n" + manual(groups))
            return
        # The newest *topic* stays current. Replies in older threads never
        # change that choice. Each channel follow-up gets its own reply thread.
        if self.conversation and msg == root and not deferred and op in follow_ups:
            topic = projects.current_topic(self)
            if topic:
                self.db.execute("INSERT INTO links VALUES(?,?,?)", (msg, topic, signature(p)))
                if not check_message():
                    return
            elif plain and op == "next":
                op = "chat"
        room = self.one("SELECT room FROM active_threads WHERE root=?", root)
        if op == "add":
            parts = question.split(None, 1)
            seat = []
            if parts and re.fullmatch("[a-hA-H]", parts[0]):
                seat = ["--seat", parts[0].lower()]
                question = parts[1] if len(parts) == 2 else ""
            if not room or msg == root or not question or len(question.encode()) > 8192:
                say(t("Send `!glad add Text` or `!glad add B Text` in the thread with up to 8192 UTF-8 bytes."))
                return
            self.checked(root, msg, signature(p))
            try:
                view = self.call("--send-id", "mm-"+msg, "add", room, "--after", retry_job, *seat, "--", question)
            except (Blocked, OSError, ValueError, subprocess.SubprocessError) as error:
                detail = getattr(error, "detail", "")
                reasons = {
                    "This room is paused": t("Room paused. Resume with `!glad resume` first."),
                    "This room is closed": t("Room closed. Start a new conversation with `!glad chat Question`."),
                    "Time is up": t("Time is up. Extend with `!glad extend 24h` and ask again."),
                    "A running session": t("A running session holds this seat. Ask it directly next round."),
                    "An assignment": t("This assignment uses the approved text. Prepare a correction afterwards."),
                    "This is a manual turn": t("This is a manual turn. Send as the next question with `!glad next Text`."),
                    "This check": t("This check uses the approved text. Prepare another check."),
                    "No fresh client": t("No fresh client working now. Send as the next question with `!glad next Text`."),
                    "Conversation changed": t("Round changed. Check `!glad status`."),
                }
                say(next((body for key, body in reasons.items() if key in detail),
                         t("Addition unconfirmed. Check `!glad status`. No automatic resend.")))
                return
            selected = view.get("added", [])
            body = additions(view["jobs"], selected)
            say(body or t("Already received. Check `!glad status`."))
            if body:
                self.last[msg] = digest(body), 0
                self.addition_posts[msg] = (room, root, signature(p), selected)
            return
        if op in ("work","fix","adjust","drop"):
            if op == "work" and question.lower() in ("pause", "resume", "stop"):
                question = question.lower()
            if (not self.projects and op in ("work", "fix") and question
                    and question not in ("pause", "resume", "stop")):
                say(t(
                    "Changes require a Git review. No project enabled here. See !glad context for sources. "
                    "No assignment started."
                ))
                return
            try:
                assignment.request(self,room,root,p,op,question,signature,say)
            except Blocked as error:
                if "Red-green needs a configured project test" in getattr(error,"detail",""):
                    say(t("Red-green requires a configured project test. Assignment unchanged."))
                    return
                say(t(
                    "Assignment unconfirmed. Check !glad work, template and criteria. Record a decision or "
                    "use !glad fix for a direct correction."
                ))
            return
        if op in ("invite","share","withdraw","grant","release"):
            say(t("Gladsheim works for one owner. Others read along. Manage members in Mattermost."))
            return
        if op == "context":
            if self.conversation and msg == root and not question:
                selected = projects.channel_selection(self)
                if selected:
                    ticket = json.loads(self.one("SELECT data FROM proposals WHERE root=?",selected))
                    if projects.selection_current(self,ticket):
                        say(sources.inventory(self) + t(
                            "\n**{name}** selected. Ask your question in the channel or the selection thread."
                            " No new checkout yet.",
                            name=ticket['name'],
                        ))
                        return
            detailed = not inventory and (plain or words[1].lower() == "context")
            projects.offer(self, p, root, room, question, say, signature, detailed=detailed)
            return
        if op == "cancel" and self.call("cite","drop","--thread",self.thread(root))["dropped"]:
            say(t("Quote discarded. No model started."))
            return
        if op == "inbox":
            if question and not re.fullmatch(r"[1-9][0-9]{0,5}",question):
                say(t("Use !glad inbox for the first page, then !glad inbox 2."))
                return
            body = self.pending_threads(int(question or 1))
            for key, part in self.parts(f"inbox-{msg}", body):
                self.checked(root,msg,signature(p))
                self.send(root, key, part)
            return
        if op == "project" and question:
            parts = question.split()
            project = self.projects.get(parts[0],{})
            if attached or parts[1:2] in (["--base"], ["--template"], ["--criteria"], ["--test"], ["--issue"]) or (msg == root and "github_snapshot" in project):
                op = "source"
        if op in ("link","source","pick","start","refresh","cancel","back"):
            approved=projects.prepare(self,p,root,room,op,question,say,signature)
            if approved:
                self.start_review(approved,room,root,p,say)
            return
        if not room and msg != root and op == "retry" and not question:
            saved = self.db.execute("SELECT stamp,request FROM preparation WHERE root=?", (root,)).fetchone()
            original = self.channel.get(root)
            if not saved or signature(original) != saved[0]:
                say(t("No unchanged request to retry. Start again."))
                return
            self.checked(root, root, saved[0])
            words = addressing.command_words(original["message"].strip())
            if words[0] == "!glad":
                op, question = words[1].lower(), words[2].strip()
            else:
                op, question = "chat", original["message"].strip()
            attached = bool(original.get("file_ids"))
            if op == "issue":
                url, question = question.split(None, 1)
                issues = [url]
                op = "chat"
            retry = saved
        else:
            retry = None
        group = None
        selected_project = None
        if op in ("group", "group-review") and not room and (msg == root or retry):
            if op == "group-review":
                fields = question.split(None, 1)
                if len(fields) != 2 or fields[0] not in self.projects:
                    say(t(
                        "Choose an enabled project from !glad repos. Try !glad group-review sample "
                        "Installation | Question"
                    ))
                    return
                selected_project, question = fields
            group = self.call("choose-lineup","--",question)
            if group:
                question = group["question"]
            else:
                example = "group-review "+selected_project if selected_project else "group"
                say(t("Choose a group from !glad groups. Try !glad {example} Installation | Question", example=example))
                return
            op = "project" if selected_project else "chat"
        special = []
        if op == "advice":
            # Forseti runs on seat A or B, or on any profile named here.
            request = re.fullmatch(r"([aAbB]|[a-z]+:[\w.\-]+:[a-z]+)\s+(?:([^|]+)\|)?(.+)", question, re.S)
            if (room or not request or not request[3].strip() or len(question.encode()) > 8192):
                say(t(
                    "Send a new message with your idea. Try !glad advice B Which queue? Or include a goal "
                    "with !glad advice B Avoid downtime | Which queue? A model such as claude:sonnet:high "
                    "also works in place of B."
                ))
                return
            advisor, goal, question = ((v or "").strip() for v in request.groups())
            special = ["--advice-goal=" + goal]
        if not room and ((msg != root and not retry) or op not in ("advice", "chat", "review", "project", "solo", "brainstorm")):
            say(t("No conversation in this thread. Start a topic with `!glad chat Question`."))
            return
        busy = None
        if room:
            view = self.call("show", room)
            busy = self.busy(room, view)
            if retry_job and (not view["jobs"] or view["jobs"][-1]["job"] != retry_job):
                say(t("Round changed. Nothing sent. Check `!glad status`."))
                return
            choice = self.launched(view)
            profiles = choice["pair"]
            can = view["can"]
            if op in ("export", "adr", "catch-up", "compare", "highlights", "points"):
                self.room_report(root, msg, signature(p), view, op, question, say)
                return
            if op == "name":
                parts = question.split(None, 1)
                if len(parts) != 2 or view["phase"] != "open" or view.get("purpose") not in ("chat", "brainstorm"):
                    say(t("Rename a seat in an open conversation with `!glad name B Skeptic`."))
                    return
                try:
                    self.call("name", room, "--", parts[0].lower(), parts[1])
                except Blocked:
                    say(t("Check seat and name. Choose a unique name of up to 24 characters."))
                    return
                say(addressing.safe(t("Seat {seat} is now {name}. History kept.", seat=parts[0].upper(), name=parts[1])))
                return
            if op == "change-group":
                if busy:
                    say(refused(view)["busy"])
                else:
                    self.change_group(p, root, room, question, say)
                return
            if op == "reveal" and not self.unchanged(room, root, p):
                say(t("The approved question was edited or deleted. Its answers stay out of this thread. Read them in the terminal."))
                return
            if op == "reveal" and question:
                self.partial_reveal(p, root, view, question.lower(), say)
                return
            if op == "waiting":
                self.point_card(root,room,msg,signature(p))
                return
            if op == "flag":
                m=re.fullmatch(r"[pP]([1-9][0-9]{0,5})(?:v([1-9][0-9]{0,5}))? +(environment|criterion|scope|defect) *\| *(.+)",question,re.S)
                if not m or not m[4].strip():
                    say(t("Try !glad flag P1 environment | Missing test environment"))
                    return
                self.checked(root,msg,signature(p))
                try:
                    guard = self.point_guard(root,room,m)
                    record=self.call("flag",room,m[1],m[3],"--guard",guard,"--",m[4])
                except Blocked:
                    self.point_card(root,room,msg,signature(p),stale=True)
                    return
                note = t(
                    "P{number} · {to} · {next}\nRecorded. No message or model request sent.\n",
                    number=m[1], to=record['to'], next=record['next'],
                )
                self.point_card(root,room,msg,signature(p),prefix=note)
                return
            if op in ("adopt","clarify"):
                self.follow(p, root, msg, view, op, question, busy, say)
                return
            if op == "recheck":
                self.recheck(p, root, msg, room, profiles, question, busy, say)
                return
            if op == "revisit":
                if view["phase"] != "decided":
                    say(t("Record a decision first."))
                    return
                self.checked(root,msg,signature(p))
                date = "none" if question.lower() in ("none", "ohne") else iso_day(question)
                try:
                    self.call("revisit",room,"--",date)
                except Blocked:
                    say(date_hint())
                    return
                say(t("Revisit date cleared.") if date=="none" else t("Revisit on ") + addressing.safe(date))
                return
            if op in ("decide","why","confirm","reject","defer","fixed"):
                self.finding(op,question,view,root,msg,signature(p),busy,say)
                return
            if op == "continue":
                successor.command(self,p,root,msg,room,view,choice,question,say,signature)
                return
            if op=="correct":
                if can["edit"]!="ok" or not question or len(question.encode())>8192:
                    say(t("Save a correction in an open conversation with !glad correct Text."))
                    return
                self.checked(root,msg,signature(p))
                self.call("correction","set",room,"--origin",f"{msg}:{signature(p)}","--",question)
                self.advance(room)
                say(t(
                    "Correction saved as a draft in this thread. No model started. Current round unchanged. "
                    "Then send with !glad next in order or roll with !glad d20 (turns: {turns}). Discard "
                    "with !glad discard.",
                    turns=len(profiles),
                ))
                return
            if op=="discard" and not question:
                if msg != root and self.foreign_draft(room, root):
                    say(t("The correction belongs to another thread. Discard it there or in the channel."))
                    return
                self.call("correction","discard",room)
                say(t("No pending correction. Nothing sent."))
                return
            def publish_finished():
                if not busy or view["phase"] != "open":
                    return ""
                row = self.db.execute("SELECT * FROM pending WHERE id=?", (busy,)).fetchone()
                selected = json.loads(row[3])
                try:
                    # An answer may have arrived since this command was read.
                    if row[4] in ("publish", "asked") and any(
                            j.get("answer") and j["job"] in selected for j in self.call("show", room)["jobs"]):
                        self.deliver(*row, ending=True)
                except (Blocked, OSError, ValueError, subprocess.SubprocessError):
                    return t(" Some finished answers may be missing from the thread.")
                return ""

            if op=="interrupt" and not question:
                if can["interrupt"]!="ok":
                    say(t("No active open round. Check !glad status."))
                    return
                # A round from the terminal has no pending post. What participants ask each other belongs to it.
                ids=[j["job"] for j in view["jobs"] if not j.get("asked_by")]
                self.checked(root,msg,signature(p))
                try:
                    self.call("interrupt",room,ids[-1])
                except Blocked:
                    say(t("Interruption unconfirmed or round already changed. Check !glad status."))
                    return
                missing = publish_finished()
                if busy and ids[-1] in json.loads(self.one("SELECT jobs FROM pending WHERE id=?",busy)):
                    target,stamp=self.db.execute("SELECT root,stamp FROM pending WHERE id=?",(busy,)).fetchone()
                    if not missing and (not view.get("project_test") or self.one("SELECT receipt FROM outbox WHERE id=?", "test-"+room)):
                        self.db.execute("DELETE FROM pending WHERE id=?",(busy,))
                    self.last.pop(busy,None)
                    self.update(busy,target,stamp,t("Round interrupted · Conversation paused."),set())
                self.advance(room)
                say(t(
                    "Round interrupted. Requests already sent may continue. !glad resume only lifts the "
                    "pause. Your draft stays unsent."
                ) + missing)
                return
            if op == "pass":
                seats = [j for j in view["jobs"] if j["state"] == "uncertain" and not j.get("voice")
                         and (not question or j["seat"] == question.lower())]
                if len(seats) != 1 or can["edit"] != "ok" and view["phase"] != "stopped":
                    say(t("Choose one uncertain turn with `!glad pass A`. Check `!glad status`."))
                    return
                self.checked(root, msg, signature(p))
                try:
                    self.call("pass", seats[0]["job"])
                except Blocked:
                    say(t(
                        "First check on the engine host that the client has ended. Then run "
                        "`gladsheim-room recover {job} --ended` there and repeat `!glad pass {seat}`.",
                        job=seats[0]["job"], seat=seats[0]["seat"].upper(),
                    ))
                    return
                say(t("No answer received.") + " " + t("The booked turn still counts.")
                    + (" `!glad resume`" if can["edit"] == "ok" else ""))
                return
            if op == "unrequest":
                fresh.withdraw(self, p, root, view, busy, say, signature)
                return
            if op == "resume" and question in ("at reset", "cancel"):
                try:
                    if question == "cancel":
                        result = self.call("resume", room, "--cancel")
                    elif can["edit"] == "ok" and any(j.get("status") == "rejected" for j in view.get("current_limits", [])):
                        result = self.call("resume", room, "--at-reset")
                    else:
                        order = self.call("work", room, "status")
                        if order["state"] == "held" and order["result"].get("limit_job"):
                            result = self.call("work", room, "resume", "--at-reset")
                        else:
                            result = self.call("resume", room, "--at-reset")
                    say(continuation(result))
                except Blocked as error:
                    say(continuation_problem(getattr(error, "detail", "")))
                return
            if op == "status":
                details = ""
                if can["unrequest"] == "ok":
                    # The reason of a request that was never sent follows below.
                    details += "\n" + t("Withdraw with `!glad unrequest`. No automatic restart.") if fresh.request(view).get("not_sent") else t(
                        "\nOne-off request start uncertain. Check first, then withdraw with `!glad "
                        "unrequest`. No automatic restart."
                    )
                shown = False
                if busy:
                    ids, stage = self.db.execute("SELECT jobs,stage FROM pending WHERE id=?", (busy,)).fetchone()
                    # This reply stays in the thread, so it leaves out the step of the moment.
                    jobs = [dict(j, progress=None) for j in view["jobs"] if j["job"] in json.loads(ids)]
                    if [j["job"] for j in jobs] == json.loads(ids):
                        details = "\n" + self.activity(self.seated(choice, view), jobs, stage, view.get("paused"))[0]
                        shown = True
                if not shown and (record := additions(view["jobs"])):
                    details += "\n" + record
                private = {j["job"] for j in view["jobs"] if j.get("shared") is False}
                limits = [n for n in view.get("current_limits", []) if n.get("job") not in private]
                if not shown and limits:
                    details += "\n" + addressing.limit_text(limits)
                if view.get("continuation_reason") or view.get("continuation") and view["continuation"].get("job") not in private:
                    details += "\n" + continuation(view)
                for job in view["jobs"]:
                    if job["job"] not in private and (reason := turn_problem(job)):
                        details += f"\n{addressing.name(job)} · {reason}"
                if notice := stalled(view):
                    details += "\n" + notice
                checkpoint = self.checkpoint(self.call("progress",room))
                if (test := view.get("project_test")) and not test.get("running"):
                    details += "\n" + self.test_status(test)
                details+=self.publication_status(root if msg != root else None,room,view)
                try:
                    draft=self.correction(room,root,view,channel=msg == root)
                    if draft:
                        details+=t("\nDraft · ")+addressing.safe(draft[:600])+t("\n!glad next or !glad d20 sends to the group.")
                except Blocked:
                    details+=t("\nCorrection missing or outdated. Update with !glad correct Text.")
                revision = (view.get("material") or {}).get("project_revision")
                if revision and not shown:
                    details += "\nGit · " + revision[:12]
                if can["edit"] == "ok" and view["phase"] == "open" and view.get("first"):
                    details += t("\nNext group question · ") + standing(view)
                for seat, value, compacted in self.contexts(view, profiles):
                    details += t("\n{seat} · Context {context}", seat=seat, context=value)
                    if compacted:
                        details += t(" · session compacted")
                report = checkpoint+"\n"+self.describe(self.seated(choice, view))+details+"\n"+build()
                for key, part in self.parts(f"status-{msg}", report):
                    self.checked(root, msg, signature(p))
                    self.send(root, key, part)
                return
            if op == "order":
                if question:
                    try:
                        view = self.call("order", room, question.lower())
                    except Blocked:
                        say(t(
                            "Use `!glad order together`, `!glad order round-robin` (short `rr`) or `!glad "
                            "order d20` in an open room."
                        ))
                        return
                say(t("Order · ") + standing(view) + t(". Applies to each group question until changed. `!glad d20 Question` rolls once."))
                return
            if op == "vm":
                if question:
                    try:
                        view = self.call("vm", room, question.lower())
                    except Blocked:
                        say(t(
                            "Not changed. Use `!glad vm on` or `!glad vm off` in an open room. `on` needs "
                            "Docker Sandboxes on the engine host."
                        ))
                        return
                say(t("Agents that start from now on work in disposable virtual machines and may run commands there.")
                    if view.get("vm") else t("Agents that start from now on work without a virtual machine."))
                return
            if op == "extend":
                wanted = re.fullmatch(r"(?:(\d{1,3}))?(?:(?:^|\s+)(\d{1,3})\s*h)?", question)
                if not question or not wanted:
                    say(t(
                        "Turns left: {remaining}. `!glad extend 20` adds 20 turns, `!glad extend 24h` adds "
                        "24 hours, `!glad extend 20 24h` adds both.",
                        remaining=view['remaining'],
                    ))
                    return
                self.checked(root,msg,signature(p))
                try:
                    self.call("extend",room,"--turns",wanted[1] or "0","--hours",wanted[2] or "0")
                except Blocked:
                    say(t("Could not extend. Use in an open conversation between rounds. Maximum 100 turns and 30 days."))
                    return
                say(t("Extended. Nothing sent.\n") + self.checkpoint(self.call("progress",room)))
                return
            if op in ("pause", "resume") and not question:
                if can["edit"] != "ok":
                    say(t("This room is closed."))
                    return
                if bool(view.get("paused")) != (op == "pause"):
                    try:
                        self.call(op, room)
                    except Blocked:
                        say("\n".join(turn_problem(j) for j in view["jobs"] if j["state"] == "uncertain" and not j.get("voice"))
                            or t("Status change unconfirmed. Check locally."))
                        return
                if op == "pause":
                    self.advance(room)
                say(t("Paused. Running requests may finish.") if op == "pause" else
                    t("Resumed. No new assignment started."))
                return
            if op == "stop" and not question:
                if can["edit"] != "ok":
                    say(t("This room is closed."))
                    return
                self.call("stop", room)
                missing = publish_finished()
                if busy:
                    target, stamp = self.db.execute("SELECT root,stamp FROM pending WHERE id=?", (busy,)).fetchone()
                    self.update(busy, target, stamp, t("Round stopped."), set())
                    self.last.pop(busy, None)
                if not missing and (not view.get("project_test") or self.one("SELECT receipt FROM outbox WHERE id=?", "test-"+room)):
                    self.db.execute("DELETE FROM pending WHERE id=?", (busy,))
                self.advance(room)
                say(t("Room stopped. Requests already sent may continue.") + missing)
                return
            if busy or plain and op == "next" and can["ask_one"] == "busy":
                # The engine keeps the place; this post is read again before it is sent.
                if plain and op == "next" and not deferred and len(text.encode()) <= 8192 and text != "-":
                    self.db.execute("INSERT OR IGNORE INTO queued VALUES(?)", (room,))
                    held = self.call("queue","put",room,"--origin",f"{msg}:{signature(p)}")
                    if held["queued"]:
                        say(t("⏳ Your follow-up will run after this round."))
                        return
                    if held["reason"] in refused():
                        say(refused(view)[held["reason"]])
                        return
                say(refused(view)["paused" if can["queue"]=="paused" else "busy"])
                return
            answers = self.unpublished(view) if op == "reveal" and can["reveal"] == "revealed" else []
            if op == "reveal" and (can["reveal"] != "revealed" or answers) and not question:
                if can["reveal"] not in ("ok", "revealed"):
                    say(t("Opinions still incomplete.") if can["reveal"]=="busy" else refused()[can["reveal"]])
                    return
                self.checked(root, msg, signature(p))
                if not answers:
                    initial = [j["job"] for j in self.opening(view)]
                    # A lost reply can be checked without repeating the command.
                    for command in ("reveal", "show"):
                        try:
                            view = self.call(command, room)
                            break
                        except (Blocked, OSError, ValueError, subprocess.SubprocessError):
                            view = None
                    if (not view or view["can"]["reveal"] != "revealed" or not initial
                            or [j["job"] for j in self.opening(view)] != initial):
                        say(t("Reveal unconfirmed. Check `!glad status`."))
                        return
                    answers = [j for j in self.unpublished(view) if j["job"] in initial]
                if answers:
                    self.track(p, root, answers, "publish")
                else:
                    say(t("No answer received."))
                missing=[f"P{point['number']} · {point_question(point)}" for point in view.get("points",[]) if point.get("missing_source")]
                if missing:
                    self.send(root,"missing-"+msg,"\n".join(missing))
                return
            planned = None
            if op == "step" and question.lower().split(None, 1)[:1] != ["start"]:
                # Reading or stopping a step starts no turn.
                planned = steps.plan(self, room, view, question, say)
                if not planned:
                    return
            if can["ask_one"] not in ("ok","budget"):
                say(refused(view)[can["ask_one"]])
                return
            if fresh.command(self, p, root, view, choice, op, question, say, signature):
                return
            guard = guide = None
            if op == "guide":
                question, guard, guide = self.guide_step(room, view, profiles, question, say) or (None, None, None)
                if not question:
                    return
                op = "next"
            if op in ("next","d20") and not question:
                try:
                    question=self.correction(room,root,view,channel=msg == root)
                except Blocked:
                    say(t("Draft missing or changed. Save again with !glad correct Text."))
                    return
                if not question:
                    say(t("No draft for this thread. Ask directly with !glad d20 Question or !glad next Question."))
                    return
            if op == "mention":
                quote = self.quoted(root)
                if quote == "stale":
                    self.call("cite","drop","--thread",self.thread(root))
                elif quote:
                    say(t("Quote active. Select a recipient with !glad argument Role or use !glad cancel."))
                    return
                to = self.call("address",room,"--",question)
                if to:
                    op, question = to["seat"] or "next", to["question"]
                else:
                    say(t("Recipient unclear. Choose a name or letter from !glad context."))
                    return
            if op in ("quote","original","argument"):
                addressing.preview(self,root,view,op,question,say,p,signature)
                return
            count = 1
            if op == "ask" and not plain and re.match(r"(?i)(?:[a-h]\s+)?p\d+\b", question):
                self.ask_points(p, root, view, question, say)
                return
            if op == "ask":
                pin = addressing.request(self, root, view, p)
                if not pin:
                    if plain and self.quoted(root) == "stale":
                        # Meant for one participant, so this question goes to nobody. The next one follows the usual rules.
                        self.call("cite","drop","--thread",self.thread(root))
                        say(t("Quote expired. Nothing sent. Select again with `!glad quote Role` or ask everyone by sending the question again."))
                        return
                    say(t("Quote missing, expired or unconfirmed. Select again with !glad quote Role."))
                    return
                before, separator, suffix = question.rpartition("|")
                again = not plain and separator == "|" and suffix.strip() in ("now", "jetzt")
                if again:
                    question = before.strip()
                question = question or (view["jobs"][-1]["point"]["question"] if pin.get("repeat_question") else pin["question"])
                action = ["check",room,pin["source"],pin["seat"],"--paragraph",str(pin["paragraph"]),
                          "--after",pin["after"],"--material",pin["material"],*addressing.against(pin)]
                if again:
                    action.append("--again")
            elif op in ("forseti", "step") or op in tuple(addressing.SEATS):
                if op == "step":
                    planned = planned or steps.plan(self, room, view, question, say)
                    if not planned:
                        return
                    seat, question, special = planned
                    if seat is None:
                        fresh.send(self, p, root, view, choice, special, ["answer", "--", question], say, signature)
                        return
                elif op == "forseti":
                    fields = question.split(None, 1)
                    if not fields or fields[0].lower() not in tuple(addressing.SEATS):
                        say(t("Who should summarize? Try !glad forseti B or !glad forseti A open risks"))
                        return
                    seat = fields[0].lower()
                    question = fields[1] if len(fields) == 2 else ""
                    special = ["--forseti"]
                else:
                    seat = op
                if seat not in addressing.active_seats(view):
                    say(t("This seat is free. See !glad context for participants."))
                    return
                if op in ("forseti", "step") and any(x["seat"] == seat and x.get("session") for x in view["participants"]):
                    say(t("A running session holds this seat. ") + fresh.help())
                    return
                action = ["challenge", room, seat, "--shared-context", "--after", view["jobs"][-1]["job"]]
            elif op in ("next", "d20"):
                count = len(profiles)
                if can["ask"] != "ok":
                    say(refused(view)[can["ask"]])
                    return
                action = ["discuss", room, "--after", view["jobs"][-1]["job"],
                          "--order", "d20" if op == "d20" else view["next_order"]]
                if guard:
                    # The engine checks room, points and budget against the guide preview,
                    # the client the guide's rules right before sending (N23).
                    action += ["--guard", guard]
                    special = special + ["--guide", guide]
            else:
                say(t("Use `!glad next Question` for the group or `!glad help` for an overview."))
                return
            if can["ask_one"] != "ok":
                say(refused(view)[can["ask_one"]])
                return
            opts = [*special, "--room-profiles"]
        else:
            spec = None
            if op == "project":
                parts = [selected_project, question] if selected_project else question.split(None, 1)
                spec = self.projects.get(parts[0]) if parts else None
                if not spec:
                    say(t("Project not enabled. Use !glad help for available projects."))
                    return
                if not sources.refresh(self) or self.projects.get(parts[0]) != spec:
                    say(t("Project list changed. Check !glad repos."))
                    return
                if "github_snapshot" in spec:
                    try:
                        if projects.missing(self, spec):
                            say(t(
                                "Groups need a local copy. Download {group} first with F8 in the terminal. "
                                "Nothing started.",
                                group=parts[0],
                            ))
                            return
                    except Blocked:
                        say(t("Check public source. Nothing started."))
                        return
                question = parts[1] if len(parts) == 2 else ""
                action = ["new", "--repo", spec["path"], "--revision", spec["revision"]]
            else:
                action = ["topic"] if op == "review" else ["chat"]
                if op == "brainstorm":
                    action.append("--brainstorm")
                elif op == "solo":
                    action.extend(["--member","A"])
            try:
                choice = self.defaults(spec, seats="" if group else "a" if op=="solo" else "ab")
            except Blocked:
                say(t("Nothing started. Check profiles, project and limits with `gladsheim-room defaults`."))
                return
            label = {}
            if group:
                swapped = "".join(t(
                    " · this start only {seat} {pair}",
                    seat=seat.upper(), pair=group['pair'][addressing.SEATS.index(seat)],
                )
                                  for seat in group["swaps"])
                choice = dict(choice, pair=group["pair"], source=addressing.safe(
                    group["name"] + (swapped + t(" · saved group unchanged") if swapped else "")))
            profiles = choice["pair"]
            if op == "advice":
                special += ["--advice-seats", str(len(profiles))]
                # M12: following the plan later starts with these recipients, whatever the defaults are then.
                label["advice"] = dict(choice)
                profiles = [advisor if ":" in advisor else profiles[addressing.SEATS.index(advisor.lower())]]
                choice = dict(pair=profiles, turns=1, hours=1,
                              source=f"Forseti ({advisor if ':' in advisor else advisor.upper()}) · {choice['source']}")
            label["source"] = choice["source"]
            if spec:
                label["project"] = dict(name=parts[0],revision=spec["revision"])
            count = len(profiles)
            if len(profiles)>choice["turns"]:
                say(t(
                    "Nothing started. The group needs {needed} turns. The limit is {turns}. Choose a smaller"
                    " group or adjust the limit locally.",
                    needed=len(profiles), turns=choice['turns'],
                ))
                return
            action.extend(["--budget", str(choice["turns"]), "--seconds", str(choice["hours"]*3600)])
            opts = [*special, *[arg for profile in profiles for arg in ("--profile", profile)],
                    "--launch", json.dumps(label, sort_keys=True)]
        if (not question and op not in ("forseti", "step")) or len(question.encode()) > 8192 or question == "-":
            say(t("Send a text question of at most 8192 UTF-8 bytes."))
            return
        self.checked(root, msg, signature(p))
        source = root if retry else msg
        source_stamp = retry[0] if retry else signature(p)
        payload = [question, question] if op == "review" else [question]
        if group:
            opts.extend(["--group-version",group["version"]])
            opts.extend(arg for seat in group["swaps"] for arg in ("--group-swap", seat))
        if not room and self.desktop:
            opts.extend(["--channel-origin",self.scope])
        args = ["--send-id", "mm-"+source, *opts, *action, "--", *payload]
        if retry and digest(args) != retry[1]:
            say(t("Project revision or recipients changed. Submit a new request."))
            return
        if attached or issues:
            files, errors = self.channel.files(original if retry else p) if attached else ([], [])
            if errors:
                say("\n".join(errors) + t("\nNothing sent."))
                return
            if room and len(question.encode()) + sum(len(f["text"].encode()) for f in files) > 65536:
                say(t("Question and files must fit in 64 KiB. Nothing sent."))
                return
            scope = "mm:message:" + msg if room else "mm:" + root
            try:
                pin = self.call("offer", "material", "--scope", scope, "--binding", digest(args),
                                *(["--issue", issues[0]] if issues else []),
                                *(["--files"] if files else []), "--", question, files=files)
            except (Blocked, OSError, subprocess.SubprocessError):
                say(projects.material_error())
                return
            self.checked(root, source, source_stamp)
            if not room:
                # The question is still on the original post. Keep only the options.
                ticket = dict(origin=source, stamp=source_stamp, room=None, remote=False,
                              args=args[2:-len(payload)], length=len(question), copies=len(payload), count=count)
                mode = t("Independent review") if op in ("review", "project") else t("Conversation")
                body = (addressing.secret_notice(pin) + projects.material_summary(pin)
                        + mode + " · " + self.describe(choice) + t("\nQuestion · ") + addressing.safe(pin.pop("shown_request")[:1500])
                        + t(
                            "\nStart with ✅ within ten minutes or `!glad start {code}`. Discard with `!glad "
                            "cancel`.",
                            code=pin['code'],
                        ))
                projects.card(self, root, ticket, pin, p, say, signature, body)
                if retry:
                    self.db.execute("DELETE FROM preparation WHERE root=?", (root,))
                return
            self.approvals.redeem(pin["code"], scope, digest(args)+"-"+pin["digest"])
            self.checked(root, msg, source_stamp)
            args[1] = "mm-files-" + pin["code"]
        if retry:
            self.checked(root, root, source_stamp)
            self.db.execute("DELETE FROM preparation WHERE root=?", (root,))
        try:
            view = self.call(*args) if room else self.open_room(root, msg, args)
        except PreparationFailed as error:
            if room:
                raise
            self.checked(root, root, source_stamp)
            self.db.execute("INSERT OR REPLACE INTO preparation VALUES(?,?,?)",
                            (root, source_stamp, digest(args)))
            say(error.describe() + t("\nAfter correcting, restart in the thread with `!glad retry`."))
            return
        except (OSError, ValueError, subprocess.SubprocessError):
            say(t("Start unconfirmed. Check the engine before trying again."))
            return
        except Blocked as error:
            if getattr(error, "login", ""):
                say(error.login)
                return
            if getattr(error, "detail", "") == assignment.codex_login():
                say(assignment.codex_login())
                return
            if attached and "Room sources exceed" in getattr(error, "detail", ""):
                say(t("Including previous sources the limit is eight sources and 64 KiB. Nothing sent."))
                return
            repeat=re.search(r"Nothing changed since turn (\d+)",getattr(error,"detail",""))
            if op=="ask" and repeat:
                say(t(
                    "Nothing has changed since answer {turn}. To check again send `!glad ask Question | "
                    "now`.",
                    turn=repeat[1],
                ))
                return
            if room:
                current = self.checkpoint(self.call("progress",room))
                self.checked(root,msg,signature(p))
                say(t("Start unconfirmed. Check !glad status before resending.\n")+current)
                return
            say(t("Assignment unconfirmed. Check locally before trying again."))
            return
        if not room:
            self.bind(root,view["id"],source_stamp,False,aside=op=="advice",spec=spec)
        self.started(p,root,view,count,say)
        if room and op in ("next","d20") and not plain and len(words)==2:
            try:
                self.call("correction","discard",room)
            except (Blocked, OSError, ValueError, subprocess.SubprocessError):
                print("Could not discard the sent correction.", file=sys.stderr)
        if op == "ask":
            # Any other new turn ends the quote in the engine, and the next plain reply says so.
            try:
                self.call("cite","drop","--thread",self.thread(root))
            except (Blocked, OSError, ValueError, subprocess.SubprocessError):
                print("Could not drop the used quote.", file=sys.stderr)

    def open_room(self, root, msg, args):
        def slow():
            try:
                self.send(root, "slow-"+msg, t("Starting is taking longer. Please wait."))
            except (Blocked, OSError, ValueError):
                print("Could not post the slow start notice.", file=sys.stderr)
        return self.call(*args, on_slow=slow)

    def start_material(self, ticket, original, root, p, say, progress=None):
        pin = ticket["pin"]
        question = original["message"].strip()[-ticket["length"]:]
        args = ["--send-id", "mm-"+ticket["origin"], *ticket["args"], *([question]*ticket["copies"])]
        spec = None
        if "--repo" in ticket["args"]:
            name = json.loads(args[args.index("--launch")+1])["project"]["name"]
            spec = self.projects.get(name) if sources.refresh(self) else None
            if (not spec or spec["path"] != args[args.index("--repo")+1]
                    or spec["revision"] != args[args.index("--revision")+1]):
                say(t("Project list changed. Check !glad repos."))
                return
        request = digest(args)
        self.approvals.redeem(pin["code"], "mm:"+root, request+"-"+pin["digest"])
        self.checked(root, ticket["origin"], ticket["stamp"])
        self.checked(root, p["id"], signature(p))
        args[1] = "mm-sources-" + pin["code"]
        try:
            view = self.open_room(root, p["id"], args)
        except PreparationFailed as error:
            self.db.execute("INSERT OR REPLACE INTO preparation VALUES(?,?,?)",
                            (root, ticket["stamp"], request))
            say(error.describe() + t("\nAfter correcting, restart in the thread with `!glad retry`."))
            return
        except (Blocked, OSError, ValueError, subprocess.SubprocessError) as error:
            login = assignment.codex_login()
            say(login if getattr(error, "detail", "") == login
                else t("Start unconfirmed. Check the engine before trying again."))
            return
        self.bind(root, view["id"], ticket["stamp"], False, spec=spec)
        self.started(p, root, view, ticket["count"], progress or say)

    def start_review(self,approved,parent,root,p,say,*,order="round-robin"):
        path,pin,question,ticket=approved
        choice=pin["choice"]
        opts=[arg for profile in choice["pair"] for arg in ("--profile",profile)]
        selection = ticket["selection_root"]

        def restore(reason):
            for key in ("pin", "asked", "criteria", "ready", "approval_post", "approval_stamp", "reaction"):
                ticket.pop(key, None)
            self.db.execute("INSERT INTO proposals VALUES(?,?)", (selection, json.dumps(ticket)))
            say(reason + t("\nCheck again with !glad refresh."))

        try:
            stamp=signature(self.channel.get(root))
            self.checked(root,p["id"],signature(p))
            self.checked(selection,ticket["origin"],ticket["stamp"])
        except (Blocked, OSError, ValueError):
            restore(t("Could not verify the posts. No model started."))
            return
        order = ticket.get("renewal",order)
        opening = ["project-chat","--order",order] if ticket.get("discussion") else ["new"]
        approval_stamp=signature(p)
        label = dict(source=choice["source"],project=dict(name=pin["name"],revision=pin["revision"]))
        opts.extend(["--launch",json.dumps(label,sort_keys=True)])
        if self.desktop:
            opts.extend(["--channel-origin",self.scope])
        template = choice.get("template")
        if template:
            opts.extend(["--guide", template["name"]+"="+template["sha256"]])
        token = "mm-sources-"+pin["code"] if pin.get("material") else "mm-"+ticket["preview"]
        args=["--send-id",token,*opts,*opening,"--repo",path,
              *(["--template",template["name"]] if template else []),
              *(["--criteria",ticket.get("criteria", choice["criteria"])] if choice.get("criteria") else []),
              *(["--test="+pin["test"]["stamp"]] if "test" in pin else []),
              *(["--base",pin["base"]] if "base" in pin else []),
              "--revision",pin["revision"],"--budget",str(choice["turns"]),
              "--seconds",str(choice["hours"]*3600),"--",question]
        try:
            view=self.open_room(root, p["id"], args)
        except PreparationFailed as error:
            restore(error.describe())
            return
        except (Blocked,OSError,ValueError,subprocess.SubprocessError) as error:
            if getattr(error, "login", ""):
                restore(error.login)
                return
            if getattr(error, "detail", "") == assignment.codex_login():
                restore(assignment.codex_login())
                return
            # A missing CLI response may hide an accepted review. Never resend.
            view=None
            if self.desktop and opening==["new"]:
                try:
                    view=self.call("--confirm-review",*args)
                except (Blocked,OSError,ValueError,subprocess.SubprocessError):
                    pass
            if view is None:
                say(t("Start unconfirmed. Check both assignments and approval in the terminal. Do not resend."))
                return
            self.checked(root,p["id"],approval_stamp)
            self.checked(selection,ticket["origin"],ticket["stamp"])
            self.checked(selection,ticket["trigger"],ticket["trigger_stamp"])
            card=self.channel.get(ticket["preview"])
            expected=self.one("SELECT stamp FROM previews WHERE post=? AND root=? AND consumed=1",
                              ticket["preview"],selection)
            spec=self.projects.get(pin["name"])
            if (signature(self.channel.get(root))!=stamp or signature(card)!=expected
                    or card.get("root_id")!=selection or card.get("user_id")!=self.channel.bot
                    or not spec or projects.take(self,selection,pin,ticket["asked"],"--selected","--hold")):
                raise Blocked("Approval changed while checking the receipt")
        promote = selection if ticket.get("channel") else None
        self.bind(root,view["id"],stamp,bool(parent),promote=promote,spec=self.projects.get(pin["name"]))
        # A selection waits for its question. Otherwise the approval stands for the question before it.
        question = (root,p["id"],approval_stamp) if ticket.get("attach") else (selection,ticket["origin"],ticket["stamp"])
        self.db.execute("INSERT OR REPLACE INTO questions VALUES(?,?,?,?,?)", (p["id"],view["id"],*question))
        if "launch" not in view:
            view=self.call("show",view["id"])
        self.started(p,root,view,2,say)

    def thread(self, root):
        """This channel's name for a thread in the engine."""
        return f"mm:{self.scope}:{root}"

    def quoted(self, root):
        """Whether a quote is selected here: empty, "stale" once the engine ended it, or "active"."""
        refused = self.call("cite", "show", "--thread", self.thread(root)).get("refused")
        # An uncertain preview must never turn a question into a group round.
        return {"none": "", "stale": "stale"}.get(refused, "active")

    def links(self, text):
        return self.call("intent","--",text)["links"]

    def bind(self,root,room,stamp,child,*,promote=None,aside=False,spec=None):
        origin = signature(self.channel.get(promote)) if promote else None
        self.db.execute("BEGIN IMMEDIATE")
        try:
            if aside:
                self.db.execute("INSERT INTO asides VALUES(?)",(room,))
            if spec:
                self.db.execute("INSERT OR REPLACE INTO checkouts VALUES(?,?)",(room,"github_snapshot" not in spec))
            if promote:
                # The selection card becomes the new channel topic. Its first
                # question may also have its own top-level post and thread.
                self.db.execute("DELETE FROM links WHERE root=?", (promote,))
                self.db.execute("INSERT INTO rooms VALUES(?,?,?)",(promote,room,origin))
                if root != promote:
                    self.db.execute("INSERT INTO links VALUES(?,?,?)",(root,promote,stamp))
            elif child:
                self.db.execute("INSERT OR REPLACE INTO review_threads VALUES(?,?)",(root,room))
                self.db.execute("DELETE FROM pending WHERE root=? AND stage='asked'",(root,))
            else:
                self.db.execute("INSERT INTO rooms VALUES(?,?,?)",(root,room,stamp))
            self.db.commit()
        except Exception:
            self.db.rollback()
            raise

    @staticmethod
    def test_status(test):
        if test.get("running"):
            return t("Project test running")
        if test.get("interrupted"):
            return t("Project test incomplete. No automatic restart.")
        if texts.current == "en" and test.get("summary"):
            return addressing.safe(test["summary"])
        if test.get("summary", "").startswith("Project test permission"):
            return t("Project test skipped. Approval changed or withdrawn.")
        if test.get("summary", "").startswith("Project setup"):
            return assignment.setup_failed(test["summary"])
        if test.get("summary", "").startswith("Test could not run"):
            return t("Project test could not start. Check on the host.")
        removed = t(" · Possible secrets removed") if "Possible secrets removed" in test.get("summary", "") else ""
        return t("Project test · ") + (t("passed") if test["passed"] else t("failed")) + removed

    def started(self,p,root,view,count,say):
        if view.get("notice"):
            if view.get("project_test") and len(view["jobs"]) == count:
                self.track(p, root, view["jobs"], "test")
                current = None
            else:
                current = self.accepted(view, count)
            if "Codex sandbox check failed" in view["notice"]:
                warning = t("Assignment saved. ") + assignment.codex_sandbox() + t(" Check status before trying again.")
            elif view["can"]["unrequest"] == "ok":
                warning = t("Start uncertain. Check locally and withdraw with `!glad unrequest`. No automatic restart.")
            else:
                warning = t("Assignment saved. Start uncertain. Check locally. No automatic restart.")
            if not current:
                say(warning)
                return
            view = current
            # The status post changes with the round. This one stays.
            self.notice("start-"+p["id"], root, p["id"], signature(p), warning)
        jobs = view["jobs"][-count:]
        stage = "blind" if view["phase"] == "blind" else "publish"
        self.track(p, root, jobs, stage)
        if view.get("project_test", {}).get("running"):
            say(t("Project test running. Cancel with `!glad pause`, `!glad interrupt` or `!glad stop`."))
            return
        note = self.activity(self.seated(self.launched(view), view), jobs, stage)[0]
        if stage == "blind":
            note += t("\nStay in this thread and reveal with !glad reveal.")
        say(note)

    @staticmethod
    def answering(view, jobs):
        """Whether an answer can still arrive although another turn failed."""
        sessions = {p["seat"] for p in view.get("participants", []) if p.get("session")}
        return any(j["state"] in ("queued", "reserved")
                   or j["state"] == "ready" and j["seat"] in sessions and not j.get("voice") for j in jobs)

    def accepted(self, view, count):
        """The room with a new round of which only some clients started, or None."""
        if view["notice"].startswith("Already received"):
            return None
        ids = [j["job"] for j in view["jobs"][-count:]]
        try:
            current = self.call("show", view["id"])
        except (Blocked, OSError, ValueError, subprocess.SubprocessError):
            return None
        jobs = current["jobs"][-count:]
        if [j["job"] for j in jobs] == ids and (self.answering(current, jobs) or any(j.get("answer") for j in jobs)):
            return current

    def track(self, p, root, jobs, stage):
        # Questions among participants that nobody started gave way to this round.
        self.db.execute("DELETE FROM pending WHERE root=? AND stage='asked'", (root,))
        self.db.execute("INSERT INTO pending VALUES(?,?,?,?,?)",
                        (p["id"], root, signature(p), json.dumps([j["job"] for j in jobs]), stage))

    def busy(self, room, view):
        """The post whose round this bridge still delivers. While participants answer each other
        the engine says whether the room is free. Finished answers still go first."""
        for msg, jobs, stage in self.db.execute(
                "SELECT id,jobs,stage FROM pending JOIN active_threads USING(root) WHERE room=?", (room,)):
            if stage != "asked" or any(j["job"] in json.loads(jobs) and j.get("answer") for j in view["jobs"]):
                return msg

    @staticmethod
    def repeated(view, job):
        """The last turn that took the place of one refused by a usage limit, or the turn itself."""
        turns = {j["job"]: j for j in view["jobs"]}
        while job.get("repeated_by") in turns:
            job = turns[job["repeated_by"]]
        return job

    @staticmethod
    def led_to(view, jobs):
        """Turns that these answers asked other participants for. The engine queues those of the terminal itself."""
        rest = view["jobs"][view["jobs"].index(jobs[-1])+1:]
        # A turn asked again after a usage limit handed its place to the later one.
        rest = [j for j in rest if not j.get("repeated")]
        return [j for j in itertools.takewhile(lambda j: j.get("asked_by"), rest)
                if not j.get("delivery_status") and any(
                    source["seat"] == j["asked_by"] and j["question"].split("\n\nPublished contribution by ",1)[0]
                    in (source.get("answer") or "").replace("\r\n", "\n") for source in jobs)]

    def advance(self, room):
        """The engine says whether the waiting question may go now or was dropped.
        One attempt only. The pinned post is read again before spending turns."""
        view = self.call("show", room)
        if self.busy(room, view):
            return
        turn = self.call("queue", "peek", room)
        if not turn:
            self.db.execute("DELETE FROM queued WHERE room=?", (room,))
            return
        if turn.get("waiting"):
            return
        msg, _, stamp = turn["origin"].partition(":")
        try:
            post = self.channel.get(msg)
            root = post.get("root_id") or msg
            self.checked(root, msg, stamp)
        except InvalidPost:
            post = None
        except (Blocked, OSError, ValueError):
            print("Could not check the waiting question.", file=sys.stderr)
            return
        turn = self.call("queue", "take", room, "--origin", turn["origin"])
        if turn and turn.get("waiting"):
            return
        self.db.execute("DELETE FROM queued WHERE room=?", (room,))
        if not turn or not post:
            return
        try:
            if self.one("SELECT room FROM active_threads WHERE root=?", root) != room:
                reason = t("Follow-up discarded. The thread moved to another room.")
            elif not turn["ready"]:
                reason = t("Follow-up discarded. Round interrupted or incomplete.")
            else:
                self.incoming(post, deferred=True)
                return
            self.update(msg, root, stamp, reason, set())
            self.last.pop(msg, None)
        except (Blocked, OSError, ValueError, subprocess.SubprocessError):
            self.unconfirmed(root, msg, stamp)
            print("Could not continue with the waiting question.", file=sys.stderr)

    def unconfirmed(self, root, msg, stamp):
        """A message was taken, then something failed. Its place in the queue is gone, so say it."""
        self.notice("unconfirmed-"+msg, root, msg, stamp,
                    t("Not confirmed. Check `!glad status` before you send it again."))

    def room_status(self, root, msg, stamp, ids):
        receipt = self.one("SELECT receipt FROM outbox WHERE id=?", "notice-"+msg)
        old = self.db.execute("SELECT msg,stamp,jobs,receipt,completed FROM room_status WHERE root=?", (root,)).fetchone()
        # Reveal publishes the available ones of these turns without creating another status post.
        if old and (old[0] == msg or not receipt and set(json.loads(ids)) & set(json.loads(old[2]))):
            if old[2] != ids:
                # A repeat takes the place of the refused turn.
                self.db.execute("UPDATE room_status SET jobs=? WHERE root=?", (ids, root))
            return old[0], old[1]
        if receipt:
            # Record the new post first. A lost delete response ends the attempt.
            self.db.execute("INSERT OR REPLACE INTO room_status VALUES(?,?,?,?,?,NULL)",
                            (root,msg,stamp,ids,receipt))
            if old and old[4] and old[3] != receipt:
                previous, _, _, post, completed = old
                try:
                    self.checked(root, msg, stamp)
                    self.channel.progress_post(root, msg, receipt)
                    recorded = self.channel.progress_post(root, previous, post)
                    if digest(recorded["message"]) == completed:
                        self.channel.api("/posts/"+post, method="DELETE")
                except (Blocked, OSError, ValueError):
                    print("Previous status kept. Check delete permission.", file=sys.stderr)
        return msg, stamp

    @staticmethod
    def contexts(view, profiles):
        for seat in addressing.SEATS[:len(profiles)]:
            latest = next((j for j in reversed(view["jobs"]) if j["seat"] == seat), {})
            run = latest.get("native") or {}
            context = run.get("context") or {}
            value = "–"
            if context.get("window"):
                if context.get("percent") is not None:
                    value = f"{context['percent']} %"
                value += t(" of {window}", window=context['window'])
            yield seat.upper(), value, run.get("compacted")

    def summary(self, view, choice, jobs, stage):
        materials = dict.fromkeys(self.turn_material(choice,j) for j in jobs)
        remaining = view["remaining"]
        lines = [(t("One turn left") if remaining == 1 else t("{remaining} turns left", remaining=remaining)) + "".join(materials)]
        item = view["round"].get("waiting") or {}
        kind = item.get("kind")
        if stage == "blind":
            lines.append(t("No answer received.") if all(j.get("omission") for j in jobs) else
                         t("Reveal opinions · `!glad reveal`"))
        elif kind == "assignment":
            lines.append({"complete":t("Accept assignment · `!glad work accept`"),
                          "draft":t("Review assignment for approval · `!glad work`")}.get(item["status"],t("Check assignment · `!glad work`")))
        elif kind == "forseti":
            lines.append(t("Forseti decision · `!glad step`"))
        elif kind == "point":
            lines.append(t("Open point · `!glad waiting`"))
        elif kind == "clarify":
            lines.append(t("Forseti question · `!glad clarify Answer`"))
        elif kind == "question":
            lines.append(t("Open question · `!glad next Answer`"))
        limits = [dict(n, seat=addressing.name(j)) for j in jobs for n in j.get("limits", [])]
        for extra in (additions(jobs), addressing.limit_text(limits)):
            if extra:
                lines[0] += " · " + " · ".join(extra.splitlines())
        if stage == "blind":
            return "\n".join(lines)
        context = [f"{seat} {value}" for seat, value, _ in self.contexts(view, choice["pair"]) if value != "–"]
        if context:
            lines.append(t("Context · ") + " · ".join(context))
        return "\n".join(lines)

    def deliver(self, msg, root, stamp, ids, stage, *, ending=False):
        room = self.one("SELECT room FROM active_threads WHERE root=?", root)
        selected = json.loads(ids)
        view = self.call("round", room, *selected)
        # In an expired room without a planned repeat no turn starts, so nobody needs to wait for one.
        expected = view.get("continuation") or (view.get("deadline") or 0) > time.time()
        material = view.get("material") or {}
        if (stage == "asked" and material.get("purpose") in ("review", "topic") and material.get("opening") == "independent"
                and any(j["job"] in selected for j in self.opening(view))):
            # A blind review with a refused opinion. Its repeat completes the review before the owner reveals it.
            again = any(j.get("repeated") for j in view["jobs"] if j["job"] in selected)
            if view["phase"] != "blind" or not (again or expected):
                self.db.execute("DELETE FROM pending WHERE id=?", (msg,))
            elif again:
                opinions = [j["job"] for j in self.opening(view) if not j.get("repeated")]
                self.db.execute("UPDATE pending SET jobs=?,stage='blind' WHERE id=?", (json.dumps(opinions), msg))
            return
        failed = view["round"]["state"] == "failed"
        finished = view["round"]["state"] == "finished"
        # The test belongs to the first round, also when its first opinion was left out.
        opening = view["jobs"][:1] + [j for j in self.opening(view) if not j.get("omission")][:1]
        test = view.get("project_test") if any(j["job"] in selected for j in opening) else None
        # No answer of this round will follow the test.
        asked = stage == "asked"
        test_only = stage == "test" or bool(test and test.get("interrupted") and (view.get("paused") or view["phase"] == "stopped"))

        def check_source():
            try:
                self.checked(root, msg, stamp)
            except InvalidPost:
                if not ending and (failed or finished or test_only or asked):
                    self.last.pop(msg, None)
                    self.db.execute("DELETE FROM pending WHERE id=?", (msg,))
                raise

        unsure = []
        def not_found(key, name):
            """The search came back empty. Tell the owner and let the round go on."""
            unsure.append(key)
            self.notice("lost-"+key, root, msg, stamp, name + " · " + t("Delivery uncertain. No resend without confirmation."))

        if test:
            if test.get("running"):
                return
            key = "test-" + room
            if not self.one("SELECT receipt FROM outbox WHERE id=?", key):
                check_source()
                command = addressing.safe(json.dumps(test["command"], ensure_ascii=False))
                output = "\n".join("> " + addressing.safe(line) for line in test["output"][-2000:].splitlines())
                if test.get("setup"):
                    command += t("\nProject setup · {setup}", setup=addressing.safe(json.dumps(test["setup"], ensure_ascii=False)))
                try:
                    self.send(root, key, self.test_status(test) + " · " + command + "\n" + output)
                except Uncertain:
                    not_found(key, self.test_status(test))
            if test_only:
                if stage != "test":
                    self.update(msg, root, stamp, t("Project test cancelled."), set())
                self.db.execute("DELETE FROM pending WHERE id=?", (msg,))
                self.last.pop(msg, None)
                return
        choice = self.seated(self.launched(view), view)
        jobs = [j for j in view["jobs"] if j["job"] in selected]
        # Clients already at work still answer after another participant failed.
        running = (failed and view["phase"] == "open" and (view.get("deadline") or 0) > time.time()
                   and self.answering(view, jobs))
        public = view["phase"] in ("open", "decided", "superseded")
        if view["phase"] == "stopped":
            # The engine keeps the answers of an unrevealed room to itself.
            public = any(j.get("answer") for j in jobs)
        # The status of the round is complete before participants answer each other.
        status, origin = (msg, stamp) if asked else self.room_status(root, msg, stamp, ids)
        ready = [j for j in jobs if j["state"] == "done" and not j.get("omission")]
        protected = any(j.get("limits") or j.get("additions") or j.get("failure") or j.get("stop_worker")
                        or j.get("login_required") or j.get("tool_issue") for j in jobs)
        if not failed or running:
            for job in jobs:
                if job.get("omission") and (reason := turn_problem(job)):
                    self.notice("missing-"+job["job"], root, msg, stamp, f"{addressing.name(job)} · {reason}")
        if failed and not running and not asked and not ending:
            self.update(status, root, origin, *self.activity(choice, jobs, stage, end=t("cancelled")))
        elif stage == "blind" and not finished:
            self.update(status, root, origin, *self.activity(choice, jobs, stage, view.get("paused")))
            return

        limits = [dict(n, seat=addressing.name(job))
                  for job in jobs for n in job.get("limits", [])]
        if stage != "blind" and (public or not failed):
            if not public or not all(j.get("answer") for j in ready):
                raise Blocked("Unpublished reply")
            for j in ready:
                seat = addressing.name(j)
                label = (j["voice"]["profile"] if j.get("voice") else
                         choice["pair"][addressing.SEATS.index(j["seat"])])
                label = t("Session") if label == t("Session disconnected") else label
                body = steps.published(self, room, j) or addressing.safe(j["answer"]) + self.forseti_note(room, j)
                for point in view.get("points", []):
                    if point.get("source") == j["job"] and point.get("place_note"):
                        body += t(
                            "\n\nP{number} · Paragraph {paragraph} · ",
                            number=point['number'], paragraph=point['paragraph'],
                        ) + addressing.safe(place_note(point["place_note"]))
                for link in j.get("point_questions", []):
                    part = t("Paragraph {paragraph}", paragraph=link['paragraph']) if link.get("paragraph") else t("full answer")
                    body += f"\nP{link['number']} · {part}"
                prefix = f"{msg}-{j['job']}"
                body += addressing.details(j, notes=not self.older(prefix))
                if j.get("tool_issue"):
                    body = tool_warning() + "\n\n" + body
                index = view["jobs"].index(j)+1
                role = " · "+addressing.safe(j["role"]) if j.get("role") else ""
                checkout = self.turn_material(choice, j)
                head = t(
                    "**{seat}**{role} · `{label}`{checkout} · Answer {index}\n\n",
                    seat=seat, role=role, label=label, checkout=checkout, index=index,
                )
                if asked and j.get("asked_by"):
                    head = ""
                    body = t(
                        "**{asker} asked {seat}** · Answer {index} · {question}\n\n**{seat}**{material}\n"
                        "{answer}",
                        asker=j["asked_by"].upper(), index=index, seat=seat, material=checkout, answer=body,
                        question=addressing.safe(j.get("display_question") or j["question"]),
                    )
                first = addressing.limit_text(j["limits"]) + "\n" if j.get("limits") else ""
                # Keep the last receipt only after every part has arrived.
                if self.one("SELECT receipt FROM outbox WHERE id=?", "complete-"+prefix):
                    continue
                key = ""
                for key, part in self.kept(prefix, msg, self.parts(prefix, body, head=head, first=first)):
                    if self.one("SELECT receipt FROM outbox WHERE id=?", key):
                        continue
                    check_source()
                    try:
                        try:
                            self.publish_answer(root, room, j["job"], key, part)
                        except Uncertain:
                            # Old first posts omitted limits when the status already showed them.
                            # The recorded intent only allows recovery of an exact match.
                            if not first or key != prefix+"-0":
                                raise
                            self.send(root, key, head + part.removeprefix(head + first))
                    except Uncertain:
                        not_found(key, seat)
                        break
                else:
                    if key.startswith("parts-"):
                        self.db.execute("INSERT OR IGNORE INTO outbox SELECT ?,receipt FROM outbox WHERE id=?",
                                        ("complete-"+prefix, key))
        if ending:
            # The stop or interrupt command closes the round and posts its status.
            return
        # What these answers asked other participants for follows under the same message.
        follow = self.led_to(view, jobs) if stage != "blind" else []
        # A repeat that already exists comes first. It may have answered while the bridge was away.
        moved = [new for j in jobs if stage != "blind" and j.get("repeated")
                 and ((new := self.repeated(view, j)).get("answer") or view["phase"] == "open")]
        limited = [j for j in jobs if j.get("failure") == "usage_limit"] if stage != "blind" and expected else []
        if (asked or limited or moved) and view["phase"] == "open":
            # A failed start or an uncertain turn can still receive an answer. So can a question that
            # the engine asks once more after a usage limit, whoever scheduled it.
            follow = [j for j in jobs if j["state"] not in ("done", "cancelled", *(() if expected else ("ready", "waiting")))] + [
                j for j in limited if not j.get("repeated")] + follow
            again = [self.repeated(view, j) for j in view["jobs"] if j.get("repeated")]
            for j in jobs:
                if j["state"] == "ready" and j in again and "Could not start" in (view.get("continuation_reason") or ""):
                    self.notice("dropped-"+j["job"], root, msg, stamp, f"{addressing.name(j)} · {continuation(view)} "
                                + t("Start this turn in the terminal, or skip it with `!glad interrupt` and then `!glad resume`."))
        follow = [j["job"] for j in view["jobs"] if j in follow + moved]
        if asked and not finished and (running or not failed):
            self.db.execute("UPDATE pending SET jobs=? WHERE id=?", (json.dumps(follow), msg))
            return
        if running or not failed and not finished:
            live = any((j.get("progress") or {}).get("partial") for j in jobs)
            self.update(status, root, origin, *self.activity(choice, jobs, stage, view.get("paused"), live=True), live=live)
            return
        if failed and view["phase"] == "blind" and expected:
            follow = [j["job"] for j in jobs if j.get("failure") == "usage_limit"]
        note = None
        if failed and any(not asked or not j.get("asked_by") or j["state"] == "uncertain" for j in jobs):
            note = {"start_unknown": t("Delivery uncertain. Check locally. Withdraw with `!glad unrequest`. No automatic restart."),
                    "not_sent": t("Withdraw with `!glad unrequest`. No automatic restart."),
                    "withdrawn": t("One-off request withdrawn. No automatic restart.")}.get(
                view["round"]["reason"], t("Round incomplete. Check locally. No automatic restart."))
            problems = []
            for job in jobs:
                if job.get("omission") and self.one(
                        "SELECT 1 FROM outbox WHERE id=?1 UNION SELECT 1 FROM notices WHERE id=?1", "missing-"+job["job"]):
                    continue  # already told on its own
                reason = {"sandbox": assignment.codex_sandbox(),
                          "too_large": t("The client output was too large."),
                          "empty": t("The client returned an empty answer."),
                          "timeout": t("The client stopped responding.")}.get(job.get("failure"))
                if not reason and job.get("login_required"):
                    reason = t("The client needs a new login.")
                if job.get("not_sent") or job.get("omission"):
                    reason = turn_problem(job)
                elif job["state"] == "uncertain" and not job.get("voice"):
                    reason = " ".join(filter(None, (reason, turn_problem(job))))
                if reason:
                    problems.append(f"{addressing.name(job)} · {reason}")
            if problems:
                if view["round"]["reason"] == "incomplete":
                    note = t("Check locally. No automatic restart.")
                note = "\n".join(problems + [note])
            if limits:
                note = addressing.limit_text(limits) + "\n" + note
            # Told once per turn. A question asked again after a usage limit is a new one.
            key = "failed-"+next((j["job"] for j in jobs if j["state"] == "uncertain" or j.get("omission")), selected[0])
        elif stage == "blind" and public and view["phase"] != "open":
            # Revealed and decided at the terminal. The thread only shows answers revealed in chat.
            self.update(status, root, origin, refused()["closed"], set())
        elif stage == "blind":
            visible = self.update(status, root, origin, self.summary(view, choice, jobs, stage), set())
            fallback = addressing.limit_text(limits) + "\n" if limits and not visible else ""
            key = "ready-"+msg
            note = self.call_owner(fallback + (
                          t("Review ended without an answer. `!glad reveal` opens the conversation.")
                          if all(j.get("omission") for j in jobs) else
                          t("Review complete. Reveal together with `!glad reveal`."))
                      + (t(" Return to the conversation with !glad back.") if self.one("SELECT room FROM review_threads WHERE root=?",root) else ""))
        if finished and stage != "blind":
            if view.get("criterion_table") and any(j["job"] in selected for j in self.opening(view)):
                table = addressing.criterion_table(view["criterion_table"])
                for key, part in self.parts("criteria-"+msg, table):
                    check_source()
                    try:
                        self.send(root, key, part)
                    except Uncertain:
                        not_found(key, t("Criterion verdicts"))
                        break
        if finished and stage == "publish":
            body = self.summary(view, choice, jobs, stage)
            if self.update(status, root, origin, body, set()) and not protected and not unsure:
                # All chunks have receipts. Only this exact finished status can be removed.
                self.db.execute("UPDATE room_status SET completed=? WHERE root=? AND msg=?", (digest(body),root,status))
        self.last.pop(status, None)
        # A missing notice receipt must never keep a finished round busy.
        with self.db:
            self.db.execute("BEGIN IMMEDIATE")
            if note:
                self.notice(key, root, msg, stamp, note)
            if follow:
                self.db.execute("UPDATE pending SET jobs=?,stage='asked' WHERE id=?", (json.dumps(follow), msg))
            else:
                self.db.execute("DELETE FROM pending WHERE id=?", (msg,))

    def board(self, msg=None, *, off=False):
        saved = self.db.execute("SELECT post,checked FROM board WHERE scope=?", (self.scope,)).fetchone()
        if not msg and (not saved or now()-saved[1] < 60000):
            return
        self.channel.check()
        old = None
        if saved:
            try:
                old = self.channel.get(saved[0])
                if old["user_id"] != self.channel.bot:
                    old = None
            except InvalidPost:
                pass  # Deleting the post ends the overview.
            if old:
                self.db.execute("UPDATE board SET checked=? WHERE scope=?", (now(), self.scope))
            else:
                self.db.execute("DELETE FROM board WHERE scope=?", (self.scope,))
                if not msg:
                    return

        def patch(text):
            self.channel.api(f"/posts/{old['id']}/patch", {"message":text}, method="PUT")

        if off:
            if old:
                patch(t("Overview ended."))
            else:
                self.send(msg, "notice-"+msg, t("No active overview."))
            self.db.execute("DELETE FROM board WHERE scope=?", (self.scope,))
            return
        body = self.board_text()
        if not msg:
            if old["message"] != body:
                patch(body)
            return
        if old:
            patch(t("The overview moved further down the channel."))
        post = self.channel.start_thread(body, "board-"+msg)
        self.db.execute("INSERT OR REPLACE INTO board VALUES(?,?,?)", (self.scope, post, now()))

    def assignment_thread(self, room):
        row = self.db.execute("""SELECT root,stamp,ticket FROM work_threads
            JOIN active_threads USING(room,root) WHERE room=?""", (room,)).fetchone()
        if row and self.call("work", room, "status").get("plan", {}).get("ticket") == row[2]:
            try:
                self.checked(row[0], row[0], row[1])
            except InvalidPost:
                return None  # The room's own thread still shows the assignment.
            return row[:2]

    def board_text(self):
        roots = {room:(root,stamp) for room,root,stamp in self.db.execute(f"SELECT room,root,stamp FROM ({ROOM_THREADS})")}
        args = ["--scope",self.scope] if self.desktop else []
        data = self.call("board", *args, *roots)
        links = {}
        lines = [t("**Overview** · You can pin this post.")]
        for group, title in (("waiting",t("Waiting for you")), ("running",t("Running")), ("finished",t("Recently completed"))):
            entries = []
            for item in data[group]:
                root, stamp = roots[item["id"]]
                if item["kind"] in ("assignment", "complete", "accepted"):
                    work = self.assignment_thread(item["id"])
                    if work:
                        root, stamp = work
                        links[root] = self.channel.permalink(root)
                if root not in links:
                    try:
                        self.checked(root, root, stamp)
                        links[root] = self.channel.permalink(root)
                    except InvalidPost:
                        links[root] = None
                if not links[root]:
                    continue
                kind = item["kind"]
                if group == "running":
                    role = {"writer":t("Implementation"),"reviewer":t("Review")}.get(item.get("role"), t("Assignment") if kind=="assignment" else t("Round"))
                    start = time.strftime(t("%Y-%m-%d %H:%M"),time.localtime(item["since"]))
                    step = addressing.step_text(item, False) if item.get("steps") else t("0 steps")
                    action = t("{role} since {start} · {step} · wait", role=role, start=start, step=step)
                elif group == "finished":
                    action = {"blind":t("reveal"),"complete":t("accept"),"accepted":t("Check adoption"),
                              "decided":t("Read decision")}.get(kind,t("Read answers"))
                else:
                    action = {"point":t("Decide P{number}", number=item.get('number')), "decision":t("Check decision"),
                              "reveal":t("reveal"), "forseti":t("Answer step"),
                              "assignment":t("Check assignment · ")+order_labels().get(item.get("status"),"")}[kind]
                    if item.get("due"):
                        action = t("due · ") + action
                question = addressing.safe(item["question"]).replace("[","(").replace("]",")").replace("\\","/")
                entries.append(f"- [{question}]({links[root]}) · {action}")
            if entries:
                lines += ["", f"**{title}**", *entries]
        if data["more"]:
            lines.append(t("and {more} more, see !glad inbox", more=data['more']))
        if len(lines)==1:
            lines.append(t("Nothing pending."))
        return "\n".join(lines)

    def pending_threads(self,page):
        # Only consult rooms with a live channel binding. Ordinary channel
        # follow-ups are aliases and must not multiply a room's entries.
        bound = [row[0] for row in self.db.execute("SELECT DISTINCT room FROM active_threads")]
        due = [room for i in range(0,len(bound),100) for room in self.call("due-rooms", *bound[i:i+100])]
        roots = self.db.execute(f"""
            SELECT a.root,a.room,a.stamp FROM ({ROOM_THREADS}) a
            JOIN rooms i ON i.root=a.topic
            ORDER BY a.room IN (SELECT value FROM json_each(?)) DESC,i.rowid DESC,a.root LIMIT 9 OFFSET ?
        """,(json.dumps(due),(page-1)*8)).fetchall()
        lines = []
        skipped = 0
        for root,room,stamp in roots[:8]:
            try:
                self.checked(root,root,stamp)
                if self.desktop and self.call("show",room).get("mattermost") != self.scope:
                    raise Blocked("Wrong audience")
                every = self.call("waiting",room)["items"]
                # Points returned to the operator or implementer wait on them; the
                # thread stays listed so they can be found when one person holds every role.
                items = [i for i in every if i.get("with","me")=="me"]
                elsewhere = len(every)-len(items)
                if not every:
                    continue
                work = self.assignment_thread(room) if any(i.get("kind") == "assignment" for i in items) else None
                if work and all(i.get("kind") == "assignment" for i in every):
                    root, stamp = work
                link = self.channel.permalink(root)
                work_link = self.channel.permalink(work[0]) if work and work[0] != root else None
                posted = self.channel.get(root)
                if signature(posted) != stamp:
                    raise Blocked("Changed thread")
                when = time.strftime(t("%Y-%m-%d %H:%M %Z"),time.localtime(posted["create_at"]/1000))
            except (Blocked,OSError,ValueError) as error:
                # Nothing is missing when the owner deleted the room. Its thread stays.
                skipped += "room was deleted" not in getattr(error, "detail", "")
                continue
            # Owner decision 18.12.: the overview shows the occasion (question) of each point.
            # Claim, evidence and reasons stay in the thread.
            points = []
            # Own points first; returned ones follow, marked, with their occasion too.
            ordered = items + [i for i in every if i.get("with","me")!="me"]
            ordered.sort(key=lambda i: not i.get("due"))
            for item in ordered[:8]:
                if item.get("kind") == "decision":
                    points.append(t("  Decision") + revisit_label(item) + t(" · `!glad continue Question` · `!glad revisit Date` or `!glad revisit none`"))
                    continue
                age = since(item.get("age",0))
                if item.get("kind") == "reveal":
                    points.append(t("  Review complete · {age} · `!glad reveal`", age=age))
                    continue
                if item.get("kind") == "assignment":
                    points.append(t(
                        "  Assignment · {status} · {age}",
                        status=order_labels().get(item['status'],item['status']), age=age,
                    ) + (f" · [`!glad work`]({work_link})" if work_link else ""))
                    continue
                if item.get("kind") == "forseti":
                    points.append(f"  Forseti · {age} · " + addressing.safe(item["question"][:160]))
                    continue
                ref = f"P{item['number']}"
                if item.get("with","me") != "me":
                    ref += " [" + {"operator":t("Operations"),"implementer":t("Implementation")}.get(item["with"],t("elsewhere")) + "]"
                if item["version"] != 1:
                    ref += f"v{item['version']}"
                if item["status"] == "deferred":
                    ref += t(" deferred") + revisit_label(item)
                if not item["ready"]:
                    ref += t(" (waiting)")
                question = point_question(item).replace("\n", " ")[:160]
                points.append(f"  {ref}" + (f" · {question}" if question else "") + f" · {age}")
            if len(ordered)>8:
                points.append(t("  +{count} more", count=len(ordered)-8))
            title = " ".join(every[0].get("room", "").split())
            if len(title) > 60:
                title = title[:59] + "…"
            title = re.sub(r"([\\`*_{}\[\]()<>#+!|~])", r"\\\1", title)
            title = addressing.safe(title)
            lines.append(f"[{title or 'Thread'} · {when}]({link})"
                         + (t(" · {elsewhere} with operations or implementation", elsewhere=elsewhere) if elsewhere else "")
                         + "".join("\n" + p for p in points))
        if not lines:
            lines.append(t("No open points in the threads checked on this page."))
        if skipped:
            lines.append(t("Unverified threads: {skipped}. Overview incomplete.", skipped=skipped))
        if len(roots)>8:
            lines.append(t("Older threads: !glad inbox {page}", page=page+1))
        elif page>1:
            lines.append(t("Back with !glad inbox"))
        return (t("**Waiting for me · Page {page}**\n", page=page) + "\n".join(lines)
                + t(
                    "\nIn each thread use !glad waiting for options and consequences, !glad why for evidence,"
                    " then !glad confirm, !glad reject, !glad defer or !glad fixed."
                ))

    def ask_points(self, post, root, view, text, say):
        match = re.fullmatch(r"(?i)(?:([a-h])\s+)?(p[1-9]\d*(?:\s+p[1-9]\d*)*)(?:\s*\|\s*(.*?))?(?:\s+(?:now|jetzt) ([0-9a-f]{10}))?", text, re.S)
        if not match:
            say(t("Try !glad ask P1 P3 | What evidence is there?"))
            return
        seat, numbers, question, code = match.groups()
        seat = (seat or "a").lower()
        msg = post["id"]
        chosen = set(numbers.upper().split())
        for point in view.get("points", []):
            if f"P{point['number']}" in chosen:
                for source in (point, point.get("against") or {}):
                    if source and not any(j["job"] == source.get("source") and addressing.published(self, j) for j in view["jobs"]):
                        say(t("Select only claims already posted in the thread."))
                        return
        args = ["check",view["id"],",".join(numbers.upper().split()),seat,"--after",view["jobs"][-1]["job"]]
        self.checked(root,msg,signature(post))
        if code:
            try:
                sent = self.call("--send-id","mm-"+msg,"--room-profiles",*args,"--approve",code,"--",question or "")
            except Blocked:
                say(t("Approval or start unconfirmed. Check !glad status and preview again if needed."))
                return
            self.started(post,root,sent,1,say)
            return
        try:
            preview = self.call(*args,"--",question or "")
        except Blocked:
            say(t("Choose an occupied seat and up to five distinct open points. Check !glad waiting."))
            return
        profile = self.seated(self.launched(view),view)["pair"][addressing.SEATS.index(seat)]
        lines = [t(
            "**One answer from {seat} · {profile}** · Claims only, no Git working copy.",
            seat=seat.upper(), profile=profile,
        ),
                 addressing.secret_notice(preview)]
        for item in preview["points"]:
            lines.append(f"P{item['number']} · {item['question']}\n{item['excerpt']}")
            if item.get("opposing"):
                lines.append(t("Opposing view: ")+item["opposing"])
        lines.append(t(
            "Points stay open. To approve within ten minutes repeat the command with now {approve} at the "
            "end.",
            approve=preview['approve'],
        ))
        for key, part in self.parts("ask-"+msg, addressing.safe("\n\n".join(lines))):
            self.checked(root,msg,signature(post))
            self.send(root,key,part)

    def point_guard(self,root,room,point):
        guard = self.one(
            "SELECT guard FROM shown_points WHERE root=? AND room=? AND num=? AND version=?",
            root, room, int(point[1]), int(point[2] or 1))
        if not guard:
            raise Blocked("No matching displayed point")
        return guard

    def recheck(self, p, root, msg, room, profiles, text, busy, say):
        """Check one claim again after a changed question, criterion or material.
        Preview first; an unchanged claim starts no model."""
        m = re.fullmatch(r"[pP]([1-9]\d{0,5})\s+(?:((?:(?:fresh|frisch) )?[a-hA-H])\s+)?(question|frage|criterion|kriterium|material|commit)\s+(.+?)(?:\s+(?:now|jetzt)\s+([0-9a-f]{10}))?",
                         text.strip(), re.S)
        if not m:
            say(t(
                "Try `!glad recheck P2 criterion Windows`. Also use `question`, `material` or `commit SHA` "
                "in a project conversation. `P2 B` asks seat B. `P2 fresh B` asks a fresh client with B's "
                "profile."
            ))
            return
        number, target, field, value, code = m.groups()
        if texts.current != "de":
            field = {"frage": "question", "kriterium": "criterion"}.get(field, field)
            if target:
                target = target.replace("frisch ", "fresh ")
        value = value.strip()
        if field == "commit":
            # Only the released project of this conversation, at a commit it holds.
            name = (self.call("show",room)["launch"].get("project") or {}).get("name")
            if not sources.refresh(self) and name not in self.room_projects:
                say(t("Cannot check the enabled sources. Nothing started. Send the command again."))
                return
            project = self.projects.get(name)
            if name and not project:
                say(t("Project list changed. Check !glad repos."))
                return
            if not project or not re.fullmatch(r"[0-9a-f]{7,64}", value):
                say(t("Use a hexadecimal SHA in a project review, such as `!glad recheck P2 commit 1a2b3c4`."))
                return
            cmd = ["recheck", room, number, "--repo", project["path"], "--revision", value]
        else:
            flag = {"question": "--question", "criterion": "--criterion", "frage": "--question", "kriterium": "--criterion", "material": "--material"}[field]
            cmd = ["recheck", room, number, f"{flag}={value}"]
        if target:
            seat = target[-1].lower()
            index = addressing.SEATS.index(seat)
            if index >= len(profiles):
                say(t("No such seat here."))
                return
            cmd += ["--independent", "--client", profiles[index]] if target.startswith(("fresh ", "frisch ")) else ["--seat", seat]
        try:
            preview = self.call(*cmd)
            if "--client" in cmd:
                profile = cmd[-1]
            elif preview["turns"]:
                profile = profiles[addressing.SEATS.index(preview["reviewer"])]
                cmd += ["--client", profile]
                preview = self.call(*cmd)
        except Blocked as error:
            if "Choose who checks" in (getattr(error, "detail", "") or ""):
                say(t(
                    "Who should check P{number}? `!glad recheck P{number} B {field} …` asks seat B. "
                    "`P{number} fresh B` asks a fresh client with B's profile.",
                    number=number, field=field,
                ))
                return
            say(addressing.safe(t("No recheck: ") + (getattr(error, "detail", "") or t("Check the point and conversation status."))[:300]))
            return
        if not preview["turns"]:
            say(t("P{number} · Question, criterion and material unchanged. No model started.", number=number))
            return
        reviewer = t("a fresh client") if preview.get("independent") else preview["reviewer"].upper()
        if code != preview["approve"][:10]:
            labels = {"question": t("Question"), "criterion": t("Criterion"), "material": "Material", "commit": "Commit"}
            lines = [addressing.secret_notice(preview) + t(
                "**Recheck P{number}?** Claim: {claim}",
                number=number, claim=(preview.get('excerpt') or '')[:300],
            )]
            if preview.get("repeat_turn"):
                lines.append(t("Nothing has changed since answer {repeat_turn}.", repeat_turn=preview['repeat_turn']))
            if preview.get("against"):
                lines.append(t("Opposing view: ")+preview["against"]["excerpt"][:300])
            if preview["proposed"].get("commit") and "commit" not in preview["changed"]:
                lines.append("Commit · " + preview["proposed"]["commit"])
            lines.append(t("Fresh client · {profile}", profile=profile))
            lines += [f"- {labels[k]}: {preview['previous'].get(k) or '—'} → {preview['proposed'].get(k) or '—'}"
                      for k in preview["changed"]]
            lines.append(t(
                "Only {reviewer} checks · {turns} new turn · {remaining} left. Previous verdict "
                "v{previous_version} ({previous_status}) stays in the history.",
                reviewer=reviewer, turns=preview['turns'], remaining=preview['remaining'],
                previous_version=preview['previous_version'], previous_status=preview['previous_status'],
            ))
            if code:
                lines.append(t("State changed since preview."))
            who = target + " " if target else ""
            if preview.get("secrets", {}).get("count"):
                lines.append(t("Repeat the command with ` now {approve}` at the end to send.", approve=preview['approve'][:10]))
            else:
                lines.append(t(
                    "Send with `!glad recheck P{number} {who}{field} {value} now {approve}`.",
                    number=number, who=who, field=field, value=value, approve=preview['approve'][:10],
                ))
            say(addressing.safe("\n".join(lines)))
            return
        if busy:
            say(t("Round in progress. Resend afterwards."))
            return
        self.checked(root, msg, signature(p))
        try:
            if preview.get("repeat_turn"):
                cmd.append("--again")
            args = ["--send-id", "mm-" + msg, *cmd, "--approve", preview["approve"]]
            sent = self.open_room(root, msg, args) if field == "commit" else self.call(*args)
        except (OSError, ValueError, subprocess.SubprocessError):
            say(t("Start unconfirmed. Check `!glad status` before trying again."))
            return
        except PreparationFailed as error:
            say(error.describe())
            return
        except Blocked as error:
            say(addressing.safe(t("Not started: ") + (getattr(error, "detail", "") or t("check locally."))[:300]))
            return
        self.started(p, root, sent, 1, say)

    def follow(self, p, root, msg, view, op, text, busy, say):
        """`!glad adopt` starts the conversation Forseti planned, `!glad clarify` answers
        its one question. The engine holds thought, plan and recipients."""
        if op == "clarify" and (not text.strip() or len(text.encode()) > 8192):
            say(t("Missing answer. Try `!glad clarify For the test environment`."))
            return
        if busy:
            # Finished in the engine, but the thread has not shown the plan yet.
            say(t("Forseti is still answering. Then retry `!glad {op}`.", op=op))
            return
        names = [n.strip() for n in text.split("|")] if text.strip() else []
        self.checked(root, msg, signature(p))
        args = ["--send-id", "mm-" + msg, *(["--channel-origin", self.scope] if self.desktop else [])]
        args += (["follow-plan", view["id"], "--", *names] if op == "adopt" else
                 ["answer-forseti", view["id"], "--", text.strip()])
        try:
            opened = self.call(*args)
        except Blocked as error:
            say(addressing.safe(t("Cannot start: ") + (getattr(error, "detail", "") or t("check locally."))[:300]))
            return
        why = opened.get("refused")
        if why:
            say(addressing.safe({
                "no_advice": t(
                    "Use the Forseti thread with known recipients. Start a new message with `!glad advice A "
                    "Goal | Question`. Nothing started."
                ),
                "busy": t("Forseti is still answering. Then retry `!glad {op}`.", op=op),
                "clarify": t("Forseti asks first: ") + opened.get("question","") + t("\nReply with `!glad clarify Answer` or choose roles with `!glad adopt Role | Role`."),
                "no_question": t(
                    "No open question here. Use `!glad adopt` for a plan or `!glad adopt Role | Role` for "
                    "your own roles."
                ),
                "roles": t("No usable proposal. Choose roles with `!glad adopt Role | Role`, for example ") + ", ".join(opened.get("known",[])) + t(". Without Forseti use `!glad chat Question`."),
                "followed": t(
                    "{roles} already adopted here. Find the conversation in the history (gladsheim list). "
                    "Change roles with `!glad adopt Role | Role`.",
                    roles=' / '.join(opened.get('roles',[])),
                ),
            }[why]))
            return
        self.bind(root, opened["id"], signature(p), True, aside=op == "clarify")
        self.started(p, root, opened, len(opened["launch"]["pair"]), say)

    def forseti_note(self, room, job):
        """What the owner can do with Forseti's reply. The engine reads it; nothing here sends or decides."""
        if job.get("forseti") == "opening":
            kind = self.call("forseti", room)["kind"]
            return "\n\n" + dict(
                plan=t("Plan only. Nothing started. Use `!glad adopt` or choose roles with `!glad adopt Role | Role`."),
                clarify=t("Question. Send only your answer with `!glad clarify Answer`.")).get(
                kind, t(
                    "No usable plan. Choose roles with `!glad adopt Role | Role` or skip Forseti with `!glad"
                    " chat Question`."
                ))
        if job.get("forseti") == "moderation":
            read = self.call("forseti", room, "--job", job["job"])
            kind = read.get("next", {}).get("kind")
            return "\n\n" + dict(
                question=t("Suggested next round. Nothing sent. Use `!glad next` with the question to proceed."),
                proposal=t("Draft decision. Nothing decided. You decide with `!glad decide Decision | Evidence`.")).get(
                kind, t("Summary unusable. Nothing sent or decided. Continue with `!glad next Question`."))
        return ""

    def guide_step(self, room, view, profiles, text, say):
        """A checked guide from the host: show the path with reasons and consequences,
        let the owner settle ties, then send only the next open question."""
        m = re.fullmatch(r"(.+?)((?:\s+\d{1,2}=\d{1,2})*)(?:\s+(?:now|jetzt)\s+([0-9a-f]{10}))?", text.strip())
        if not m:
            say(t("Try `!glad guide NAME`. Break a tie with `!glad guide NAME 2=3`."))
            return None
        name, picks, code = m[1], m[2].split(), m[3]
        if any(":" not in pr for pr in profiles):
            # A running session starts no client. Any profile only fills its place, as in the engine.
            stand_in = next((pr for pr in profiles if ":" in pr), None) or self.defaults(seats="a")["pair"][0]
            held = {p["seat"] for p in view["participants"] if p.get("session")}
            profiles = [stand_in if ":" not in pr and seat in held else pr
                        for seat, pr in zip(addressing.SEATS, profiles)]
        try:
            plan = self.call("rounds", room, "--template", name,
                             *[a for c in picks for a in ("--choose", c)],
                             *[a for pr in profiles for a in ("--participant", pr)])
        except Blocked as error:
            say(addressing.safe(t("Guide unavailable now: ") + (getattr(error, "detail", "") or t("Check guide and round status."))[:300]
                                + t("\nNothing sent.")))
            return None
        again = f"!glad guide {name}" + "".join(" " + c for c in picks)
        if "choices" in plan:
            lines = [f"**Q{plan['step']} · {plan['question']}**",
                     t("Several paths have equal priority. Choose one:")]
            lines += [t(
                "- `{step}={next}` · Reason: {reason} · Consequence: {consequence}",
                step=plan['step'], next=c['next'], reason=c['reason'], consequence=c['consequence'],
            ) for c in plan["choices"]]
            lines.append(t("Choose with `{again} {step}=TARGET`. Nothing sent.", again=again, step=plan['step']))
            say(addressing.secret_notice(plan) + addressing.safe("\n".join(lines)))
            return None
        if plan.get("status") == "already discussed":
            say(t("All guide questions already discussed. Nothing sent."))
            return None
        if code != plan["approve"][:10]:
            lines = [t("**Guide {name}** · up to {limit}", name=name,
                       limit=t("1 turn") if plan["max_turns"] == 1 else t("{turns} turns", turns=plan["max_turns"]))]
            for step in plan["shown"]["path"]:
                c = step["choice"]
                lines.append(t(
                    "- Q{step} · Reason: {reason} · Consequence: {consequence}",
                    step=step['step'], reason=c['reason'], consequence=c['consequence'],
                )
                             + (t(" · already discussed, skipping") if step["already_discussed"] else ""))
            lines.append(t("Next question: {questions}", questions=plan['shown']['questions'][0]))
            if code:
                lines.append(t("Path or conversation changed since preview."))
            lines.append(t(
                "Send with `{again} now {approve}`. Then use `{again}` again for the next question.",
                again=again, approve=plan['approve'][:10],
            ))
            say(addressing.secret_notice(plan) + addressing.safe("\n".join(lines)))
            return None
        return plan["questions"][0], plan["guard"], f"{name}={plan['guide_sha256']}"

    def point_card(self,root,room,msg,stamp,*,stale=False,reason="",prefix=""):
        waiting = self.call("waiting",room)
        items = waiting["items"]
        coverage = "\n".join(t("Answer {turn} · ", turn=item['turn']) + addressing.safe(addressing.coverage_text(item))
                             for item in waiting.get("coverage", []))
        for key, part in self.parts(f"coverage-{msg}", coverage):
            self.checked(root,msg,stamp)
            self.send(root, key, part)
        self.db.execute("DELETE FROM shown_points WHERE root=? AND room=?", (root,room))
        note = (t("Nothing recorded: ") + addressing.safe(reason[:300]) + "\n" if reason else
                t("Nothing recorded. Check current status.\n") if stale else prefix)
        if not items:
            self.checked(root,msg,stamp)
            self.send(root,"points-"+msg,note+t("No open points in this conversation."))
            return
        if items[0].get("kind") == "reveal":
            self.checked(root,msg,stamp)
            self.send(root, "points-"+msg, note + t("Review complete · ")
                      + since(items[0]["age"]) + t(" · Reveal together with `!glad reveal`."))
            return
        if any(item.get("number") for item in items):
            note += (t(
                "Check evidence with !glad why. Use !glad confirm (claim holds, close point), !glad reject "
                "(reject claim, close point), !glad defer (keep open with a reason for later) or !glad fixed"
                " (fixed in a newer commit)."
            ))
        labels = {"criterion":t("Criterion"),"material":"Material","question":t("Question"),"commit":t("Git revision")}
        for start in range(0,len(items),16):
            rows = items[start:start+16]
            lines = [note] if note else []
            shown = []
            for item in rows:
                if item.get("kind") == "decision":
                    lines.append(t("Decision") + revisit_label(item) + t(" · `!glad why` · `!glad continue Question` · `!glad revisit Date` or `!glad revisit none`"))
                    continue
                age = since(item.get("age",0))
                if item.get("kind") == "assignment":
                    step = assignment.next_step({"state":"complete"}) if item["status"]=="complete" else "`!glad work`"
                    lines.append(t(
                        "Assignment · {status} · {age} · {step}",
                        status=order_labels().get(item['status'],item['status']), age=age, step=step,
                    ))
                    continue
                if item.get("kind") == "forseti":
                    lines.append(f"Forseti · {age} · `!glad step` · " + addressing.safe(item["question"][:200]))
                    continue
                n,v = item["number"],item["version"]
                ref = f"P{n}" if v == 1 else f"P{n}v{v}"
                state = t("deferred") if item["status"]=="deferred" else t("open")
                changed = ", ".join(labels.get(x,t("Basis")) for x in item.get("changes",[]))
                line = f"{ref} · {state} · {age}" + revisit_label(item)
                if item.get("place_note"):
                    line += " · " + addressing.safe(place_note(item["place_note"]))
                if item.get("withdrawn"):
                    line += t(" · review withdrawn")
                if item.get("question"):
                    line += " · " + point_question(item)[:200]
                if item.get("with","me") != "me":
                    line += t(" · with ") + (t("Operations") if item["with"]=="operator" else t("Implementation"))
                if changed:
                    line += t(" · changed: ")+changed
                if item["ready"]:
                    shown.append((root,room,n,v,item["guard"]))
                    if len(shown)==1:
                        lines.append(t("Try !glad defer {ref} | Reason", ref=ref))
                else:
                    line += t(" · not ready for a decision")
                lines.append(line)
            for key, part in self.parts(f"points-{msg}-{start}", "\n".join(lines)):
                self.checked(root,msg,stamp)
                self.send(root, key, part)
            self.db.executemany("INSERT INTO shown_points VALUES(?,?,?,?,?)",shown)

    def change_group(self, p, root, room, text, say):
        match = re.fullmatch(r"(.+?)(?: (?:now|jetzt) ([0-9a-f]{10}))?", text)
        if not match:
            say(t("Choose a group from `!glad groups` with `!glad change-group NAME`."))
            return
        name, code = match.groups()
        args = ["--send-id", "mm-"+p["id"], *(["--channel-origin", self.scope] if self.desktop else []),
                "change-group", room, "--thread", self.thread(root)]
        if code:
            args += ["--approve", code]
        self.checked(root, p["id"], signature(p))
        try:
            result = self.call(*args, "--", name)
        except PreparationFailed as error:
            say(error.describe())
            return
        except (Blocked, OSError, ValueError, subprocess.SubprocessError):
            say(t("Group change unconfirmed. Check `!glad status` and choose a group with `!glad groups`."))
            return
        if code:
            self.bind(root, result["id"], signature(p), True)
            self.started(p, root, result, len(result["launch"]["pair"]), say)
            return
        group = result["group"]
        people = ", ".join(f"{role} ({group['profiles'][seat]})"
                           for seat, role in zip(addressing.SEATS, addressing.names(group)))
        body, refusal = sources.shown(
            addressing.secret_notice(result) + t("**Change group** · Preview"),
            t("Question\n{question}\n\nHistory\n{history}", question=result['question'], history=result['history']),
            (t("Only this thread switches to the new group. Channel messages and other threads keep their group.\n")
             if self.conversation else "") + addressing.safe(t(
                "Recipients: {people}. Up to {turns} in {hours}.\nThe new group starts here with "
                "the question and history above. The previous room stays intact. Files and sessions stay "
                "there.\nStart within 10 minutes with `!glad change-group {name} now {code}`.",
                people=people, name=name, code=result["code"],
                turns=t("1 turn") if result["turns"] == 1 else t("{turns} turns", turns=result["turns"]),
                hours=t("1 hour") if result["hours"] == 1 else t("{hours} hours", hours=result["hours"]),
            )),
            "gladsheim room")
        say(refusal or body)

    def partial_reveal(self, p, root, view, text, say):
        if not view["can"].get("partial"):
            say(t("At least one answer must be available and one still pending. Wait for running requests to finish."))
            return
        scope = "partial:"+self.thread(root)
        binding = digest([view["id"], [(j["job"], j["state"], j.get("omission")) for j in view["jobs"]]])
        if text in ("partial", "teil"):
            code = self.approvals.grant(scope, binding, replace=True)
            say(t(
                "Nothing revealed yet. Missing opinions will be omitted permanently. Confirm within 10 "
                "minutes with `!glad reveal partial now {code}`.",
                code=code,
            ))
            return
        confirm = re.fullmatch(r"(?:partial|teil) (?:now|jetzt) ([0-9a-f]{10})", text)
        if not confirm:
            say(t("Send `!glad reveal partial` for a preview. Nothing revealed yet."))
            return
        self.checked(root, p["id"], signature(p))
        try:
            self.approvals.redeem(confirm[1], scope, binding)
            revealed = self.call("reveal-partial", view["id"])
        except (Blocked, OSError, ValueError, subprocess.SubprocessError):
            say(t("Reveal unconfirmed. Check `!glad status`."))
            return
        with self.db:
            self.db.execute("BEGIN IMMEDIATE")
            # The round may have started in another thread of this room.
            self.db.execute("DELETE FROM pending WHERE stage='blind' AND root IN "
                            "(SELECT root FROM active_threads WHERE room=?)", (view["id"],))
            self.track(p, root, [j for j in revealed["jobs"] if not j.get("omission")], "publish")
        say(t("Available answers revealed. Missing opinions omitted."))

    def room_report(self, root, msg, stamp, view, op, text, say):
        room = view["id"]
        if text and op != "adr" and (op != "export" or text not in ("reader", "lesbar")):
            say(t("Invalid input. See `!glad help all` for examples."))
            return
        if view["phase"] not in ("open", "superseded", "decided"):
            say(t("No public history. Hidden answers stay private."))
            return
        read = None
        try:
            if op == "export":
                # A refused turn handed its audience to the repeat.
                if not text and any(j.get("shared") is False and not j.get("repeated") for j in view["jobs"]):
                    say(t("The record contains private contributions. Use `!glad export reader`."))
                    return
                report = self.call("reading-copy" if text else "export", room)
            elif op == "adr":
                points = text.upper().split()
                if not all(re.fullmatch(r"P[1-9][0-9]{0,5}", point) for point in points):
                    say(t("List points as in `!glad adr P1 P2`."))
                    return
                report = self.call("adr", room, *[a for point in points for a in ("--point", point[1:])])
            elif op == "compare":
                report = self.call("compare", room)
            elif op == "highlights":
                lines = []
                for i, label, body in self.call("highlights", room):
                    kind, sep, seats = label.partition(" · ")
                    title = highlights().get(kind, kind) + sep + seats
                    if i < len(view["jobs"]):
                        lines.append(t(
                            "**{title} · Answer {number} · {seat}**\n{body}",
                            title=title, number=i+1, seat=addressing.name(view['jobs'][i]), body=body,
                        ))
                report = "\n\n".join(lines) or t("No highlights yet.")
            else:
                recent = self.call("catch-up", room) if op == "catch-up" else view
                lines = []
                for point in recent.get("points", []):
                    date = revisit_label((point.get("decisions") or [{}])[-1])
                    label = f"P{point['number']} · {point_status().get(point['status'], t('open'))}{date} · {point_question(point)}"
                    note = "\n" + place_note(point["place_note"]) if point.get("place_note") else ""
                    for link in point.get("replies", []):
                        part = t("Paragraph {paragraph}", paragraph=link['paragraph']) if link.get("paragraph") else t("full answer")
                        note += t("\nAnswer {turn} · {part}", turn=link['turn'], part=part)
                    lines.append(f"{label}\n{point['excerpt']}{note}")
                shared = {j["job"] for j in view["jobs"] if j.get("shared")}
                # Stop before a private answer. It stays unread in the terminal.
                for job in itertools.takewhile(lambda j: j["job"] in shared, recent.get("new", [])):
                    read = job["job"]
                for job in recent.get("new", []):
                    if job["job"] in shared:
                        author = job["author"].replace("Independent reviewer", t("Independent reviewer"))
                        lines.append(f"{author} · {job['question']}\n{job['answer']}")
                report = "\n\n".join(lines) or (t("No new answers or open points.") if op == "catch-up" else t("No points."))
        except Blocked:
            say({"export": t("Record a decision before exporting."),
                 "adr": t("No draft. Check your selection with `!glad points`."),
                 "compare": t("No earlier revision to compare.")}.get(op, t("History currently unavailable.")))
            return
        if op in ("export", "adr") and isinstance(report, dict):
            report = addressing.secret_notice(report) + german_record(report["text"])
        elif op in ("export", "adr", "compare"):
            report = german_record(report)
        self.post_record(root, msg, stamp, addressing.safe(report))
        if read:
            self.call("catch-up", room, "--through", read)

    def post_record(self, root, msg, stamp, report):
        for key, part in self.parts(f"evidence-{msg}", report):
            self.checked(root,msg,stamp)
            self.send(root, key, part)

    def finding(self, op, text, view, root, msg, stamp, busy, say):
        room = view["id"]
        if view["phase"] == "blind":
            say(t("No public conversation yet. Hidden answers stay private."))
            return
        if op != "why":
            if busy or view["can"]["record"] != "ok":
                say(t("Nothing recorded. Check current or final status with !glad status."))
                return
            fields = [word.strip() for word in text.split("|")]
            if (len(fields) not in (2,3) and not (op=="decide" and len(fields) in (4,5))) or not all(fields) or len(text.encode())>8192:
                say(t(
                    "Missing entry. Use `!glad decide Decision | Evidence | Remaining objection` or `!glad "
                    "defer P1 | Reason | Objection`. The third field is optional."
                ))
                return
            subject, evidence = fields[:2]
            extra = ["--objection="+fields[2]] if len(fields)>=3 else []
            if op in ("decide", "defer"):
                # A decision may say "until Friday" itself. Only a date makes it a reminder.
                date = r"\S+" if op == "defer" else r"\d+[.-]\d+[.-]\d+"
                match = re.fullmatch(rf"(.+?)\s+(?:until|bis)\s+({date})", subject, re.I | re.S)
                if match:
                    subject = match[1].strip()
                    extra.append("--revisit=" + iso_day(match[2]))
                elif op == "defer" and subject.lower().endswith((" until", " bis")):
                    say(date_hint())
                    return
            if op == "decide":
                if len(fields)>=4:
                    extra.append("--acceptance="+fields[3])
                if len(fields)==5:
                    extra.append("--scope="+fields[4])
                action = ["decide",room,*extra,"--via=mattermost","--",subject,evidence]
            else:
                point = re.fullmatch(r"[pP]?([1-9][0-9]{0,5})(?:v([1-9][0-9]{0,5}))?",subject)
                if not point:
                    say(t("Give a point number such as P1."))
                    return
                verdict = {"defer":"deferred","confirm":"confirmed","reject":"rejected","fixed":"fixed"}[op]
                try:
                    guard = self.point_guard(root,room,point)
                except Blocked:
                    self.point_card(root,room,msg,stamp,stale=True)
                    return
                action = ["resolve",room,*extra,"--guard",guard,"--",point[1],verdict,evidence]
            self.checked(root,msg,stamp)
            try:
                self.call(*action)
            except Blocked as error:
                if "Choose today or a later date" in getattr(error,"detail",""):
                    say(date_hint())
                    return
                if op != "decide":
                    reason = getattr(error,"detail","")
                    self.point_card(root,room,msg,stamp,stale=True,
                                    reason="" if "Evidence changed" in reason else reason)
                    return
                say(addressing.safe(t("Entry unconfirmed: ")
                    + (getattr(error, "detail", "") or t("Check !glad why."))[:300]
                    + t("\nCite points in square brackets, such as [P2].")))
                return
        if op == "defer":
            self.point_card(root,room,msg,stamp)
        report = addressing.safe(self.call("why",room))
        if texts.current != "en":
            for p in view.get("points",[]):
                if p.get("missing_source"):
                    report=report.replace("Not checkable · missing "+p["missing_source"],point_question(p))
            report = report.replace("\nAccepted commit ", t("\nAccepted commit ")).replace("\nAcceptance reason\n",t("\nAcceptance reason\n"))
            report = report.replace("\nAssignment state · held\n", t("\nAssignment state · held\n"))
            report = report.replace("\nAssignment state · cancelled\n", t("\nAssignment state · cancelled\n"))
            for turn, job in enumerate(view["jobs"], 1):
                if job.get("coverage_text"):
                    original = f"Coverage · Turn {turn}\n    " + job["coverage_text"].replace("\n", "\n    ")
                    translated = t("Coverage · Turn {turn}\n    ", turn=turn) + addressing.coverage_text(job).replace("\n", "\n    ")
                    report = report.replace(addressing.safe(original), addressing.safe(translated))
            report = re.sub(r"(?m)^Opposing statement · (\S+) · paragraph (\d+)$",
                            lambda m: t("Opposing statement · {seat} · paragraph {paragraph}", seat=m[1], paragraph=m[2]), report)
            report = re.sub(r"(?m)^Owner addition · Turn (\d+) · ([A-H]) · (waiting|taken in|too late)$",
                            lambda m: t(
                                "Owner addition · Turn {turn} · {seat} · {state}",
                                turn=m[1], seat=m[2], state=addition()[m[3]],
                            ), report)
            report = re.sub(r"(?m)^Revisit (\d{4}-\d{2}-\d{2})$",
                            lambda m: t("Revisit {date}", date=m[1]), report)
        if op != "why":
            report = t("Saved. View history with `!glad why`.\n\n")+report
        self.post_record(root, msg, stamp, report)

    def write_catalog(self):
        if getattr(self, "desktop_home", None) and getattr(self, "catalog_config", None):
            write_catalog(self.desktop_home, self, self.catalog_config)

    def hand_over(self):
        """Once after an update: rooms opened by an older bridge keep their recipients,
        limits and project. The engine takes the record over and never replaces its own."""
        if not self.one("SELECT 1 FROM sqlite_master WHERE name='choices'"):
            return
        # Fails while the engine is away or older. Then nothing is marked as done.
        ready = lambda: self.call("choose-lineup", "--", "-")
        ready()
        named = {}
        if self.one("SELECT 1 FROM sqlite_master WHERE name='project_chats'"):
            named = {r: dict(name=n, revision=v) for r, n, v in self.db.execute("SELECT room,name,revision FROM project_chats")}
        for room, settings in self.db.execute("SELECT room,settings FROM choices").fetchall():
            old = json.loads(settings)
            label = dict(source=str(old.get("source") or "Room"))
            shown = re.match(r"([\w.-]+) · ([0-9a-f]{8,64})\b", old.get("checkout") or "")
            if room in named or shown:
                label["project"] = named.get(room) or dict(name=shown[1], revision=shown[2])
            # A plan already followed once stays closed: its roles were only known here.
            if old.get("advice_base") and not old.get("adopted"):
                label["advice"] = old["advice_base"]
            try:
                self.call("keep-launch", room, json.dumps(dict(
                    pair=old["pair"], turns=old["turns"], hours=old["hours"], label=label)))
            except (Blocked, KeyError):
                ready()
                print("Kept no recipients for one older room. It uses its last clients.", file=sys.stderr)
        self.db.execute("DROP TABLE IF EXISTS choices_taken")
        self.db.execute("ALTER TABLE choices RENAME TO choices_taken")

    def tick(self):
        sources.poll(self)
        if time.time() - self.sources_checked > 30:
            self.sources_checked = time.time()
            sources.refresh(self)
        self.hand_over()
        before = self.one("SELECT ts FROM cursor")
        waiting = {msg:(created, stamp) for msg, created, stamp in
                   self.db.execute("SELECT id,created,stamp FROM received ORDER BY created,id")}
        posts = ((p["id"], p) for p in self.channel.recent(before)
                 if p["create_at"] >= before and p["id"] not in waiting)
        retries = ((msg, None) for msg in waiting)
        for msg, p in itertools.chain(retries, posts):
            try:
                if p is None:
                    created, stamp = waiting[msg]
                    p = self.channel.get(msg)
                    if signature(p) != stamp:
                        raise InvalidPost("Changed source")
                    if not -30000 <= now()-created <= 120000:
                        root = identifier(p.get("root_id") or msg)
                        self.checked(root, msg, stamp)
                        if self.handled(msg):
                            self.send(root, "notice-"+msg, t("Command expired. It was not executed."))
                        continue
                self.incoming(p)
            except InvalidPost:
                self.handled(msg)
            except (Blocked, OSError, ValueError, subprocess.SubprocessError) as error:
                if p and "room was deleted" in getattr(error, "detail", ""):
                    # A late reply neither revives the room nor moves to another one.
                    msg = identifier(p["id"])
                    root = identifier(p.get("root_id") or msg)
                    self.db.execute("DELETE FROM room_status WHERE root=?", (root,))
                    self.send(root, "notice-"+msg,
                              t("This room was deleted. Your message was not sent.") + t(" Start a new topic with `!glad chat Question`."))
                else:
                    print("Command blocked. Check source, audience and engine.", file=sys.stderr)
                    if (p and self.one("SELECT 1 FROM inbox WHERE id=?", p["id"])
                            and not self.one("SELECT receipt FROM outbox WHERE id=?", "notice-"+p["id"])):
                        self.unconfirmed(p.get("root_id") or p["id"], p["id"], signature(p))
            if msg not in waiting and p["create_at"] > before:
                before = p["create_at"]
                self.db.execute("UPDATE cursor SET ts=?", (before,))
        try:
            self.channel.check()
        except Blocked as error:
            return error
        self.export_desktop()
        projects.reactions(self,signature)
        sources.reactions(self)
        assignment.reactions(self,signature)
        assignment.refresh(self)
        if self.desktop:
            self.link_desktop()
        # A turn started at the terminal may have no round card in this thread.
        for msg, (room, root, stamp, selected) in list(self.addition_posts.items()):
            try:
                if self.one("SELECT room FROM active_threads WHERE root=?", root) != room:
                    raise InvalidPost("Room changed")
                jobs = self.call("show", room)["jobs"]
                body = additions(jobs, selected)
                if body:
                    self.update(msg, root, stamp, body, set())
                if any(a["seq"] in selected and a["state"] == "waiting"
                       for j in jobs for a in j.get("additions", [])):
                    continue
            except (Blocked, OSError, ValueError, subprocess.SubprocessError):
                print("Addition status unavailable. Check the room.", file=sys.stderr)
            del self.addition_posts[msg]
            self.last.pop(msg, None)
        for args in self.db.execute("SELECT * FROM pending").fetchall():
            try:
                self.deliver(*args)
            except InvalidPost:
                # The turn already runs, so its answer has no message to stand under.
                told = self.tell(args[1], "changed-"+args[0], t(
                    "Your message was changed or deleted after it was sent. New answers to it are not posted here. "
                    "Read them on the host with `gladsheim-room show {room}`.",
                    room=self.one("SELECT room FROM active_threads WHERE root=?", args[1])))
                if not told:
                    print("Delivery held. The message it belongs to was changed or deleted.", file=sys.stderr)
            except (Blocked, OSError) as error:
                if any(gone in getattr(error, "detail", "") for gone in ("room was deleted", "not a round of this room")):
                    self.db.execute("DELETE FROM pending WHERE id=?", (args[0],))
                    continue
                print("Delivery held. Check source, audience and local state.", file=sys.stderr)
        # The kept parts of an answer that was cut off stay as the sign that it is incomplete.
        self.db.execute("""DELETE FROM drafts WHERE msg IS NOT NULL AND msg NOT IN (SELECT id FROM pending)
            AND (NOT EXISTS(SELECT 1 FROM outbox WHERE id='parts-'||prefix||'-0')
                 OR EXISTS(SELECT 1 FROM outbox WHERE id='complete-'||prefix))""")
        self.publish_desktop()
        for key, root, msg, stamp, body, tries in self.db.execute("SELECT * FROM notices").fetchall():
            try:
                self.checked(root, msg, stamp)
                self.send(root, key, body)
            except InvalidPost:
                pass
            except (Blocked, OSError, ValueError):
                print("Round notice unconfirmed. Check the thread.", file=sys.stderr)
                # About a minute. `!glad status` shows the round without the notice.
                if tries < 20:
                    self.db.execute("UPDATE notices SET tries=tries+1 WHERE id=?", (key,))
                    continue
            self.db.execute("DELETE FROM notices WHERE id=?", (key,))
        try:
            self.board()
        except (Blocked, OSError, ValueError, subprocess.SubprocessError):
            print("Overview update held.", file=sys.stderr)
        # Also after a restart, and once participants have answered each other.
        for (room,) in self.db.execute("""SELECT room FROM queued WHERE room NOT IN
                (SELECT room FROM active_threads JOIN pending USING(root) WHERE stage!='asked')""").fetchall():
            try:
                self.advance(room)
            except Blocked as error:
                if "room was deleted" in getattr(error, "detail", ""):
                    self.db.execute("DELETE FROM queued WHERE room=?", (room,))


def catalog_pins(projects):
    return {name:{k:p[k] for k in ("path","revision","github_snapshot","reserve_mib") if k in p}
            for name,p in projects.items()}


def write_catalog(home,bridge,config):
    """Expose only selectable pins and the checked destination to this engine's owner."""
    pins=catalog_pins(bridge.projects)
    bridge.desktop_home=home
    bridge.catalog_config=config
    bridge.desktop_name=getattr(getattr(bridge,"channel",None),"name",config["channel"])
    bridge.destination=config["url"].rstrip("/")+" / #"+bridge.desktop_name
    data=dict(projects=pins,language=config.get("language", "en"),scope=bridge.scope,channel=config["channel"],destination=bridge.destination,
              interactive=getattr(bridge,"desktop",False) and bridge.conversation)
    with tempfile.NamedTemporaryFile(mode="w",dir=home,delete=False) as out:
        json.dump(data,out)
    os.replace(out.name,home/"mattermost.json")


def outage_reason(error):
    # Subprocess exceptions can include the entire private command line.
    if isinstance(error, subprocess.TimeoutExpired):
        return f"no response after {error.timeout} seconds"
    if isinstance(error, subprocess.CalledProcessError):
        return f"command exited with status {error.returncode}"
    reason = getattr(error, "detail", "") or str(error)
    if not reason:
        if isinstance(error, TimeoutError):
            return "connection timed out"
        if isinstance(error, Blocked):
            return "request refused"
        return "I/O failed" if isinstance(error, OSError) else "invalid response"
    return reason.splitlines()[0][:200]


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="See docs/mattermost/setup.md for host settings and docs/mattermost/use.md for channel commands.")
    parser.add_argument("config", type=Path, help="Bridge JSON with optional channel language (en by default, de for German)")
    parser.add_argument("state", type=Path)
    parser.add_argument("credential", type=Path)
    parser.add_argument("--follow", metavar="REVIEW", help="Preview a private one-day status feed")
    parser.add_argument("--with-reply", action="store_true", help="Also offer the latest published reply")
    args = parser.parse_args()
    if args.with_reply and not args.follow:
        parser.error("--with-reply needs --follow")
    os.umask(0o077)
    config = json.loads(args.config.read_text())
    texts.load(config.get("language", "en"))
    channel = Channel(config, args.credential)
    if not args.follow:
        # Two bridges on one state would answer every message twice. The lock ends with the process.
        import fcntl
        lock = os.open(f"{args.state}.lock", os.O_CREAT | os.O_RDWR, 0o600)
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            sys.exit("Another bridge already uses this state. Stop it first.")
    bridge = Bridge(channel, config, args.state)
    # Poll for reader approval after a membership change. A feed still needs approval.
    channel.check(None if args.follow else channel.members())
    if args.follow:
        code, summary, preview = bridge.offer(args.follow,args.with_reply)
        print("Read-only for 24 hours · private channel",channel.channel)
        print(summary)
        if preview:
            print("Optional reply available with !glad read")
            print("".join(c if c.isprintable() or c=="\n" else "?" for c in preview))
        print("To share, post in this private channel within ten minutes")
        print("!glad watch",code)
        return
    if os.environ.get("GLADSHEIM_HOME"):
        write_catalog(Path(os.environ["GLADSHEIM_HOME"]),bridge,config)
    print("Private channel connected", flush=True)
    outages = set()
    while True:
        delay = 3
        try:
            failure = bridge.tick()
        except (Blocked, OSError, ValueError, subprocess.SubprocessError) as error:
            failure = error
            delay += 10
        if failure:
            side = getattr(failure, "side", "Mattermost")
            if side not in outages:
                print(f"{side} unavailable: {outage_reason(failure)}", file=sys.stderr)
                outages.add(side)
        else:
            for side in outages:
                print(f"{side} recovered.", file=sys.stderr)
            outages.clear()
        time.sleep(delay)


if __name__ == "__main__":
    main()
