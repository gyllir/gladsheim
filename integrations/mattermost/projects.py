"""A link proposes an allowlisted source. Only an approved snapshot starts work."""

import json
import re
import subprocess
import time

import addressing
import sources
from transport import Blocked

SLUG = re.compile(r"[A-Za-z0-9][A-Za-z0-9-]{0,38}/[A-Za-z0-9_.-]{1,100}")


def offer(bridge, p, root, room, name, say, signature, *, detailed):
    """Availability is a channel property. A checkout belongs to one review."""
    sources.refresh(bridge)
    body = sources.inventory(bridge)
    if name and name not in bridge.projects:
        say(body + "\nDieses Projekt ist nicht freigegeben.")
        return
    try:
        detail, active = bridge.context(room, detailed=detailed)
    except (Blocked, OSError, subprocess.SubprocessError):
        say(body + "\nAktueller Gesprächskontext nicht verfügbar. Kein Modell gestartet.")
        return
    body += "\n\n" + detail
    if not bridge.projects or (active and not name):
        if active and bridge.projects:
            body += "\nAnderes Repo mit `!glad context NAME` auswählen."
        say(body)
        return
    saved = bridge.one("SELECT data FROM proposals WHERE root=?", root)
    ticket = json.loads(saved) if saved else {}
    if saved and not ticket.get("attach"):
        say(body + "\nEin Review-Vorschlag ist offen. Mit `!glad refresh` anzeigen oder mit `!glad cancel` verwerfen.")
        return
    if saved and not name:
        if 0 < deadline(bridge,ticket) < int(time.time()*1000):
            say(body + "\nAuswahl abgelaufen. Mit `!glad refresh` erneuern.")
        elif ticket.get("ready"):
            say(body + f"\n**{ticket['name']}** ist für deine nächste Frage {scope_hint(ticket)} ausgewählt. "
                "Mit `!glad cancel` abwählen.")
        elif ticket.get("attach") and not ticket.get("pin"):
            say(body + "\nAntworte mit der Nummer des Projekts.")
        else:
            say(body + "\nDieser Thread hat einen Vorschlag. Mit `!glad refresh` erneut anzeigen.")
        return
    if len(bridge.projects) > 1 and not name:
        data = dict(origin=p["id"], stamp=signature(p), room=room, remote=False,
                    attach=True, names=list(bridge.projects))
        bridge.db.execute("INSERT INTO proposals VALUES(?,?)", (root,json.dumps(data)))
        say(body + "\nFür ein Review in diesem Thread die Nummer wählen, z. B. `!glad pick 1`."
            + (" Die Zahl allein genügt." if bridge.conversation else ""))
        return
    name = name or next(iter(bridge.projects))
    prepare(bridge,p,root,room,"attach",name,say,signature,prefix=body + "\n\n")


def current_topic(bridge):
    # A private one-shot consultation must never redirect plain channel messages.
    return bridge.one("SELECT root FROM rooms WHERE room NOT IN (SELECT room FROM asides) ORDER BY rowid DESC LIMIT 1")


def selection_current(bridge,ticket):
    return (int(time.time()*1000) <= deadline(bridge,ticket)
            and (not ticket.get("reaction") or bridge.channel.approval(ticket["preview"]) == ticket.get("ready")))


def channel_selection(bridge):
    """Only a new, explicitly channel-scoped approval can redirect a channel post."""
    topic = current_topic(bridge)
    for root, data in bridge.db.execute(
        "SELECT root,data FROM proposals WHERE json_extract(data,'$.channel')=1 ORDER BY rowid DESC"
    ):
        ticket = json.loads(data)
        if ticket["topic"] != topic or not ticket.get("pin") or not ticket.get("attach"):
            continue
        if ticket.get("ready"):
            return root
        # The owner may have checked the box and sent the question between polls.
        if bridge.one("SELECT 1 FROM previews WHERE post=? AND NOT consumed",ticket["preview"]):
            if bridge.channel.approval(ticket["preview"]) is not None:
                return root
    return None


def renewal(bridge, thread=None):
    """A pending renewed question belongs to its original topic, never to older threads."""
    topic = current_topic(bridge)
    for root, data in bridge.db.execute(
        "SELECT root,data FROM proposals WHERE json_extract(data,'$.renewal') IS NOT NULL ORDER BY rowid DESC"
    ):
        ticket = json.loads(data)
        if ticket.get("channel") and ticket.get("topic")==topic and thread in (None,root):
            return root,ticket
    return None


