"""Forseti's decision steps in a Mattermost thread.

The engine holds the contract (`gladsheim forseti ROOM`, `--step`). This
module only maps `!glad step ...` to it and words the replies. It sends
nothing itself: `plan` returns what the bridge's ordinary send path needs,
or None after telling the owner why nothing was sent.
"""
import re

import addressing
from texts import t
from transport import Blocked


def help():
    return t(
        "Decide step by step with `!glad step start B` or `!glad step start B Your question`. Forseti gives "
        "the next question and a recommendation or identifies missing evidence. Reply with `!glad step 1`, "
        "`!glad step ok`, a short answer or `!glad step stop`. You decide with `!glad decide Decision | "
        "Evidence`."
    )


def current(bridge, room):
    """The latest decision step of the room, or None."""
    try:
        read = bridge.call("forseti", room)
    except Blocked:
        return None
    return read if "answers" in read else None


def short_reply(step, text):
    """Only take words the step offers. Let plan handle invalid numbers too."""
    word = text.lower()
    if word.lstrip("+-").isnumeric():
        return step["kind"] == "decision"
    if word in ("no", "nein"):
        return any(o["name"].lower() == word for o in step.get("options", []))
    return ("ok" if word in ("ja", "yes") else word) in step["answers"]


def plan(bridge, room, view, text, say):
    """(seat, text, options) for one step turn, or None when nothing is to be sent."""
    fields = text.split(None, 2)
    if fields and fields[0].lower() == "start":
        if len(fields) < 2 or fields[1].lower() not in addressing.SEATS:
            say(t("Who should moderate? Try `!glad step start B` or `!glad step start A Which queue should we use?`"))
            return None
        return fields[1].lower(), fields[2] if len(fields) == 3 else "", ["--step", "begin"]
    step = current(bridge, room)
    if not step or not step["open"]:
        say(t("No open decision step here. Nothing sent. ") + help())
        return None
    if step["job"] != view["jobs"][-1]["job"]:
        say(t("The step has changed. Nothing sent."))
        return None
    if not text.strip():
        say(body(step))
        return None
    checkout = fields[0] == "--checkout"
    answer = re.sub(r" (?:now|jetzt) [0-9a-f]{10}$", "", text).removeprefix("--checkout").strip() if checkout else text
    try:
        move = bridge.call("forseti", room, "--answer", answer)
    except Blocked:
        if step["kind"] == "decision" and answer.lstrip("+-").isnumeric() and answer.lstrip("0") not in step["answers"]:
            valid = ", ".join(a for a in step["answers"] if a.isnumeric())
            say(t("Choose one of these numbers: {valid}. Nothing sent.", valid=valid))
            return None
        say(t("This answer does not fit the open step. Nothing sent.\n") + body(step))
        return None
    if move["move"] == "stop":
        done = move["summary"]
        lines = [t("No turns left in this thread. Nothing sent or decided.")
                 if str(done.get("reason")).startswith("No turns left") else
                 t("Cancelled. Nothing sent or decided.")]
        lines += [t(
            "Answered: {question} → {answer}",
            question=addressing.safe(e['question']), answer=addressing.safe(e['answer']),
        ) for e in done["settled"]]
        lines += [t("Still unknown: {question}", question=addressing.safe(e['question'])) for e in done["open"]]
        lines.append(t("You decide with `!glad decide Decision | Evidence`."))
        say("\n".join(lines))
        return None
    if move.get("profile"):
        return None, text, move["profile"]
    if checkout:
        say(t("This option requires a fresh moderator. Nothing sent."))
        return None
    return move["seat"], text, ["--step", "answer"]


def body(step):
    """A step as the thread shows it: plain lines, no tags from the reply form."""
    safe = addressing.safe
    refs = lambda ground: ", ".join(t("Git revision") if ref == "checkout" else ref for ref in ground["refs"])
    kind = step["kind"]
    if kind == "decision":
        lines = [t("**Decision:** ") + safe(step["question"]), t("Criterion: ") + safe(step["criterion"])]
        lines += [f"{n}. {safe(o['name'])}: {safe(o['effect'])}" for n, o in enumerate(step["options"], 1)]
        lines.append(t(
            "Recommendation: {recommend}. {reason}",
            recommend=safe(step['recommend']), reason=safe(step['reason']),
        ))
        lines += [t("Basis ({references}): {text}", references=safe(refs(g)), text=safe(g['text'])) for g in step["basis"]]
        if not step["grounded"]:
            lines.append(t("Only the moderator's opinion was given. No independent evidence."))
        lines += [t("Open objection ({references}): {text}", references=safe(refs(g)), text=safe(g['text'])) for g in step["objections"]]
        lines.append(t(
            "Reply with `!glad step 1` (number), `!glad step ok` (recommendation), a short answer or `!glad "
            "step stop`. Nothing decided."
        ))
    elif kind == "fact":
        lines = [t("**Missing evidence:** ") + safe(step["question"]), t("Blocks: ") + safe(step["blocks"]),
                 t("Reply with `!glad step Your answer`, `!glad step unknown` or `!glad step stop`.")]
    elif kind == "handback":
        lines = [t("**Back to you:** ") + safe(step["reason"]),
                 t(
                     "No further step started. Decide with `!glad decide Decision | Evidence` or ask another"
                     " question with `!glad next Question`."
                 )]
    else:
        lines = [t("**Not usable:** ") + safe(step["reason"]),
                 t("Nothing sent or decided. Retry with `!glad step again` or end with `!glad step stop`."),
                 "", safe(step.get("reply") or "")]
    if kind in ("decision", "fact"):
        lines.append(t("Turns left in this thread: {remaining}.", remaining=step['remaining']))
    return "\n".join(lines)


def published(bridge, room, job):
    """The thread text for a finished step turn, or None for any other turn."""
    if job.get("forseti") != "step":
        return None
    return body(bridge.call("forseti", room, "--job", job["job"]))
