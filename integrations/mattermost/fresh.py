"""One-off clients in an existing thread. A profile identifies a model,
never the session that is currently using that participant's seat."""
import addressing
from transport import Blocked

HELP = ("Mit `!glad forseti fresh A` fasst ein neuer Moderator den gemeinsamen Verlauf zusammen. "
        "`!glad step start fresh B` fragt nach der nächsten Entscheidung mit den freigegebenen Raumquellen. "
        "A oder B wählt das Profil. Alle Sitzungen behalten ihre Plätze. "
        "Für eine unabhängige Prüfung zuerst `!glad quote B 1.1`, dann `!glad fresh Frage`.")


def send(bridge, post, root, view, choice, profile, task, say, signature):
    """Check the target and bind the actual request to the current thread."""
    room = view["id"]
    if profile not in choice["pair"]:
        say("Das Profil fehlt in diesem Thread. Bitte den Schritt am Rechner beantworten. Nichts gesendet.")
        return
    cmd = ["voice", room, "--client", profile]
    try:
        shown = bridge.call(*cmd, *task)["voice"]
        if shown["after"] != view["jobs"][-1]["job"] or shown["profile"] != profile:
            raise Blocked("Room changed")
        bridge.checked(root, post["id"], signature(post))
    except Blocked:
        say("Keine gültige Vorschau. Bitte Verlauf und Profil prüfen. Nichts gesendet.")
        return
    try:
        updated = bridge.call("--send-id", "mm-"+post["id"], *cmd, "--guard", shown["guard"], *task)
    except Blocked:
        say("Start nicht bestätigt. Bitte vor einem neuen Versuch mit `!glad status` prüfen.")
        return
    bridge.db.execute("DELETE FROM citations WHERE root=?", (root,))
    bridge.started(post, root, updated, choice, 1, say)


def command(bridge, post, root, view, choice, op, question, say, signature):
    """Return False for the existing seat-based paths."""
    words = question.split(None, 3)
    if op == "fresh":
        try:
            pin = addressing.request(bridge, root, view)
        except Blocked:
            say("Bitte erst mit `!glad quote B 1.1` Profil und Absatz auswählen. Nichts gesendet.")
            return True
        question = question or pin["question"]
        if not question:
            say("Bitte die Frage an den neuen Prüfer mit `!glad fresh Frage` senden.")
            return True
        profile = pin["profile"]
        task = ["check", pin["source"], "--paragraph", str(pin["number"]), "--material", pin["kind"],
                "--", question]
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


def pending(view):
    job = view["jobs"][-1] if view.get("jobs") else {}
    return job if job.get("voice") and job["state"] in ("ready", "uncertain") else None


def withdraw(bridge, post, root, view, busy, say, signature):
    job = pending(view)
    if not job or busy:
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
