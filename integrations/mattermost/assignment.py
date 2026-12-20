"""One approval on the exact assignment in its original private thread."""
import re
import time

from addressing import SEATS, safe, limit_text
from transport import Blocked


def intent(text):
    """The core decides whether a sentence is an assignment. Local, no engine call."""
    return bool(recognized(text).get("intent"))


def recognized(text):
    """The core's reading of a plain sentence: work assignment, visibility question."""
    import subprocess
    from bridge import engine
    try:
        reply = engine("intent", "--", text, timeout=10)
        return reply if isinstance(reply, dict) else {}
    except (Blocked, ValueError, AttributeError, subprocess.SubprocessError):
        return {}


def next_step(order):
    state=order["state"]
    if state=="rehearsed":
        return "Probelauf abgeschlossen. Keine Modellaufrufe und keine Projektänderungen. Für echte Aufträge muss der Betreiber die Umsetzung freigeben."
    if state=="none":
        return "Mit !glad work Auftrag oder !glad fix Korrektur beginnen."
    if state=="cancelled":
        return "Auftrag geschlossen. Vorhandene Arbeitskopien bleiben erhalten."
    if state=="accepted":
        return ("Lokale Revision abgenommen. Kein Push oder Merge. `!glad work adopt` legt dafür einen neuen "
                "Branch in deinem Checkout an, `!glad work handover` zeigt danach die Push-Befehle.")
    if state=="complete":
        return "Im Terminal mit 8 den Diff prüfen und die lokale Revision abnehmen oder hier mit !glad work stop ablehnen."
    if state=="paused":
        return "!glad work resume oder !glad work stop."
    if state in ("queued","running"):
        if (order.get("result") or {}).get("pause"):
            return "Pause vor der nächsten Übergabe vorgemerkt. Status mit !glad work."
        return "Status mit !glad work. Mit !glad work pause vor der nächsten Übergabe pausieren oder mit !glad work stop beenden."
    return "Ergebnis im Terminal mit 8 prüfen. Kein automatischer Neustart. !glad work stop beendet den Auftrag."


def seats(b, room, order):
    # A local follow-up can have a different model from the shared thread.
    current = order.get("seat_profiles", {})
    return {key: profile for key, profile in zip(SEATS, b.selection(room)["pair"])
            if current.get(key) == profile}


GIT=("adopt","handover")
WAY=("Im Thread der abgenommenen Arbeit: `!glad work adopt [QUELLE [BRANCH]]` legt nach ✅ einen Branch an, "
     "`!glad work handover` zeigt danach die Push-Befehle.")


def git_word(question):
    """`adopt`, `handover` or a near miss of them as the command word. Such a message
    is never an assignment text: a typo must not start models."""
    import difflib
    words=question.split()
    first=words[0].lower() if words else ""
    if first in GIT:
        return first
    # ponytail: one wrong letter or two swapped ones, and only in a short command-like message.
    near=[g for g in GIT if sorted(first)==sorted(g) or (abs(len(first)-len(g))<=1
          and difflib.SequenceMatcher(None,first,g).ratio()>=.8)]
    return "?" if near and len(words)<=3 else ""


def verbatim(text):
    """Engine wording unchanged where a code block can hold it."""
    return "\n```\n"+text+"\n```\n" if "```" not in text else " "+safe(text)+"\n"


