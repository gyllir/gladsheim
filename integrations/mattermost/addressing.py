"""Look up a saved group or pin a paragraph for one role. No model calls."""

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


def criterion_table(text):
    lines = []
    for line in text.splitlines():
        if line.startswith("Criterion | "):
            line = "Kriterium" + line[len("Criterion"):]
        elif line.startswith("Owner note:"):
            line = "Hinweis für dich: Trotz Zustimmung ist ein Kriterium nicht erfüllt."
        else:
            cells, sep, title = line.partition(" · ")
            labels = {"met":"erfüllt", "not met":"nicht erfüllt", "not checked":"nicht geprüft"}
            line = " | ".join(labels.get(cell, cell) for cell in cells.split(" | ")) + sep + title
        lines.append(line)
    return safe("\n".join(lines))


def step_text(step, blind, *, duration=False):
    label = f"Schritt {step['steps']}"
    if blind or not step.get("last"):
        return label
    last = safe(step["last"]).replace("`", "'")
    last = {"Writing":"Schreibt", "Thinking":"Denkt nach", "Editing files":"Bearbeitet Dateien"}.get(last, last)
    label += f" · `{last}`"
    if duration:
        label += f" · seit {step['quiet']} s"
    return label


def secret_notice(data):
    scan = data.get("secrets")
    if not scan:
        return ""
    kinds = {"private key": "privater Schlüssel", "URL password": "Passwort in URL",
             "literal credential": "fest eingetragene Zugangsdaten"}
    labels = {"question": "Frage", "quote": "Zitat", "opposing quote": "Gegenposition",
              "history": "Verlauf", "prompt": "Anfrage", "criterion": "Kriterium",
              "material": "Material", "export": "Export", "pull request": "Pull Request",
              "task": "Auftrag", "criteria": "Kriterien", "scope": "Umfang", "command": "Befehl", "role": "Rolle",
              "Follow-up": "Folgefrage", "Decision": "Beschluss", "Evidence": "Beleg", "Remaining objection": "Offener Einwand"}
    if not scan["count"]:
        # One short line, or nobody reads the warning.
        return "Keine bekannte Form von Zugangsdaten gefunden." + (
            " Aus der Git-Historie nur den mitgelieferten Diff geprüft." if scan["committed"] else "") + "\n"
    places = "1 Stelle" if scan["count"] == 1 else f"{scan['count']} Stellen"
    lines = [f"**Warnung · Mögliche Zugangsdaten an {places}**"]
    for place in scan["places"]:
        path, kind = place["file"], place["kind"]
        lines.append(safe(f"{labels.get(path,path)}:{place['line']} {kinds.get(kind,kind)}"))
    if scan["committed"]:
        lines.append("Aus der Git-Historie wird nur der mitgelieferte Diff geprüft.")
    lines.append("Nur bekannte Formen werden erkannt, daher ist eine fehlende Warnung kein Beweis.")
    return "\n".join(lines) + "\n"


def model_note(job):
    run = job.get("native") or {}
    if not run.get("family_mismatch"):
        return ""
    return "Warnung: andere Modellfamilie · " + ", ".join(run["models"])


def coverage_text(item):
    coverage = item.get("coverage") or {}
    if not coverage:
        return "Kein Prüfumfang angegeben."
    remaining = coverage.get("not_checked", "nicht angegeben")
    if remaining == "nothing":
        remaining = "nichts"
    return (f"Geprüft: {coverage.get('checked', 'nicht angegeben')}\n"
            f"Nicht geprüft: {remaining}")


def details(job):
    lines = [model_note(job)]
    if job.get("sources"):
        lines.append("Nur für diese Nachricht · " + ", ".join(s["label"] for s in job["sources"]))
    if (job.get("native") or {}).get("compacted"):
        lines.append("Sitzung komprimiert.")
    # The answer itself ends with its coverage. Only a missing one needs a word.
    if job.get("coverage") == {}:
        lines.append(coverage_text(job))
    point = job.get("point") or {}
    other = point.get("against")
    if other:
        lines.append(f"P{point['number']} · {point['author'].upper()} Absatz {point['paragraph']} "
                     f"und {other['author'].upper()} Absatz {other['paragraph']}")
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
        return "Im Raum mit z nach den Antworten eine Gruppe speichern."
    hint = ("Mit `!glad group Name | Frage` ein neues Gespräch starten. Ein Modell nur für diesen Start tauschen: "
            "`!glad group Name H=anbieter:modell:effort | Frage`. Die gespeicherte Gruppe bleibt unverändert, "
            "dauerhaft ändern nur im Terminal.")
    if bridge.projects:
        project = next(iter(bridge.projects))
        hint += (f" Für unabhängige Git-Reviews: `!glad group-review {project} Name | Frage`. "
                 "Alle Gruppenmitglieder erhalten eine Git-Kopie mit Historie. Weitere Projekte: !glad repos.")
    return safe("\n".join(rows + [hint]))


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


