"""Look up a saved group or pin a paragraph for one role. No model calls."""

import json
import re
import time

from transport import Blocked


SEATS = "abcdefgh"


def name(job):
    voice = job.get("voice") or {}
    if voice.get("kind") == "check":
        return "Unabhängige Prüfung"
    if voice:
        return "Forseti"
    return job["seat"].upper()


def active_seats(view):
    return [p["seat"] for p in view["participants"]]


def safe(text):
    return text.replace("@", "@\u200b").replace("![", "! [")


def limit_text(notices):
    """Only per-request notices. Provider diagnostics and balances stay private."""
    lines = []
    for notice in notices:
        who = "Claude" if notice["provider"] == "claude" else "Codex"
        if "step" in notice:
            who = f"Schritt {notice['step']} · {who}"
        elif "seat" in notice:
            who = f"{notice['seat'].upper()} · {who}"
        window = {"five_hour": "5-Stunden-Limit", "seven_day": "Wochenlimit",
                  "seven_day_overage_included": "Wochenlimit inkl. Zusatznutzung",
                  "seven_day_opus": "Opus-Wochenlimit", "seven_day_sonnet": "Sonnet-Wochenlimit",
                  "other_primary": "Erstes Limit", "other_secondary": "Zweites Limit",
                  "credits": "Guthaben"}.get(notice["window"], "Nutzungslimit")
        state = {"warning": "Vorwarnung", "exhausted": "ausgeschöpft",
                 "rejected": "Anfrage abgelehnt"}[notice["status"]]
        reset = notice.get("reset_utc") or "unbekannt"
        lines.append(f"{who} · {window} · {state} · Reset {reset}")
    return "\n".join(lines)


def groups(bridge):
    return [
        g
        for g in bridge.call("lineups")
        if 1 <= g["size"] <= len(SEATS) and all(g["profiles"].get(s) for s in SEATS[:g["size"]])
    ]


def names(group):
    return [(group["roles"].get(s) or {}).get("name", s.upper()) for s in SEATS[:group["size"]]]


def describe(bridge):
    rows = [
        f"**{g['name']}** · "
        + " / ".join(
            f"{role} ({g['profiles'][seat]})" for seat, role in zip(SEATS, names(g))
        )
        for g in groups(bridge)
    ]
    if not rows:
        return "Im Raum mit z nach den Antworten eine Gruppe speichern."
    hint = ("Mit `!glad group Name | Frage` ein neues Gespräch starten. Ein Modell nur für diesen Start tauschen: "
            "`!glad group Name H=anbieter:modell:effort | Frage`. Die gespeicherte Gruppe bleibt unverändert, "
            "dauerhaft ändern nur im Terminal.")
    if bridge.projects:
        project = next(iter(bridge.projects))
        hint += (f" Für unabhängige Git-Reviews: `!glad group-review {project} Name | Frage`. "
                 "Alle Gruppenmitglieder erhalten eine Git-Kopie mit Historie. Weitere Projekte: !glad repos.")
    return safe("\n".join(rows + [hint]))


def choose(bridge, text):
    """`Name [H=profile ...] | question`: swapped models apply to this start only."""
    name, bar, question = text.partition("|")
    words = name.split()
    swaps = {}
    while words and re.fullmatch(r"[A-Ha-h]=[a-z]+:[\w.\-]+:[a-z]+", words[-1]):
        seat, profile = words.pop().split("=", 1)
        swaps[seat.lower()] = profile
    matches = [
        g for g in groups(bridge) if g["name"].casefold() == " ".join(words).casefold()
    ]
    if not bar or len(matches) != 1 or not question.strip():
        raise Blocked("Choose one saved group")
    group = matches[0]
    if any(seat not in SEATS[:group["size"]] for seat in swaps):
        raise Blocked("Swap only seats of this group")
    if swaps:
        group = dict(group, profiles={**group["profiles"], **swaps}, swaps=sorted(swaps))
    return group, question.strip()


def published(bridge, job):
    return (
        job.get("answer")
        and not job.get("omission")
        and (
            job.get("delivery_status") == "sent"
            or bridge.one(
                "SELECT 1 FROM outbox WHERE id LIKE ? AND receipt IS NOT NULL",
                "%-" + job["job"] + "-0",
            )
        )
    )


def recipients(view, text):
    roles = view.get("setup") or {}
    labels = view.get("reviewers") or {}
    return [s for s in active_seats(view) if text.strip().casefold() in
            (s, (roles.get(s) or s).casefold(), (labels.get(s) or s).casefold())]


def mention(view, text):
    match = re.fullmatch(r'@(?:"([^"]+)"|([^\s:,]+))[:,]?\s+(.+)', text, re.S)
    if not match or match[3].lstrip().startswith("@"):
        raise Blocked("Expected one recipient")
    target = match[1] or match[2]
    if target.casefold() == "all":
        return "next", match[3]
    seats = recipients(view, target)
    if len(seats) != 1:
        raise Blocked("Expected an unambiguous recipient")
    return seats[0], match[3]