def pending_notice(bridge, ticket):
    pin = ticket.get("pin") or {}
    title = f"**{ticket['name']}**"
    if pin:
        title += " · `"+pin["revision"][:12]+"`"
    if ticket.get("renewal"):
        action = ("Bestätige die Vorschau dort mit ✅." if pin and selection_current(bridge,ticket)
                  else "Erneuere die Vorschau dort mit `!glad refresh`.")
        return (f"{title} · Die Frage im ursprünglichen Projektthread wartet auf Freigabe. {action} "
                "Im Kanal oder im ursprünglichen Thread mit `!glad cancel` abbrechen. "
                "Diese Nachricht wurde an kein Modell gesendet.")
    where = "im Kanal oder im Auswahlthread" if ticket.get("channel") else "hier im Thread"
    return (f"{title} ausgewählt. Stelle deine nächste Frage {where}. "
            "Mit `!glad w20 Frage` würfeln oder mit `!glad cancel` abwählen. Noch kein neuer Checkout.")


def expired_choice(bridge, selected):
    """Offer the *new* channel question for approval. Never replay a past post.

    Older cards were thread-only. They can suggest a project once after
    expiry in the same topic, but can never authorize a channel send.
    """
    topic = current_topic(bridge)
    for root,data in bridge.db.execute(
        "SELECT root,data FROM proposals WHERE json_extract(data,'$.ready') IS NOT NULL ORDER BY rowid DESC"
    ):
        ticket = json.loads(data)
        if selected and selected != root:
            continue
        if not ticket.get("attach") or ticket.get("origin") != root or ticket.get("name") not in bridge.projects:
            continue
        if ticket.get("channel"):
            if ticket.get("topic") != topic:
                continue
        elif ticket.get("discussion") or not topic or bridge.one("SELECT topic FROM links WHERE root=?",root) != topic:
            continue
        if 0 < deadline(bridge,ticket) < int(time.time()*1000) <= deadline(bridge,ticket,"renewable"):
            return root,ticket["name"]
    return None


def scope_hint(ticket):
    return "im Kanal oder hier im Thread" if ticket.get("channel") else "hier im Thread"


def reply_action(bridge, root, question):
    """An ignored context offer must not take over an existing conversation."""
    saved = bridge.one("SELECT data FROM proposals WHERE root=?",root)
    ticket = json.loads(saved) if saved else {}
    if not ticket.get("attach"):
        return "next"
    passive = ticket.get("room") and ticket.get("origin") != root and not ticket["remote"]
    if ticket.get("names"):
        if question.isascii() and question.isdigit():
            return "pick"
        return "next" if passive else "choose"
    if passive and not ticket.get("ready"):
        post = ticket.get("preview")
        if not post or bridge.channel.approval(post) is None:
            return "next"
    return "use"


def github_alias(spec):
    """A pinned URL is only an alias. It must never trigger a public lookup."""
    return spec.get("github_snapshot", spec.get("github_pinned", spec.get("github")))


def unavailable(projects, *, first):
    reason = ("Quelle nicht freigegeben. " if first else "Der Link allein gibt den Modellen keinen Lesezugriff. ")
    return (reason + ("Hier sind nur diese Projekte eingerichtet: " + ", ".join(projects) + ". "
                      if projects else "In diesem Kanal ist kein Git-Projekt eingerichtet. ")
            + "Der Betreiber muss auf dem Rechner der Engine eine lokale Kopie und den gewünschten Commit freigeben. "
              "Bei einem privaten Repository kann er den Link diesem Stand zuordnen. "
              "Die Anfrage bleibt im ursprünglichen Thread. Dort nach der Einrichtung mit "
              "`!glad refresh` die Vorschau öffnen oder mit `!glad cancel` verwerfen. "
              "Kein Checkout, kein Modellaufruf.")


def explain(bridge, root, msg):
    """Only explain a refusal in its thread or directly after a channel request."""
    channel_post = msg == root
    if channel_post:
        # The current post has already been inserted into inbox by the serial poller.
        root = bridge.one("SELECT id FROM inbox ORDER BY rowid DESC LIMIT 1 OFFSET 1")
    data = bridge.one("SELECT data FROM proposals WHERE root=?", root)
    if not data:
        return
    ticket = json.loads(data)
    if not ticket.get("unavailable") or (channel_post and ticket["origin"] != root):
        return
    if bridge.projects:
        return ("Für diese Anfrage fehlte die Projektfreigabe. Mit `!glad refresh` im ursprünglichen "
                "Thread prüfen, ob der Betreiber den Zugriff inzwischen eingerichtet hat. Kein Modellaufruf.")
    return unavailable(bridge.projects, first=False)


def candidates(slugs, projects):
    allowed = {
        github_alias(spec).lower(): key
        for key, spec in projects.items()
        if github_alias(spec)
    }
    return [allowed[slug] for slug in slugs if slug in allowed]


def missing(bridge, spec):
    """Whether this public commit still needs its first download."""
    return bridge.call("github-snapshot",spec["github_snapshot"],"--repo",spec["path"],
                       "--revision",spec["revision"],"--reserve-mib",str(spec["reserve_mib"]))["download"]