def handoff(b, room, root, post, question, say):
    """Checks that need no Git: wording, place and phase. Every refusal names the way."""
    words=question.split()
    word=git_word(question)
    none=" Kein Auftrag gestartet, nichts geändert.\n"
    if word=="?":
        say("Unbekannter Befehl."+none+WAY+" Für einen Auftrag den Text mit einem anderen Wort beginnen.")
        return
    if any(w.startswith("-") for w in words) or len(words)>(3 if word=="adopt" else 1):
        host=(f"`gladsheim adopt branch {room} --onto BRANCH`" if word=="adopt"
              else f"`gladsheim adopt handover {room} --remote NAME`") if room else "`gladsheim adopt --help`"
        say("Optionen und weitere Wörter werden hier nicht angenommen."+none+WAY
            +" Für einen Auftrag den Text mit einem anderen Wort beginnen."
            +"\nAnderer Zielbranch oder Remote auf dem Host: "+host)
        return
    if not room or not post.get("root_id"):
        say("Das geht nur im Thread der abgenommenen Arbeit."+none+WAY)
        return
    order=b.call("work",room,"status")
    ticket=(order.get("plan") or {}).get("ticket")
    if not ticket or b.one("SELECT ticket FROM work_threads WHERE room=? AND root=?",room,root)!=ticket:
        say("In diesem Thread gibt es keine abgenommene Arbeit."+none+WAY)
        return
    if order["state"]!="accepted":
        say(f"Erst nach der Abnahme möglich. Stand: {order['state']}."+none+next_step(order))
        return
    adoption(b,room,root,post,[word,*words[1:]],ticket,say)


def adoption(b, room, root, post, words, ticket, say):
    """Accepted work as a branch in the owner's checkout, and the push plan after it.
    The core offers checkout and branch name, previews and checks the approval."""
    import sources
    try:
        if words[0]=="handover":
            plan=b.call("adopt","handover",room,"--ticket",ticket)["handover"]
            body,refusal=sources.shown("**Übergabe · Befehle zum Selbstausführen**",plan["summary"],
                "Nichts wurde gesendet.",f"gladsheim adopt handover {room}",approval=False)
            say(body or refusal)
            return
        args=["adopt","branch",room,"--ticket",ticket]
        for flag,word in zip(("--source","--branch"),words[1:]):
            args+=[flag,word]
        p=b.call(*args)["preview"]
    except Blocked as error:
        say("Nicht ausgeführt:"+verbatim(getattr(error,"detail","") or "Engine nicht erreichbar.")+WAY)
        return
    body,refusal=sources.shown("**Abgenommenen Commit übernehmen**",p["summary"],
        "✅ auf genau diese Nachricht legt den Branch an. Gültig für 10 Minuten. Kein Push, kein Merge.",
        f"gladsheim adopt branch {room} --source {p['source']} --branch {p['branch']}")
    if refusal:
        say(refusal)
        return
    card=b.send(root,"adopt-"+post["id"],body)
    # ponytail: no --onto here, another target branch is chosen in the terminal.
    sources.remember(b,card,root,["adopt","branch",room,"--ticket",ticket,"--source",p["source"],
        "--branch",p["branch"],"--approve",p["approval"]],scope="mm:git:"+root)