def preview(bridge, root, view, text, say, post, signature, kind="argument", question=""):
    bridge.db.execute("DELETE FROM citations WHERE root=?", (root,))
    match = re.fullmatch(r"(.+?)(?:\s+([1-9]\d{0,5})(?:\.([1-9]\d{0,5}))?)?", text)
    setup = view.get("setup") or {}
    roles = {s: setup.get(s) or (view.get("reviewers") or {}).get(s) or s.upper() for s in active_seats(view)}
    seats = recipients(view, match[1]) if match else []
    if len(seats) != 1:
        say(
            safe(
                "Eindeutige Rolle wählen. " + ", ".join(f"{s.upper()} · {r}" for s,r in roles.items()) + ". Beispiel `!glad quote A 2.1`."
            )
        )
        return
    seat, jobs = seats[0], view["jobs"]
    index = int(match[2]) if match[2] else len(jobs)
    number = int(match[3] or 1)
    if index > len(jobs) or not published(bridge, jobs[index - 1]):
        say("Nur bereits im Chat veröffentlichte Antworten können zitiert werden.")
        return
    source = jobs[index - 1]
    try:
        shown = bridge.call("quote", view["id"], source["job"], str(number))
    except Blocked:
        say(
            "Absatz fehlt. Mit `!glad quote A 2.1` den ersten Absatz von Antwort 2 ansehen."
        )
        return
    if len(shown["excerpt"]) > 3000:
        say("Absatz zu lang für die Vorschau. Bitte im Terminal auswählen.")
        return
    pin = dict(
        room=view["id"],
        source=source["job"],
        number=number,
        seat=seat,
        after=jobs[-1]["job"],
        post=post["id"],
        stamp=signature(post),
        kind=kind, revision=view["revision"], question=question,
        profile=bridge.selection(view["id"])["pair"][SEATS.index(seat)],
        expires=time.time() + 600,
    )
    body = (
        f"**Antwort {index} · {name(source)} · Absatz {number} von {shown['total']}**\n"
        + "\n".join("> " + s for s in shown["excerpt"].splitlines())
        + f"\n\nNur **{roles[seat]}** antwortet. {'Beide Rollen und der private Thread lesen mit.' if len(roles)==2 else 'Die Antwort erscheint im privaten Thread.'}\n"
        + "Mit `!glad ask Frage` im Thread senden oder `!glad cancel`. "
        "Andere Stelle mit `!glad quote Rolle Antwort.Absatz`."
    )
    held = any(p["seat"] == seat and p.get("session") for p in view.get("participants", []))
    body += ("\nDieser Platz nutzt seine bestehende Sitzung mit eigenem Verlauf." if held else "")
    body += "\n`!glad fresh Frage` prüft unabhängig mit demselben Profil, ohne Sitzungsverlauf oder Rolle."
    if bridge.conversation:
        body += " Eine normale Nachricht in diesem Thread stellt die Frage direkt."
    scope = "Originalcode am Commit " + view["revision"] if kind == "original" else "Nur das Argument im Auszug"
    body += f"\n{scope} · {pin['profile']}. Keine weiteren Anhänge."
    if view.get("purpose") == "review":
        body += "\nWechsel mit `!glad original Rolle` oder `!glad argument Rolle`."
    if question:
        body += f"\nBisherige Frage mit `!glad ask` erneut stellen oder eine neue angeben.\n> {question.replace(chr(10), chr(10)+'> ')}"
    if len(body)>3800:
        say("Vorschau zu lang. Bitte im Terminal prüfen.")
        return
    say(safe(body))
    bridge.db.execute("INSERT INTO citations VALUES(?,?)", (root, json.dumps(pin)))


def request(bridge, root, view):
    raw = bridge.one("SELECT pin FROM citations WHERE root=?", root)
    if not raw:
        raise Blocked("No preview")
    pin = json.loads(raw)
    if (
        pin["expires"] < time.time()
        or pin["room"] != view["id"]
        or pin["after"] != view["jobs"][-1]["job"]
        or pin.get("revision") != view["revision"]
        or pin.get("kind") not in ("argument", "original")
        or pin.get("profile") != bridge.selection(view["id"])["pair"][SEATS.index(pin["seat"])]
    ):
        raise Blocked("Stale preview")
    bridge.checked(root, pin["post"], pin["stamp"])
    return pin


def switch(bridge, root, view, target, say, post, signature, kind):
    """Reuse only a pinned excerpt or the latest published check in this thread."""
    if kind == "original" and view.get("purpose") != "review":
        say("Kein Originalcode in diesem Raum. Starte ein Git-Review mit einem freigegebenen Projekt.")
        return
    jobs = view["jobs"]
    if bridge.one("SELECT 1 FROM citations WHERE root=?", root):
        pin = request(bridge, root, view)
        source, number = pin["source"], pin["number"]
        question, seat = pin["question"], pin["seat"]
    else:
        last = jobs[-1]
        point = last.get("point") or {}
        if not point.get("material") or not point.get("paragraph") or not published(bridge, last):
            say("Zuerst einen veröffentlichten Absatz mit `!glad quote A 2.1` auswählen.")
            return
        source, number = point["source"], point["paragraph"]
        question, seat = point["question"], last["seat"]
    index = next(i for i, j in enumerate(jobs, 1) if j["job"] == source)
    preview(bridge, root, view, f"{target or seat} {index}.{number}", say, post, signature, kind, question)
