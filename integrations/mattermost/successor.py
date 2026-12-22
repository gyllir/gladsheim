"""Continue from a decision in the private channel. The engine builds the
preview, keeps the one-time approval and opens the room; this module translates
`!glad weiter ...`, keeps the approval code out of the channel and gives the new
room its own thread, linked with the decided one in both directions.

The channel never chooses the bridge scope and never releases local content:
only a decision recorded in this channel travels, with its recorded evidence,
objection and follow-up."""
import json

import addressing
import sources
from transport import Blocked

YES = ("ja", "start", "yes")
NO = ("nein", "abbrechen", "cancel", "no")
LABELS = {"Decision": "Beschluss", "Evidence": "Beleg", "Remaining objection": "Offener Einwand",
          "Follow-up": "Folgefrage"}
USAGE = ("`!glad weiter Frage` zeigt eine Vorschau für ein Folgegespräch zu diesem Beschluss. "
         "`!glad weiter ja` startet es in einem neuen Thread, `!glad weiter nein` bricht ab. "
         "`!glad weiter` allein zeigt Ausgang und Folgegespräche.")


def setup(db):
    # The code stays here, on the bridge host. It is never posted.
    db.execute("CREATE TABLE IF NOT EXISTS continuations("
               "root TEXT PRIMARY KEY,room TEXT,args TEXT,code TEXT,question TEXT)")

    # Older approvals have no source proof. Never confirm them after upgrade.
    columns = {r[1] for r in db.execute("PRAGMA table_info(continuations)")}
    for name in ("source", "stamp", "preview"):
        if name not in columns:
            db.execute(f"ALTER TABLE continuations ADD COLUMN {name} TEXT")


def links(bridge, root, room, view, say):
    found = bridge.call("--send-id", "mm-links-"+root, "--channel-origin", bridge.scope, "linked", room)
    lines, elsewhere = [], found.get("elsewhere", 0)

    def thread(item):
        target = bridge.one("SELECT root FROM rooms WHERE room=?", item["id"])
        if not target:
            return None
        try:
            bridge.channel.get(target)
        except Blocked:
            return "(Thread nicht mehr vorhanden)"
        return bridge.channel.permalink(target)

    origin = found.get("origin")
    if origin:
        link = thread(origin)
        if link:
            lines.append("Ausgang (Beschluss): " + link)
        else:
            elsewhere += 1
    for item in found.get("successors", []):
        link = thread(item)
        if link:
            lines.append("Folgegespräch: " + link)
        else:
            elsewhere += 1
    if not lines:
        lines.append("Keine verknüpften Gespräche in diesem Kanal.")
    if elsewhere:
        lines.append(f"{elsewhere} weitere außerhalb dieses Kanals.")
    if view.get("phase") == "decided":
        lines.append(USAGE)
    say("\n".join(lines))


def cancel(bridge, root, room, view):
    bridge.db.execute("DELETE FROM continuations WHERE root=?", (root,))
    bridge.call("--send-id", "mm-cancel-"+root, "--channel-origin", bridge.scope, "continue", room, "--cancel")


def preview(bridge, root, msg, room, view, choice, question, say, stamp):
    if view.get("phase") != "decided":
        say("Weiterberaten geht nach einem Beschluss. Hier ist noch keiner erfasst (`!glad decide Beschluss | Beleg`).")
        return
    if ((view.get("record") or {}).get("basis") or {}).get("via") != "mattermost":
        say("Dieser Beschluss wurde am Rechner erfasst. Dort im Terminal mit „Continue from decision“ "
            "weiterberaten. Hier wurde nichts geteilt und nichts gestartet.")
        return
    if len(question.encode()) > 8192:
        say("Bitte eine Frage mit höchstens 8192 UTF-8-Bytes senden.")
        return
    members = [p["label"] for p in view.get("participants", [])]
    profiles = choice["pair"]
    if len(members) != len(profiles) or len(profiles) > choice.get("turns", 0):
        say("Kein Start. Profile und Limit mit `!glad defaults` prüfen.")
        return
    args = ["--send-id", "mm-"+msg, "--channel-origin", bridge.scope,
            *[a for profile in profiles for a in ("--profile", profile)],
            "continue", room, "--recorded",
            *[a for member in members for a in ("--member", member)],
            "--budget", str(choice["turns"]), "--seconds", str(choice["hours"]*3600)]
    try:
        shown = bridge.call(*args, "--", question)
    except Blocked as error:
        detail = getattr(error, "detail", "")
        say("Keine Vorschau. " + ("Teile dieses Beschlusses wurden lokal erfasst; am Rechner weiterberaten. "
                                  if "recorded locally" in detail or "local room" in detail else
                                  "Stand mit `!glad status` prüfen. ") + "Nichts gestartet.")
        return
    text = addressing.secret_notice(shown) + "Frage\n" + shown.get("question",question) + "\n\nÜbernommen\n" + "\n".join(
        f"{LABELS.get(item['label'], item['label'])}: {item['text']}" for item in shown["items"])
    seats = ", ".join(f"{member} (`{profile}`)" for member, profile in zip(members, profiles))
    foot = (f"Empfänger: {addressing.safe(seats)}. Sie erhalten deine Frage und den Text oben.\n"
            f"Limit: bis zu {choice['turns']} Antworten in {choice['hours']} h. Mit dem Start beginnt sofort die erste Runde.\n"
            "Ein neuer Thread wird eröffnet. Dieser Beschluss bleibt unverändert. "
            "Rollen, Sitzungen, Notizen und Projektstände werden nicht übernommen.\n"
            "`!glad weiter ja` startet · `!glad weiter nein` bricht ab · gültig 10 Minuten")
    body, refusal = sources.shown("**Weiterberaten · Vorschau** · noch nichts gestartet", text, foot,
                                  "gladsheim room", approval=True)
    if refusal:
        cancel(bridge, root, room, view)
        say(refusal)
        return
    bridge.db.execute("DELETE FROM continuations WHERE root=?", (root,))
    receipt = say(body)
    if receipt:
        bridge.db.execute("INSERT INTO continuations VALUES(?,?,?,?,?,?,?,?)",
                          (root, room, json.dumps(args), shown["code"], shown.get("question",question), msg, stamp, body))