def preview(bridge, root, view, op, text, say, post, signature):
    """Show the paragraph the engine pinned for this thread. It keeps the pin,
    its deadline and what must stay unchanged until the question is sent."""
    thread = ("--thread", bridge.thread(root))
    origin = ("--origin", post["id"] + ":" + signature(post))
    room = view["id"]
    if op == "quote" and text.startswith("+ ") and not request(bridge, root, view, post):
        say("Bitte zuerst einen Absatz auswählen und die Vorschau abwarten.")
        return
    pin = (bridge.call("cite", "set", *thread, *origin, room, "--", text) if op == "quote" else
           bridge.call("cite", "switch", *thread, *origin, "--material", op, room, *(["--", text] if text else [])))
    def refuse(why):
        bridge.call("cite", "drop", *thread)
        say(safe(why))
    why = pin.get("refused")
    if why == "recipient":
        refuse("Eindeutige Rolle wählen. " + ", ".join(f"{p['seat'].upper()} · {p['name']}" for p in pin["people"])
               + ". Beispiel `!glad quote A 2.1`.")
    elif why:
        refuse({"same": "Für die Gegenposition bitte einen anderen Absatz wählen.",
                "answer": "Nur bereits im Chat veröffentlichte Antworten können zitiert werden.",
                "paragraph": "Absatz fehlt. Mit `!glad quote A 2.1` den ersten Absatz von Antwort 2 ansehen.",
                "no_source": "Kein Originalcode in diesem Raum. Starte ein Git-Review mit einem freigegebenen Projekt.",
                "none": "Zuerst einen veröffentlichten Absatz mit `!glad quote A 2.1` auswählen.",
                "stale": "Vorschau veraltet. Bitte erneut mit !glad quote auswählen."}.get(
                    why, "Derzeit keine Einzelfrage möglich. Mit `!glad status` prüfen."))
    if why:
        return
    source = view["jobs"][pin["answer"] - 1]
    # Only this channel knows which answers its readers have seen.
    other = pin.get("against")
    if not published(bridge, source) or (other and not published(bridge, view["jobs"][other["answer"] - 1])):
        refuse("Nur bereits im Chat veröffentlichte Antworten können zitiert werden.")
        return
    body = preview_text(bridge, view, pin)
    if len(body) > 3800:
        refuse("Absatz zu lang für die Vorschau. Bitte im Terminal auswählen.")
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
        comparison = (f"\n\n**Gegenposition · Antwort {other['answer']} · {name(second)} · Absatz {other['paragraph']}**\n"
                      + "\n".join("> " + s for s in other["excerpt"].splitlines())
                      + "\nWelche Aussage hält den Belegen stand? Auch beide können scheitern.")
    else:
        comparison = "\nOhne Gegenposition wird versucht, die Aussage zu widerlegen. Mit `!glad quote + 2.1` einen zweiten Absatz wählen."
    body = (
        f"**Antwort {pin['answer']} · {name(source)} · Absatz {pin['paragraph']} von {pin['of']}**\n"
        + "\n".join("> " + s for s in pin["excerpt"].splitlines())
        + comparison
        + f"\n\nNur **{role}** antwortet. {'Beide Rollen und der private Thread lesen mit.' if len(view['participants'])==2 else 'Die Antwort erscheint im privaten Thread.'}\n"
        + "Mit `!glad ask Frage` im Thread senden oder `!glad cancel`. "
        "Andere Stelle mit `!glad quote Rolle Antwort.Absatz`."
    )
    body += ("\nDieser Platz nutzt seine bestehende Sitzung mit eigenem Verlauf." if person.get("session") else "")
    body += "\n`!glad fresh Frage` prüft unabhängig mit demselben Profil, ohne Sitzungsverlauf oder Rolle."
    if bridge.conversation:
        body += " Eine normale Nachricht in diesem Thread stellt die Frage direkt."
    scope = "Originalcode am Commit " + pin["revision"] if pin["material"] == "original" else "Nur das Argument im Auszug"
    if other and pin["material"] != "original":
        scope = "Nur die beiden Aussagen"
    body += f"\n{scope} · {pin['profile'] or 'Sitzung'}. Keine weiteren Anhänge."
    if view.get("purpose") == "review":
        body += "\nWechsel mit `!glad original Rolle` oder `!glad argument Rolle`."
    if question:
        body += f"\nBisherige Frage mit `!glad ask` erneut stellen oder eine neue angeben.\n> {question.replace(chr(10), chr(10)+'> ')}"
    return secret_notice(pin) + body


def request(bridge, root, view, question):
    """The pinned paragraph, if the engine still holds it and its post is unchanged."""
    pin = bridge.call("cite", "show", "--thread", bridge.thread(root))
    if pin.get("refused") or pin["room"] != view["id"]:
        return None
    if any(not published(bridge, view["jobs"][item["answer"]-1]) for item in (pin, pin.get("against")) if item):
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