def deadline(bridge, ticket, kind="valid"):
    """When a shown card ends, by the engine's own period. Zero without a card."""
    created = bridge.one("SELECT created FROM previews WHERE post=?", ticket.get("preview"))
    seconds = (ticket.get("pin") or {}).get(kind)
    return created + seconds*1000 if created and seconds else 0


MATERIAL_ERROR = ("Quelle nicht verfügbar. Für öffentliche GitHub-Issues und Pull Requests den vollständigen "
                  "Link prüfen. Bei privaten oder fehlenden Einträgen bitte den Text einfügen. "
                  "Alle Quellen zusammen dürfen höchstens 64 KiB haben. Nichts gesendet.")


def material_summary(pin):
    lines = []
    for item in pin.get("material", []):
        when = item.get("snapshot", "").removeprefix("Snapshot ")
        lines.append(f"Quelle · `{item['label']}` · {item['bytes']} Bytes"
                     + (f" · Stand {when}" if when else "") + f" · SHA-256 `{item['sha256']}`\n")
    return "".join(lines)


def preview(bridge, root, name, request, *, live, before, base=None, template=None, criteria=None,
            test=False, issues=(), files=None):
    """The engine resolves commit, recipients and limits and binds one approval to them."""
    pin = bridge.call("offer","preview","--scope","mm:"+root,
                      "--source",json.dumps(bridge.projects[name],sort_keys=True),
                      *(arg for url in issues for arg in ("--issue",url)),
                      *(["--files"] if files else []),
                      *(["--base",base] if base else []),
                      *(["--template",template] if template else []),
                      *(["--criteria",criteria] if criteria else []),
                      *(["--test"] if test else []),
                      *(["--live"] if live else []),
                      *(["--before",json.dumps(before)] if before else []),"--",request,
                      **({"files":files} if files else {}))
    return dict(pin,name=name)


def take(bridge, root, pin, request, *flags):
    """Everything shown is compared again by the engine. Returns its refusal, if any."""
    return bridge.call("offer","take","--scope","mm:"+root,
                       "--source",json.dumps(bridge.projects.get(pin["name"]),sort_keys=True),
                       "--pin",json.dumps(pin),*flags,"--",request).get("refused")


def verify_posts(bridge, ticket, root, destination, p, row, vote, signature):
    """A download takes a while. Question, card and check mark must still stand."""
    bridge.checked(destination,p["id"],signature(p))
    bridge.checked(root,ticket["origin"],ticket["stamp"])
    bridge.checked(root,ticket["trigger"],ticket["trigger_stamp"])
    if ticket.get("approval_post"):
        bridge.checked(root,ticket["approval_post"],ticket["approval_stamp"])
    post = ticket["preview"]
    card = bridge.channel.get(post)
    if (signature(card)!=row[0] or card["root_id"]!=root or card["user_id"]!=bridge.channel.bot
            or (ticket.get("channel") and current_topic(bridge)!=ticket["topic"])
            or (vote is not None and bridge.channel.approval(post)!=vote)):
        raise Blocked("Approval changed")