def confirm(bridge, p, root, msg, room, view, choice, say, signature):
    row = bridge.db.execute("SELECT args,code,question,source,stamp,preview FROM continuations WHERE root=? AND room=?",
                            (root, room)).fetchone()
    if not row:
        say("Keine offene Vorschau. Mit `!glad weiter Frage` beginnen. Nichts gestartet.")
        return
    args, code, question = json.loads(row[0]), row[1], row[2]
    try:
        if not row[3] or not row[4] or args[2:4] != ["--channel-origin", bridge.scope]:
            raise Blocked("Expired preview")
        bridge.checked(root, row[3], row[4])
        receipt = bridge.one("SELECT receipt FROM outbox WHERE id=?", "notice-"+row[3])
        if not receipt or not row[5]:
            raise Blocked("Missing preview")
        card = bridge.channel.get(receipt)
        if (card.get("user_id") != bridge.channel.bot or card.get("root_id") != root
                or card.get("edit_at") or card.get("delete_at") or card.get("message") != row[5]
                or not card.get("create_at") or p["create_at"] <= card["create_at"]):
            raise Blocked("Invalid preview")
    except Blocked:
        cancel(bridge, root, room, view)
        say("Vorschau nicht mehr gültig. Bitte die Frage mit `!glad weiter Frage` neu stellen. Nichts gestartet.")
        return
    try:
        bridge.checked(root, msg, signature(p))
    except Blocked:
        cancel(bridge, root, room, view)
        raise
    try:
        request = question
        if "[removed]" in question:
            original = bridge.channel.get(row[3])
            parts = original["message"].strip().split(None, 2)
            if signature(original) != row[4] or len(parts) != 3:
                raise Blocked("Changed question")
            request = parts[2].strip()
        opened = bridge.call(*args, "--approve", code, "--", request)
    except Blocked:
        bridge.db.execute("DELETE FROM continuations WHERE root=?", (root,))
        say("Vorschau nicht mehr gültig: abgelaufen, zurückgezogen oder der Stand hat sich geändert. "
            "Mit `!glad weiter Frage` neu beginnen. Nichts gestartet.")
        return
    new = opened["room"]
    target = bridge.one("SELECT root FROM rooms WHERE room=?", new["id"])
    if not target:
        # One attempt per room, also across a crash or a lost create receipt.
        if not bridge.db.execute("INSERT OR IGNORE INTO desktop_posts(room) VALUES(?)", (new["id"],)).rowcount:
            say("Das Folgegespräch ist eröffnet, sein Thread aber unklar. Bitte am Rechner prüfen. Kein zweiter Start.")
            return
        header = ("**Weiterberatung** zu einem Beschluss · [Ausgangsthread](" + bridge.channel.permalink(root) + ")\n\n"
                  + addressing.safe(question))
        receipt = "continue-root-" + new["id"]
        target = bridge.channel.start_thread(header, receipt)
        post = bridge.channel.get(target)
        if (post.get("user_id") != bridge.channel.bot or post.get("message") != header or post.get("root_id")
                or post.get("props", {}).get("gladsheim_receipt") != receipt):
            raise Blocked("Changed thread")
        stamp = signature(post)
        bridge.db.execute("UPDATE desktop_posts SET root=?,stamp=? WHERE room=?", (target, stamp, new["id"]))
        bridge.bind(target, new["id"], stamp, False)
        choice = bridge.launched(new)
        jobs = new["jobs"][-len(choice["pair"]):]
        if new.get("notice") and opened.get("fresh"):
            bridge.send(target, "notice-"+target, "Gespeichert. Start unklar, bitte lokal prüfen. Kein automatischer Neustart.")
        else:
            bridge.track(post, target, jobs, "publish")
            bridge.send(target, "notice-"+target, bridge.activity(bridge.seated(choice, new), jobs, "publish")[0])
    bridge.db.execute("DELETE FROM continuations WHERE root=?", (root,))
    say("Folgegespräch eröffnet: " + bridge.channel.permalink(target)
        + "\nDieser Beschluss bleibt unverändert."
        + ("" if opened.get("fresh") else " Es war bereits eröffnet, nichts wurde erneut gestartet."))


def command(bridge, p, root, msg, room, view, choice, question, say, signature):
    if view.get("mattermost") != bridge.scope:
        say("Kein eindeutig zugeordneter Kanal. Bitte am Rechner weiterberaten. Nichts geteilt oder gestartet.")
        return
    word = question.strip().lower()
    if not word:
        links(bridge, root, room, view, say)
    elif word in NO:
        cancel(bridge, root, room, view)
        say("Abgebrochen. Kein Gespräch eröffnet, nichts gestartet.")
    elif word in YES:
        confirm(bridge, p, root, msg, room, view, choice, say, signature)
    else:
        preview(bridge, root, msg, room, view, choice, question.strip(), say, signature(p))
