"""Forseti's decision steps in a Mattermost thread.

The engine holds the contract (`gladsheim forseti ROOM`, `--step`). This
module only maps `!glad step ...` to it and words the replies. It sends
nothing itself: `plan` returns what the bridge's ordinary send path needs,
or None after telling the owner why nothing was sent.
"""
import re

import addressing
from transport import Blocked

HELP = ("Schritt für Schritt zur Entscheidung: `!glad step start B` oder `!glad step start B Deine Frage`. "
        "Forseti nennt nur die nächste entscheidbare Frage mit Empfehlung oder den fehlenden Beleg. "
        "Antworten mit `!glad step 1`, `!glad step ok`, eigenem Kurztext oder `!glad step stop`. "
        "Nichts wird beschlossen. Du entscheidest mit `!glad decide Beschluss | Beleg`.")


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
    if word.isnumeric():
        return step["kind"] == "decision"
    if word == "nein":
        return any(o["name"].lower() == word for o in step.get("options", []))
    return ("ok" if word == "ja" else word) in step["answers"]


def plan(bridge, room, view, text, say):
    """(seat, text, options) for one step turn, or None when nothing is to be sent."""
    fields = text.split(None, 2)
    if fields and fields[0].lower() == "start":
        if len(fields) < 2 or fields[1].lower() not in addressing.SEATS:
            say("Wer soll moderieren? Beispiel `!glad step start B` oder `!glad step start A Welche Queue nehmen wir?`")
            return None
        return fields[1].lower(), fields[2] if len(fields) == 3 else "", ["--step", "begin"]
    step = current(bridge, room)
    if not step or not step["open"]:
        say("Hier ist kein Entscheidungsschritt offen. Nichts gesendet. " + HELP)
        return None
    if step["job"] != view["jobs"][-1]["job"]:
        say("Der Schritt hat inzwischen gewechselt. Nichts gesendet.")
        return None
    if not text.strip():
        say(body(step))
        return None
    checkout = fields[0] == "--checkout"
    answer = re.sub(r" jetzt [0-9a-f]{10}$", "", text).removeprefix("--checkout").strip() if checkout else text
    try:
        move = bridge.call("forseti", room, "--answer", answer)
    except Blocked:
        if step["kind"] == "decision" and answer.isnumeric() and answer.lstrip("0") not in step["answers"]:
            valid = ", ".join(a for a in step["answers"] if a.isnumeric())
            say(f"Bitte eine dieser Nummern wählen: {valid}. Nichts gesendet.")
            return None
        say("Diese Antwort passt nicht zum offenen Schritt. Nichts gesendet.\n" + body(step))
        return None
    if move["move"] == "stop":
        done = move["summary"]
        lines = ["Abgebrochen. Nichts gesendet, nichts beschlossen."]
        lines += [f"Beantwortet: {addressing.safe(e['question'])} → {addressing.safe(e['answer'])}" for e in done["settled"]]
        lines += [f"Weiter unbekannt: {addressing.safe(e['question'])}" for e in done["open"]]
        lines.append("Du entscheidest mit `!glad decide Beschluss | Beleg`.")
        say("\n".join(lines))
        return None
    if move.get("profile"):
        return None, text, move["profile"]
    if checkout:
        say("Diese Option gilt nur für einen neuen Moderator. Nichts gesendet.")
        return None
    return move["seat"], text, ["--step", "answer"]


def body(step):
    """A step as the thread shows it: plain German lines, no tags from the reply form."""
    safe = addressing.safe
    refs = lambda ground: ", ".join("Git-Stand" if ref == "checkout" else ref for ref in ground["refs"])
    kind = step["kind"]
    if kind == "decision":
        lines = ["**Entscheidung:** " + safe(step["question"]), "Kriterium: " + safe(step["criterion"])]
        lines += [f"{n}. {safe(o['name'])}: {safe(o['effect'])}" for n, o in enumerate(step["options"], 1)]
        lines.append(f"Empfehlung: {safe(step['recommend'])}. {safe(step['reason'])}")
        lines += [f"Grundlage ({safe(refs(g))}): {safe(g['text'])}" for g in step["basis"]]
        if not step["grounded"]:
            lines.append("Kein Beleg außer dem Moderator selbst genannt. Eigene Einschätzung, ungeprüft.")
        lines += [f"Offener Einwand ({safe(refs(g))}): {safe(g['text'])}" for g in step["objections"]]
        lines.append("Antworten mit `!glad step 1` (Nummer), `!glad step ok` (Empfehlung), eigenem Kurztext "
                     "oder `!glad step stop`. Nichts ist beschlossen.")
    elif kind == "fact":
        lines = ["**Fehlender Beleg:** " + safe(step["question"]), "Blockiert: " + safe(step["blocks"]),
                 "Antworten mit `!glad step Deine Angabe`, `!glad step unknown` oder `!glad step stop`."]
    elif kind == "handback":
        lines = ["**Zurück an dich:** " + safe(step["reason"]),
                 "Kein weiterer Schritt gestartet. Du entscheidest mit `!glad decide Beschluss | Beleg` "
                 "oder fragst weiter mit `!glad next Frage`."]
    else:
        lines = ["**Nicht auswertbar:** " + safe(step["reason"]),
                 "Nichts gesendet oder beschlossen. `!glad step again` fragt erneut, `!glad step stop` beendet.",
                 "", safe(step.get("reply") or "")]
    if kind in ("decision", "fact"):
        lines.append(f"Noch {step['remaining']} Antworten in diesem Thread möglich.")
    return "\n".join(lines)


def published(bridge, room, job):
    """The thread text for a finished step turn, or None for any other turn."""
    if job.get("forseti") != "step":
        return None
    return body(bridge.call("forseti", room, "--job", job["job"]))