def prepare(bridge, p, root, room, op, question, send, signature, reaction=None, *, prefix=''):
    """Keep the original post by reference. A new approval never reuses a stale preview."""
    def say(text):
        return send(prefix + text)

    db = bridge.db
    saved = bridge.one("SELECT data FROM proposals WHERE root=?", root)
    ticket = json.loads(saved) if saved else None
    if op == "cancel":
        db.execute("UPDATE previews SET consumed=1 WHERE root=?", (root,))
        bridge.approvals.withdraw(f"mm:{root}")
        sources.cancel(bridge, root)
        db.execute("DELETE FROM proposals WHERE root=?", (root,))
        say(
            "Vorschlag verworfen. Das Gespräch bleibt erhalten."
            if ticket
            else "Kein offener Vorschlag."
        )
        return
    if op == "back":
        if bridge.one("SELECT id FROM pending WHERE root=?", root):
            say("Die Runde läuft. Erst abschließen oder mit !glad stop beenden.")
            return
        if db.execute("DELETE FROM review_threads WHERE root=?", (root,)).rowcount:
            db.execute("DELETE FROM proposals WHERE root=?", (root,))
            say("Zurück im Gespräch. Das Review bleibt im Terminal verfügbar.")
        else:
            say("Kein übergeordnetes Gespräch.")
        return
    if bridge.one(
        "SELECT id FROM pending JOIN active_threads USING(root) WHERE room=?", room
    ):
        say(
            "Die aktuelle Runde läuft. Warte auf die Antworten, bevor du das Projekt wechselst."
        )
        return
    if op in ("renew-d20","renew-next"):
        ticket = dict(origin=root,stamp=signature(p),room=None,remote=False,name=question,
                      channel=True,topic=current_topic(bridge),discussion=True,
                      renewal="d20" if op=="renew-d20" else "round-robin")
    elif op == "attach":
        ticket = dict(origin=p["id"], stamp=signature(p), room=room, remote=False,
                      attach=True, name=question)
    elif op in ("source", "link"):
        origin = p
        # An explicit reply can recover a rejected root from before proposals
        # were retained. Never scan old messages or launch a review on recovery.
        if op == "link" and not question and p.get("root_id"):
            origin = bridge.channel.get(root)
            if (not bridge.links(origin.get("message", "")) or origin.get("type")
                    or origin.get("edit_at") or origin.get("delete_at") or origin.get("file_ids")
                    or origin.get("props", {}).get("from_webhook")):
                say("Im ersten Beitrag fehlt ein unveränderter GitHub-Link. Bitte als neue Anfrage senden.")
                return
        ticket = dict(
            origin=origin["id"], stamp=signature(origin), room=room, remote=op == "link"
        )
        if op == "source":
            ticket["name"] = question.split()[0] if question else ""
        db.execute("DELETE FROM proposals WHERE root=?", (root,))
    elif not ticket or ticket["room"] != room:
        say(
            "Kein aktueller Vorschlag. Teile einen freigegebenen Link oder nutze !glad source NAME Frage."
        )
        return
    original = bridge.channel.get(ticket["origin"])
    if signature(original) != ticket["stamp"]:
        if ticket.get("attach") or ticket.get("renewal"):
            db.execute("DELETE FROM proposals WHERE root=? AND data=?", (root,saved))
            say("Die Auswahl wurde bearbeitet. Kein Start. Bitte mit !glad repos neu auswählen.")
            return
        if op!="refresh":
            say("Die ursprüngliche Frage wurde bearbeitet. Kein Start. Mit !glad refresh die Änderung als Entwurf prüfen.")
            return
        words=original["message"].strip().split(None, 3)
        if (original.get("file_ids") or original.get("type") or original.get("props",{}).get("from_webhook")
                or (not ticket["remote"] and (words[:2] not in (["!glad","source"],["!glad","project"]) or len(words)<3))):
            say("Quelle nicht mehr eindeutig. Mit !glad source NAME Frage neu vorschlagen.")
            return
        ticket["stamp"]=signature(original)
        if not ticket["remote"]:
            ticket["name"]=words[2]
    bridge.checked(root, ticket["origin"], ticket["stamp"])
    text = original["message"].strip()
    base = template = criteria = None
    test = False
    issues = []
    if "args" in ticket:
        if op != "start":
            say("Bitte die Frage mit den Quellen neu senden.")
            return
        names, request = [None], text[-ticket["length"]:]
    elif ticket.get("renewal"):
        names = [ticket["name"]] if ticket["name"] in bridge.projects else []
        request = re.sub(r"^!glad\s+(?:next|w20|d20)\s+", "", text, flags=re.I)
        if not request or len(request.encode())>8192 or request == "-":
            say("Bitte eine Frage mit höchstens 8192 UTF-8-Bytes stellen.")
            return
    elif ticket.get("attach") and not ticket["remote"]:
        names = ticket.get("names") or [ticket["name"]]
        if ("names" in ticket and names != list(bridge.projects)) or any(name not in bridge.projects for name in names):
            db.execute("DELETE FROM proposals WHERE root=? AND data=?", (root,saved))
            say("Projektliste geändert. Mit !glad repos neu anzeigen.")
            return
        request = ""
    elif ticket["remote"]:
        if text.split(None, 1)[:1] == ["!glad"]:
            text = re.sub(r"^!glad\s+(?:link\s+)?", "", text, flags=re.I)
        heard = bridge.call("intent", "--", text)
        names = candidates(heard["links"], bridge.projects)
        request = heard["rest"]
        if heard["provide"]:
            ticket["attach"] = True
    else:
        names = [ticket["name"]] if ticket["name"] in bridge.projects else []
        request = text.split(None, 3)[3] if len(text.split(None, 3)) == 4 else ""
        while request:
            fields = request.split(None, 2)
            if fields[0] == "--issue":
                if len(fields) != 3:
                    say("Beispiel `!glad source NAME --issue URL Frage`.")
                    return
                issues.append(fields[1])
                request = fields[2]
            elif fields[0] == "--test":
                test = True
                request = request[len("--test"):].strip()
            elif fields[0] == "--base":
                if base or len(fields) < 2 or fields[1].startswith("-"):
                    say("Beispiel `!glad source NAME --base main Frage`.")
                    return
                base = fields[1]
                request = fields[2] if len(fields) == 3 else ""
            elif fields[0] == "--criteria":
                match = re.match(r'--criteria\s+(?:"([^"]+)"|([^"\s]+))(?=\s|$)', request)
                if criteria or not match or (match[1] or match[2]).startswith("-"):
                    say('Kriterien angeben, z. B. --criteria "Alle Tests bestehen".')
                    return
                criteria = match[1] or match[2]
                request = request[match.end():].strip()
            elif fields[0] == "--template":
                match = re.match(r'--template\s+(?:"([^"]+)"|([^"\s]+))(?=\s|$)', request)
                if template or not match or (match[1] or match[2]).startswith("-"):
                    say('Eine Vorlage angeben, z. B. `!glad source NAME --template "Requirements and rules" Frage`.')
                    return
                template = match[1] or match[2]
                request = request[match.end():].strip()
            else:
                break
    if not names:
        # Keep a reference to the original post, never an old approval or its contents.
        waiting = {k: ticket[k] for k in ("origin", "stamp", "remote", "room", "name") if k in ticket}
        waiting["unavailable"] = True
        db.execute("INSERT OR REPLACE INTO proposals VALUES(?,?)", (root, json.dumps(waiting)))
        if ticket["remote"]:
            if not sources.offer(bridge, root, ticket["origin"], text):
                say("Ich prüfe die Links ohne Zugangsdaten des Rechners. Die Vorschläge folgen hier. "
                    "Noch kein Checkout und kein Modellaufruf.")
            return
        say(unavailable(bridge.projects, first=True))
        return
    ticket.pop("unavailable", None)
    if not ticket.get("attach") and not request and room:
        request = bridge.call("show", room)["question"]
    if not request and not ticket.get("attach"):
        request = "Prüfe diesen Commit."
    if len(request.encode()) > 8192 or request == "-":
        say("Bitte eine kürzere Frage stellen (maximal 8192 UTF-8-Bytes).")
        return

    def save():
        db.execute(
            "INSERT OR REPLACE INTO proposals VALUES(?,?)", (root, json.dumps(ticket))
        )

    if op in ("start", "use"):
        if ticket.get("channel") and (not bridge.conversation or ticket["topic"] != current_topic(bridge)):
            say("Das aktuelle Gespräch hat gewechselt. Kein Start. Mit !glad repos erneut auswählen.")
            return
        pin = ticket.get("pin")
        key = ticket.get("code")
        if not pin or not key or (op == "start" and question != key):
            say("Diese Freigabe passt nicht zur aktuellen Vorschau. Kein Start. "
                "Mit !glad refresh den Entwurf in diesem Thread anzeigen.")
            return
        row=db.execute("SELECT stamp,created FROM previews WHERE post=? AND root=? AND code=? AND consumed=?",
                       (ticket["preview"],root,key,int("ready" in ticket))).fetchone()
        vote = reaction
        when = reaction if reaction is not None else p["create_at"]
        if op == "use":
            if not ticket.get("attach") or not question or len(question.encode()) > 8192 or question == "-":
                say("Bitte eine Frage mit höchstens 8192 UTF-8-Bytes stellen.")
                return
            # A reaction and the first question can arrive in the same poll.
            at = ticket.get("ready")
            if not at or ticket.get("reaction"):
                vote = bridge.channel.approval(ticket["preview"])
                if at and at != vote:
                    say("Freigabe zurückgezogen oder geändert. Kein Start. Mit !glad refresh erneut auswählen.")
                    return
                at = vote
            elif ticket.get("approval_post"):
                try:
                    bridge.checked(root, ticket["approval_post"], ticket["approval_stamp"])
                except Blocked:
                    say("Freigabe geändert. Kein Start. Mit !glad refresh erneut auswählen.")
                    return
            if not row:
                say("Auswahl abgelaufen. Mit !glad refresh erneut auswählen.")
                return
            if not at or not row[1] <= at <= when:
                say("Zuerst das Repo mit ✅ auswählen. Keine Frage gesendet.")
                return
        if not row or not row[1] <= when <= int(time.time()*1000)+30000 or int(time.time()*1000)>deadline(bridge,ticket):
            say("Freigabe abgelaufen. Im Kanal mit !glad repos neu auswählen. Kein Start."
                if ticket.get("channel") else "Freigabe abgelaufen. !glad refresh zeigt deine Frage als Entwurf. Kein Start.")
            return
        try:
            bridge.checked(root,ticket["trigger"],ticket["trigger_stamp"])
            display=bridge.channel.get(ticket["preview"])
            if signature(display)!=row[0] or display["root_id"]!=root or display["user_id"]!=bridge.channel.bot:
                raise Blocked("preview changed")
        except Blocked:
            say("Vorschau fehlt oder wurde geändert. Mit !glad refresh neu prüfen.")
            return
        spec = bridge.projects.get(pin.get("name"))
        destination = p.get("root_id") or p["id"]
        if destination != root and not (op == "use" and ticket.get("channel") and destination == p["id"]):
            raise Blocked("Wrong conversation for this selection")
        bridge.checked(destination, p["id"], signature(p))
        bridge.checked(root, ticket["origin"], ticket["stamp"])
        if ticket.get("ready") and op != "use":
            say("Bereits ausgewählt. Antworte in diesem Thread mit deiner Frage.")
            return
        if not ticket.get("ready") and not db.execute("UPDATE previews SET consumed=1 WHERE post=? AND NOT consumed AND EXISTS "
                          "(SELECT 1 FROM proposals WHERE root=? AND data=?)",
                          (ticket["preview"], root, saved)).rowcount:
            return
        if "args" in ticket:
            if not db.execute("DELETE FROM proposals WHERE root=? AND data=?", (root,saved)).rowcount:
                return
            try:
                verify_posts(bridge,ticket,root,destination,p,row,vote,signature)
                bridge.start_material(ticket,original,root,p,say)
            except (Blocked,OSError,ValueError,subprocess.SubprocessError):
                say("Start nicht bestätigt. Bitte vor einem neuen Versuch den Stand prüfen.")
            return
        selecting = ticket.get("attach") and op == "start"
        try:
            refused = ("changed" if pin["name"] not in names else
                       take(bridge, root, pin, request, *(["--selected"] if ticket.get("ready") else []),
                            *(["--hold"] if selecting else [])))
            if not refused and ("acquire" in pin or "material" in pin) and not selecting:
                verify_posts(bridge,ticket,root,destination,p,row,vote,signature)
        except (Blocked,OSError,ValueError,subprocess.SubprocessError) as error:
            detail = error.describe() if hasattr(error,"describe") else "Quelle oder Freigabe nicht mehr bestätigt. Kein Modell gestartet."
            say(detail+" Mit !glad refresh erneut prüfen.")
            return
        if refused:
            say({"changed": "Quelle, Frage, Vorlage oder Empfänger geändert. Mit !glad refresh erneut prüfen.",
                 "source": "Die freigegebene Git-Kopie ist nicht verfügbar. Kein Modell gestartet. "
                           "Betreiber informieren und danach mit !glad refresh erneut prüfen."}.get(
                refused, "Freigabe abgelaufen, verbraucht, zurückgezogen oder Inhalt geändert. Kein Start. "
                         "Mit !glad refresh neu prüfen."))
            return
        if ticket.get("attach") and op == "start":
            ticket["ready"] = when
            ticket["reaction"] = reaction is not None
            if reaction is None:
                ticket.update(approval_post=p["id"], approval_stamp=signature(p))
            if ticket.get("channel"):
                # Replacing a selection never allows an older choice to reappear.
                db.execute("DELETE FROM proposals WHERE root!=? AND json_extract(data,'$.channel')=1",(root,))
            save()
            hint = "deiner Frage" if bridge.conversation else "`!glad next Frage`"
            say(f"**{pin['name']}** ausgewählt. Antworte {scope_hint(ticket)} mit {hint}. "
                "Noch kein Modell gestartet. Abbrechen mit `!glad cancel`.")
            return
        if not db.execute("DELETE FROM proposals WHERE root=? AND data=?", (root,saved)).rowcount:
            return
        ticket["selection_root"] = root
        ticket["asked"] = request
        if pin["choice"].get("criteria_digest"):
            ticket["criteria"] = criteria
        return spec["path"], pin, question if op == "use" else request, ticket
    if op == "refresh":
        prior = ticket.get("pin", {}).get("name")
        if prior in names:
            op = "pick"
            question = str(names.index(prior) + 1)
    if op == "pick":
        if (
            not question.isascii()
            or not question.isdigit()
            or len(question) > 3
            or not 1 <= int(question) <= len(names)
        ):
            say("Bitte mit !glad pick und der Nummer auswählen.")
            return
        name = names[int(question) - 1]
    elif len(names) > 1:
        save()
        say(
            "Welches Projekt? "
            + " · ".join(f"{i} {name}" for i, name in enumerate(names, 1))
            + "\n!glad pick 1 oder !glad pick 2 · !glad cancel"
        )
        return
    else:
        name = names[0]
    if ticket.get("attach"):
        ticket["name"] = name
        ticket.pop("names", None)
        # Bind scope in the preview itself. Existing thread-only receipts never widen.
        ticket["discussion"] = True
        ticket["channel"] = (bridge.conversation and ticket["origin"] == root
                             and not bridge.one("SELECT 1 FROM rooms WHERE root=?",root))
        ticket["topic"] = current_topic(bridge)
        for key in ("ready", "approval_post", "approval_stamp", "reaction"):
            ticket.pop(key, None)
    previous=ticket.pop("pin", None)
    save()
    files = []
    if original.get("file_ids"):
        files, errors = bridge.channel.files(original)
        if errors:
            say("\n".join(errors) + "\nNichts gesendet.")
            return
        bridge.checked(root,ticket["origin"],ticket["stamp"])
    try:
        pin = preview(bridge, root, name, request, live=ticket["remote"], before=previous, base=base,
                      template=template, criteria=criteria, test=test, issues=issues, files=files)
    except (Blocked, OSError, subprocess.SubprocessError) as error:
        if hasattr(error,"describe"):
            say(error.describe() + f" Mit !glad pick {names.index(name)+1} erneut prüfen.")
            return
        if issues or files:
            say(MATERIAL_ERROR)
            return
        if test and "needs native clients" in getattr(error,"detail",""):
            say("Der Projekttest braucht native Clients. Die Engine mit `--enable-native` starten.")
            return
        if test and "source allow" in getattr(error,"detail",""):
            say(f"Projekttest fehlt. Am Rechner freigeben mit `gladsheim source allow {name} --profile PROFIL --profile PRÜFER -- BEFEHL`.")
            return
        if template:
            say("Vorschau nicht möglich. Prüfe den Namen der Vorlage, die Rollen für A und B und das Projekt. Nichts gestartet.")
            return
        if base:
            say("Vorschau der Änderung nicht möglich. Lokales Projekt, Basis und Profile prüfen. Nichts gestartet.")
            return
        say(
            f"Quelle {name} nicht verfügbar. Zugriff, lokalen Git-Stand und Profile prüfen. "
            f"Frage bleibt erhalten. !glad pick {names.index(name) + 1} wiederholt die Prüfung. !glad cancel"
        )
        return
    bridge.checked(root, ticket["origin"], ticket["stamp"])
    bridge.checked(root, p["id"], signature(p))
    summary = pin.get("shown_request", request).replace("@", "@\u200b").replace("![", "! [")
    summary = "\n".join("> " + line for line in summary.splitlines())
    if len(summary) > 2000:
        summary = summary[:2000] + "… (vollständige Frage im ursprünglichen Beitrag)"
    code = pin["code"]
    delta=""
    if previous:
        changes=[]
        if "revision" in pin["changed"]:
            changes.append("Commit "+previous["revision"][:12]+" → "+pin["revision"][:12])
        if "base" in pin["changed"]:
            changes.append("Basis")
        if "request" in pin["changed"]:
            changes.append("Frage")
        if "test" in pin["changed"]:
            changes.append("Projekttest oder Freigabe")
        if "choice" in pin["changed"]:
            changes.append("Empfänger, Vorlage oder Grenzen")
        delta=("Geändert · "+", ".join(changes) if changes else "Neue Vorschau · bisherige Freigabe ungültig")+"\n"
    source = bridge.projects[name]
    if "acquire" in pin:
        delta += f"GitHub {source['github_snapshot']} · ein Commit ohne frühere Historie. "
        if pin["download"]:
            delta += (f"Erstbezug auf {pin['host']} nach Freigabe bei Start der Frage. Größe unbekannt. "
                      f"{source['reserve_mib']} MiB Reserve, kein Downloadlimit. Die Kopie bleibt dort.\n")
        else:
            delta += "Vorhandene Kopie, kein Download.\n"
    if ticket["remote"] and "github_pinned" in source:
        delta += f"Lokale Kopie von {source['github_pinned']} · festgelegter Commit, kein Abruf von GitHub.\n"
    copy = "Git-Kopie dieses Commits" if "acquire" in pin else "Git-Kopie samt Historie"
    history = "" if "acquire" in pin else "Bei Fragen zu Änderungen erhalten beide bis zu 40 Commit-Titel mit Datum."
    revision = pin["revision"]
    if "base" in pin:
        revision = (f"Basis `{pin['base']}`\nStand `{revision}`\n"
                    "Die Änderung beginnt beim letzten gemeinsamen Commit.")
    if "test" in pin:
        policy=pin["test"]
        mode="ohne Sandbox mit Netzwerk und deinen Rechten" if policy.get("test_unsandboxed") else "in der Sandbox"
        revision += addressing.safe(f"\nProjekttest · {json.dumps(policy['test'],ensure_ascii=False)} · bis zu {policy['test_minutes']} Minuten · {mode}")
    if template:
        roles = pin["choice"]["template"]
        if value := pin["choice"].get("criteria", roles.get("criteria")):
            revision += "\nKriterien · " + addressing.safe(value)
        revision += addressing.safe(f"\nVorlage · {roles['name']} · A {roles['a']} · B {roles['b']}")
    body = delta + (
        f"**Git-Review · {name}**\n{revision}\n{bridge.describe(pin['choice'])}\n"
        f"Frage\n{summary}\n"
        f"Beide erhalten die Frage und je eine {copy}. Kein bisheriger Chatverlauf.\n"
        "Lokale Änderungen bleiben draußen. Gladsheim hält Entwürfe bis zur Freigabe zurück. Betriebssystemzugriffe sind ungeprüft.\n"
        "Zum Start innerhalb von 10 Minuten auf diese Vorschau mit ✅ reagieren. "
        f"Alternativ im Thread `!glad start {code}`. Verwerfen mit !glad cancel."
    )
    if ticket.get("attach"):
        body = delta + (f"{summary}\n" if request else "") + (
            f"**{name} für beide auswählen?** Reagiere mit ✅ und stelle deine Frage {scope_hint(ticket)}.\n"
            f"Beide erhalten deine Frage und je eine {copy}, ohne bisherigen Chat. "
            "Sie antworten nacheinander. Mit `!glad d20 Frage` würfelt ihr die Reihenfolge aus. "
            f"{history}\n"
            f"{bridge.describe(pin['choice'])}\n"
            f"`{pin['revision']}` · 10 Minuten gültig · Ohne Emoji `!glad start {code}`")

    if ticket.get("renewal"):
        order = "W20" if ticket["renewal"] == "d20" else "Reihum"
        body = delta + (f"**Die frühere Auswahl ist abgelaufen. Mit {name} im Kanal fortfahren?**\n"
                f"{summary}\n{bridge.describe(pin['choice'])}\n"
                f"`{pin['revision']}` · {order}\n"
                f"Mit ✅ starten beide im Kanal mit dieser Frage und je einer {copy}, "
                f"ohne alten Chat. {history} "
                f"10 Minuten gültig. Alternativ `!glad start {code}`. Abbrechen mit `!glad cancel`.")
    body = addressing.secret_notice(pin) + material_summary(pin) + body
    card(bridge, root, ticket, pin, p, say, signature, body, prefix)


