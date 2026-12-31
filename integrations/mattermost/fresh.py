"""One-off clients in an existing thread. A profile identifies a model,
never the session that is currently using that participant's seat."""
import re
import subprocess

import addressing
from texts import t
from transport import Blocked


def help():
    return t(
        "Use `!glad forseti fresh A` for a summary of the shared history by a fresh moderator. `!glad step "
        "start fresh B` asks for the next decision using shared room sources. Offer read access to the Git "
        "revision and history with `!glad step start fresh B --checkout Question`. A or B selects the "
        "profile. All sessions keep their seats. For an independent review use `!glad quote B 1.1`, then "
        "`!glad fresh Question`."
    )


def send(bridge, post, root, view, choice, profile, task, say, signature):
    """Check the target and bind the actual request to the current thread."""
    room = view["id"]
    cmd = ["--room-profiles", "voice", room, "--client", profile]
    checkout = task[0] != "check" and task[-1].split(None, 1)[:1] == ["--checkout"]
    code = None
    if checkout or task[0] == "check":
        match = re.search(r" (?:now|jetzt) ([0-9a-f]{10})$", task[-1])
        if match:
            code = match[1]
            task[-1] = task[-1][:match.start()]
    if checkout:
        cmd.append("--checkout")
        task[-1] = task[-1].removeprefix("--checkout").strip()
    try:
        shown = bridge.call(*cmd, *task)["voice"]
        if shown["after"] != view["jobs"][-1]["job"] or shown["profile"] != profile:
            raise Blocked("Room changed")
        bridge.checked(root, post["id"], signature(post))
    except (Blocked, OSError, ValueError, subprocess.SubprocessError) as error:
        if "not a recipient" in getattr(error, "detail", ""):
            say(t("Profile missing from this thread. Answer the step in the terminal. Nothing sent."))
            return
        say(t("No valid preview. Check the history and profile. Nothing sent."))
        return
    if shown.get("repeat_turn") or checkout:
        if code != shown["guard"][:10]:
            note = (t(
                "Forseti gets read access to Git revision {revision} and its history.",
                revision=shown['revision'],
            ) if checkout else
                    t("Nothing has changed since answer {repeat_turn}.", repeat_turn=shown['repeat_turn']))
            say(addressing.secret_notice(shown) + t(
                "{note} To send, repeat the message with ` now {guard}` at the end.",
                note=note, guard=shown['guard'][:10],
            ))
            return
        if shown.get("repeat_turn"):
            cmd.append("--again")
    try:
        args = ["--send-id", "mm-"+post["id"], *cmd, "--guard", shown["guard"], *task]
        updated = bridge.open_room(root, post["id"], args) if checkout else bridge.call(*args)
    except (Blocked, OSError, ValueError, subprocess.SubprocessError):
        say(t("Start unconfirmed. Check `!glad status` before trying again."))
        return
    bridge.started(post, root, updated, 1, say)
    if task[0] == "check":
        bridge.call("cite", "drop", "--thread", bridge.thread(root))


def command(bridge, post, root, view, choice, op, question, say, signature):
    """Return False for the existing seat-based paths."""
    words = question.split(None, 3)
    if op == "fresh":
        pin = addressing.request(bridge, root, view, post)
        if not pin:
            say(t("Select a profile and paragraph with `!glad quote B 1.1` first. Nothing sent."))
            return True
        saved = view["jobs"][-1]["point"]["question"] if pin.get("repeat_question") else pin["question"]
        if saved and (not question or re.fullmatch(r"(?:now|jetzt) [0-9a-f]{10}", question)):
            question = f"{saved} {question}".strip()
        if not question:
            say(t("Send the question to the fresh reviewer with `!glad fresh Question`."))
            return True
        profile = pin["profile"]
        task = ["check", pin["source"], "--paragraph", str(pin["paragraph"]), "--material", pin["material"],
                *addressing.against(pin), "--", question]
    elif ((op == "forseti" and words[:1] == ["fresh"])
          or (op == "step" and words[:2] == ["start", "fresh"])):
        args = question.split(None, 2)[1:] if op == "forseti" else words[2:]
        if not args or args[0].lower() not in addressing.active_seats(view):
            say(help())
            return True
        profile = choice["pair"][addressing.SEATS.index(args[0].lower())]
        if ":" not in profile:
            # Only a running session ever answered for this seat.
            other = [s.upper() for s, p in zip(addressing.SEATS, choice["pair"]) if ":" in p]
            say(t("Seat {seat} has no model profile. Nothing sent.", seat=args[0].upper())
                + (" " + t("Seats with a profile: {seats}.", seats=", ".join(other)) if other else ""))
            return True
        task = ["moderation" if op == "forseti" else "step", "--", args[1] if len(args) > 1 else ""]
    else:
        return False
    send(bridge, post, root, view, choice, profile, task, say, signature)
    return True


def request(view):
    """The latest turn, apart from reports the participants added later."""
    return next(j for j in reversed(view["jobs"]) if j.get("asked_by") != j["seat"])


def withdraw(bridge, post, root, view, busy, say, signature):
    job = request(view)
    if view["can"]["unrequest"] != "ok" or busy:
        say(t("No pending one-off request with an uncertain start. Check `!glad status`."))
        return
    bridge.checked(root, post["id"], signature(post))
    result = bridge.call("pass", job["job"])
    if not result.get("new"):
        say(t("The request is already complete. Check the history."))
        return
    cost = t("The booked turn still counts.") if result["booked"] else t("No turn charged.")
    point = job.get("point")
    remains = t(" P{number} stays open.", number=point['number']) if point else ""
    say(t("One-off request withdrawn.") + remains + " " + cost
        + t(" No automatic restart. If paused, use `!glad resume` first and select again."))
