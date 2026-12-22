"""One-off clients in an existing thread. A profile identifies a model,
never the session that is currently using that participant's seat."""
import re

import addressing
from transport import Blocked

HELP = ("Mit `!glad forseti fresh A` fasst ein neuer Moderator den gemeinsamen Verlauf zusammen. "
        "`!glad step start fresh B` fragt nach der nächsten Entscheidung mit den freigegebenen Raumquellen. "
        "Mit `!glad step start fresh B --checkout Frage` den Git-Stand samt Historie zum Lesen anbieten. "
        "A oder B wählt das Profil. Alle Sitzungen behalten ihre Plätze. "
        "Für eine unabhängige Prüfung zuerst `!glad quote B 1.1`, dann `!glad fresh Frage`.")


def send(bridge, post, root, view, choice, profile, task, say, signature):
    """Check the target and bind the actual request to the current thread."""
    room = view["id"]
    cmd = ["--room-profiles", "voice", room, "--client", profile]
    checkout = task[0] != "check" and task[-1].split(None, 1)[:1] == ["--checkout"]
    code = None
    if checkout or task[0] == "check":
        match = re.search(r" jetzt ([0-9a-f]{10})$", task[-1])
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
    except Blocked as error:
        if "not a recipient" in getattr(error, "detail", ""):
            say("Das Profil fehlt in diesem Thread. Bitte den Schritt am Rechner beantworten. Nichts gesendet.")
            return
        say("Keine gültige Vorschau. Bitte Verlauf und Profil prüfen. Nichts gesendet.")
        return
    if shown.get("repeat_turn") or checkout:
        if code != shown["guard"][:10]:
            note = (f"Forseti darf den Git-Stand {shown['revision']} und seine Historie nur lesen." if checkout else
                    f"Seit Antwort {shown['repeat_turn']} hat sich nichts geändert.")
            say(addressing.secret_notice(shown) + f"{note} Zum Senden dieselbe Nachricht mit ` jetzt {shown['guard'][:10]}` am Ende wiederholen.")
            return
        if shown.get("repeat_turn"):
            cmd.append("--again")
    try:
        updated = bridge.call("--send-id", "mm-"+post["id"], *cmd, "--guard", shown["guard"], *task)
    except Blocked:
        say("Start nicht bestätigt. Bitte vor einem neuen Versuch mit `!glad status` prüfen.")
        return
    bridge.started(post, root, updated, 1, say)
    bridge.call("cite", "drop", "--thread", bridge.thread(root))


def command(bridge, post, root, view, choice, op, question, say, signature):
    """Return False for the existing seat-based paths."""
    words = question.split(None, 3)
    if op == "fresh":
        pin = addressing.request(bridge, root, view, post)
        if not pin:
            say("Bitte erst mit `!glad quote B 1.1` Profil und Absatz auswählen. Nichts gesendet.")
            return True
        question = question or pin["question"]
        if not question:
            say("Bitte die Frage an den neuen Prüfer mit `!glad fresh Frage` senden.")
            return True
        profile = pin["profile"]
        task = ["check", pin["source"], "--paragraph", str(pin["paragraph"]), "--material", pin["material"],
                *addressing.against(pin), "--", question]
    elif ((op == "forseti" and words[:1] == ["fresh"])
          or (op == "step" and words[:2] == ["start", "fresh"])):
        args = question.split(None, 2)[1:] if op == "forseti" else words[2:]
        if not args or args[0].lower() not in addressing.active_seats(view):
            say(HELP)
            return True
        profile = choice["pair"][addressing.SEATS.index(args[0].lower())]
        task = ["moderation" if op == "forseti" else "step", "--", args[1] if len(args) > 1 else ""]
    else:
        return False
    send(bridge, post, root, view, choice, profile, task, say, signature)
    return True


def withdraw(bridge, post, root, view, busy, say, signature):
    job = next(j for j in reversed(view["jobs"]) if j.get("asked_by") != j["seat"])
    if view["can"]["unrequest"] != "ok" or busy:
        say("Keine offene Einzelanfrage mit ungeklärtem Start. Bitte mit `!glad status` prüfen.")
        return
    bridge.checked(root, post["id"], signature(post))
    result = bridge.call("pass", job["job"])
    if not result.get("new"):
        say("Die Anfrage ist bereits abgeschlossen. Bitte Verlauf prüfen.")
        return
    cost = "Bereits gebuchte Antwort bleibt gezählt." if result["booked"] else "Keine Antwort berechnet."
    point = job.get("point")
    remains = f" P{point['number']} bleibt offen." if point else ""
    say("Einzelanfrage zurückgezogen." + remains + " " + cost
        + " Kein automatischer Neustart. Bei Pause zuerst `!glad resume`, dann neu auswählen.")