def card(bridge, root, ticket, pin, p, say, signature, body, prefix=""):
    db, code = bridge.db, pin["code"]
    post=say(body)
    actual=bridge.channel.get(post)
    if (actual["root_id"]!=root or actual["user_id"]!=bridge.channel.bot or actual["message"]!=prefix+body
            or actual.get("edit_at")):
        raise Blocked("unverified preview")
    db.execute("INSERT INTO previews VALUES(?,?,?,?,?,0)",(post,root,code,signature(actual),actual["create_at"]))
    ticket.update(
        code=code,preview=post,
        pin=pin,
        trigger=p["id"],trigger_stamp=signature(p),
    )
    db.execute("INSERT OR REPLACE INTO proposals VALUES(?,?)", (root,json.dumps(ticket)))


def reactions(bridge, signature):
    """The check mark belongs to the exact preview post, including after a restart."""
    db = bridge.db
    now = int(time.time() * 1000)
    # No extra network requests in rooms without open previews. The live
    # channel has one human owner and one service identity.
    db.execute("DELETE FROM previews WHERE created<?", (now - 86400000,))
    rows = db.execute(
        "SELECT post,root,code,created FROM previews WHERE NOT consumed ORDER BY created DESC"
    ).fetchall()
    for post, root, code, created in rows:
        try:
            data = bridge.one("SELECT data FROM proposals WHERE root=?", root)
            current_ticket = json.loads(data) if data else {}
            # A card another preview replaced keeps the usual period for its notice.
            if now > created + 1000*(current_ticket.get("pin") or {}).get("valid", 600):
                db.execute("UPDATE previews SET consumed=1 WHERE post=?", (post,))
                if current_ticket.get("preview")==post and not current_ticket.get("attach"):
                    hint = ("Frage mit Quellen neu senden." if "args" in current_ticket
                            else "Mit !glad refresh den Entwurf erneut prüfen.")
                    bridge.send(root,"expired-"+post,"Vorschau abgelaufen. Kein Start. "+hint)
                continue
            at = bridge.channel.approval(post)
            if at is None:
                continue
            bridge.channel.check()
            current = bridge.one("SELECT data FROM proposals WHERE root=?", root)
            ticket = json.loads(current) if current else {}
            if ticket.get("preview") != post:
                db.execute("UPDATE previews SET consumed=1 WHERE post=?", (post,))
                bridge.send(root,"stale-"+post,"Diese Vorschau wurde ersetzt oder verworfen. Kein Start. Mit !glad refresh den aktuellen Entwurf prüfen.")
                continue
            p = bridge.channel.get(ticket["trigger"])
            room = bridge.one("SELECT room FROM active_threads WHERE root=?",root)

            def notice(text):
                db.execute("UPDATE previews SET consumed=1 WHERE post=?", (post,))
                bridge.send(root, "reaction-"+post, text)

            approved = prepare(bridge,p,root,room,"start",code,notice,signature,reaction=at)
            if approved:
                def progress(text):
                    bridge.update(p["id"],root,signature(p),text,set())
                bridge.start_review(approved,room,root,p,progress)
        except (Blocked,OSError,ValueError):
            # Other threads and pending results must remain usable.
            continue