def request(b, room, root, post, op, question, signature, say):
    # An explicit `!glad work adopt|handover`, also mistyped or in the wrong phase,
    # is answered here and never becomes an assignment.
    if op=="work" and str(post.get("message","")).lstrip().startswith("!glad") and git_word(question):
        handoff(b,room,root,post,question,say)
        return
    proposing = op in ("work","fix") and bool(question) and question not in ("pause","resume","stop")
    # A proposal can open a dedicated thread from the current channel topic.
    # Editing, approval and lifecycle controls stay in that exact thread.
    if not room or (not post.get("root_id") and not (b.conversation and proposing)):
        say("Bitte direkt im Git-Review antworten. Zum Beispiel !glad work Codex implementiert, Claude prüft.")
        return

    def work(*args):
        return b.call("work",room,*args)

    if proposing:
        order=work("plan",*(["--direct"] if op=="fix" else []),"--",question)
        b.db.execute("INSERT OR REPLACE INTO work_threads VALUES(?,?,?)",(room,root,order["plan"]["ticket"]))
    else:
        order=work("status")
        if order["state"]!="none" and b.one("SELECT ticket FROM work_threads WHERE room=? AND root=?",room,root)!=order["plan"]["ticket"]:
            say("Der Auftrag gehört zu einem anderen Verlauf. Im ursprünglichen Thread oder im Terminal mit 8 öffnen.")
            return
        if op=="work" and question in ("pause","resume"):
            order=work(question)
        elif op=="work" and question=="stop":
            order=work("cancel",order["stamp"])
        elif op=="adjust" and order["state"]=="draft":
            key, _, value=question.partition(" ")
            if key.lower() in ("writer","reviewer"):
                choices=seats(b,room,order)
                value=value.strip()
                value=choices.get(value.lower(),value)
                if value not in choices.values():
                    labels=", ".join(choices).upper()
                    say("Verfügbare Plätze in diesem Thread: "+labels+". Der Entwurf bleibt erhalten."
                        if labels else "Kein passendes Profil. Bitte den Entwurf im Terminal prüfen.")
                    return
            order=work("set","--expected",order["stamp"],"--",key.lower(),value)
        elif op=="drop" and order["state"]=="draft":
            order=work("cancel",order["stamp"])
    if order["state"]!="draft":
        notice = limit_text(order.get("limits", []))
        say(f"Umsetzung · {order['state']}. "+next_step(order)+"\n"
            + ((notice + "\n") if notice else "") + safe(order.get("summary",""))[:3000])
        return
    live=order["plan"]["transport"]=="native"
    heading="Umsetzung · Entwurf für echte Modellaufrufe" if live else "Nur Probelauf · keine Modellaufrufe oder Projektänderungen"
    body="**"+heading+"**\n"+safe(order["summary"])
    choices=seats(b,room,order)
    if choices:
        labels=" · ".join(f"{key.upper()} {profile}" for key,profile in choices.items())
        example=next(iter(choices)).upper()
        body+=f"\nProfile: {labels}\nMit `!glad adjust writer {example}` oder `!glad adjust reviewer {example}` ändern."
    body+="\nKriterium mit `!glad adjust criteria Test passes` ändern. !glad drop verwirft den Entwurf."
    if len(body)>3400:
        say("Langer Entwurf. Bitte mit 8 im selben Review im Terminal ansehen und bearbeiten.")
        return
    if order["missing"]:
        say(body)
        return
    msg=post["id"]
    b.checked(root,msg,signature(post))
    action="den gesamten Ablauf" if live else "nur diesen Probelauf"
    body+=f"\n✅ auf genau diese Nachricht gibt {action} frei. Gültig für 10 Minuten."
    receipt=b.send(root,"work-"+msg,body)
    b.db.execute("INSERT OR REPLACE INTO work_cards VALUES(?,?,?,?,?,?,?,?)",
        (room,root,msg,signature(post),receipt,order["stamp"],body,int(time.time())))


def reactions(b, signature):
    for room,root,msg,stamp,card,token,body,created in b.db.execute("SELECT * FROM work_cards").fetchall():
        try:
            if time.time()>created+600:
                b.db.execute("DELETE FROM work_cards WHERE room=?",(room,))
                b.send(root,"expiry-"+card,"Entwurf abgelaufen. Mit !glad work erneut prüfen.")
                continue
            at=b.channel.approval(card)
            if at is None:
                continue
            b.checked(root,msg,stamp)
            p=b.channel.get(card)
            if (p["user_id"]!=b.channel.bot or p["root_id"]!=root or p["message"]!=body
                    or p.get("edit_at") or p.get("delete_at") or at<created*1000
                    or b.one("SELECT room FROM active_threads WHERE root=?",root)!=room):
                raise Blocked("Assignment changed")
            b.db.execute("DELETE FROM work_cards WHERE room=?",(room,))
            order=b.call("work",room,"approve",token)
            b.send(root,"approved-"+card,"Umsetzung · "+order["state"]+". "+next_step(order))
        except Blocked:
            b.db.execute("DELETE FROM work_cards WHERE room=?",(room,))
            try:
                b.checked(root,msg,stamp)
                b.send(root,"held-"+card,"Freigabe nicht bestätigt. Bitte mit !glad work den aktuellen Stand prüfen.")
            except Blocked:
                pass
