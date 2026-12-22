"""One approval on the exact assignment in its original private thread."""
import hashlib
import re
import time

from addressing import criterion_table, SEATS, safe, limit_text, model_note, coverage_text, secret_notice, step_text
from transport import Blocked


ANSWER="Antworte hier mit `!glad work answer Text`. Das gleiche Profil erhält einen weiteren Aufruf. Mit `!glad work stop` beenden."
BASE_FAILED="Der Projekttest schlägt bereits auf der Basis fehl."
AFTER_QUESTION="Danach `!glad work stop` und den Auftrag neu stellen. Kein automatischer Neustart."


def red_green(record):
    return {
        "proven": "Rot-Grün nachgewiesen. Der Projekttest schlägt ohne die Änderung fehl. Auch ein fehlgeschlagener Build zählt.",
        "not proven": "Rot-Grün nicht nachgewiesen. Der Projekttest besteht auch ohne die Änderung.",
        "no test files changed": "Rot-Grün: Keine Testdateien geändert.",
        "could not run": "Rot-Grün: Die Gegenprobe konnte nicht ausgeführt werden.",
    }.get(record.get("red_green"), "")


def next_step(order):
    state=order["state"]
    if state=="held" and (order.get("result") or {}).get("awaiting_answer"):
        return ANSWER
    if state=="rehearsed":
        return "Probelauf abgeschlossen. Keine Modellaufrufe und keine Projektänderungen. Für echte Aufträge muss der Betreiber die Umsetzung freigeben."
    if state=="none":
        return "Mit !glad work Auftrag oder !glad fix Korrektur beginnen."
    if state=="cancelled":
        return "Auftrag geschlossen. Vorhandene Arbeitskopien bleiben erhalten. Mit !glad work Auftrag neu beginnen."
    if state=="draft":
        return "Mit `!glad work` den Entwurf prüfen oder mit `!glad drop` verwerfen."
    if state=="accepted":
        return ("Lokale Revision abgenommen. Kein Push oder Merge. `!glad work adopt` legt dafür einen neuen "
                "Branch in deinem Checkout an, `!glad work handover` zeigt danach die Push-Befehle.")
    if state=="complete":
        return ("Schreib hier im Thread `!glad work accept`. Dann erscheint eine Karte mit dem Diff. "
                "✅ auf die Karte nimmt ab, `!glad work stop` lehnt ab.")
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
    return {key: profile for key, profile in zip(SEATS, b.launched(b.call("show",room))["pair"])
            if current.get(key) == profile}


WAY=("Im Thread der abgenommenen Arbeit: `!glad work adopt [QUELLE [BRANCH]]` legt nach ✅ einen Branch an, "
     "`!glad work handover` zeigt danach die Push-Befehle.")


def verbatim(text):
    """Engine wording unchanged where a code block can hold it."""
    return "\n```\n"+text+"\n```\n" if "```" not in text else " "+safe(text)+"\n"


def handoff(b, room, root, post, question, say):
    """Checks that need no Git: wording, place and phase. Every refusal names the way."""
    words=question.split()
    word=b.call("intent","--",question)["git"]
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
            body,refusal=sources.shown("**Übergabe · Befehle zum Selbstausführen**",secret_notice(plan)+plan["summary"],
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
    body,refusal=sources.shown("**Abgenommenen Commit übernehmen**",p["summary"].replace("\nAcceptance reason · ", "\nAbnahmegrund · "),
        "✅ auf genau diese Nachricht legt den Branch an. Gültig für 10 Minuten. Kein Push, kein Merge.",
        f"gladsheim adopt branch {room} --source {p['source']} --branch {p['branch']}")
    if refusal:
        say(refusal)
        return
    card=b.send(root,"adopt-"+post["id"],body)
    # ponytail: no --onto here, another target branch is chosen in the terminal.
    sources.remember(b,card,root,["adopt","branch",room,"--ticket",ticket,"--source",p["source"],
        "--branch",p["branch"],"--approve",p["approval"]],scope="mm:git:"+root)


def card(b, room, root, post, signature, body, binding):
    msg=post["id"]
    b.checked(root,msg,signature(post))
    approval=hashlib.sha256(binding.encode()).hexdigest() if binding.count(":")>=3 else binding
    code=b.approvals.grant("mm:work:"+room,approval,replace=True)
    body+=" Gültig für 10 Minuten."
    receipt=b.send(root,"work-"+msg,body)
    b.db.execute("INSERT OR REPLACE INTO work_cards VALUES(?,?,?,?,?,?,?,?)",
        (room,root,msg,signature(post),receipt,code+":"+binding,body,int(time.time())))


def judgment(plan, review):
    profile=review.get("profile",plan["reviewer"])
    reasons=["Auftragsplan"] if profile==plan["reviewer"] else []
    reasons.extend(review.get("paths",[]))
    verdict={"pass":"bestanden","fix":"Korrektur nötig","question":"Rückfrage",None:"noch kein Urteil"}[review.get("verdict")]
    if review.get("verdict")=="question":
        verdict+=" · "+{
            "requirements":"Anforderungen · Beantworte die Frage zur Anforderung.",
            "permission":"Berechtigung · Erweitere die Freigabe nur mit einem neuen Auftrag.",
            "environment":"Umgebung · Repariere die Umgebung, bevor du fortfährst.",
        }.get(review.get("reason"),"Sonstiges · Beantworte die Rückfrage.")
    return safe(f"Urteil von {profile} · {verdict} · Grund: {', '.join(reasons)}")


CODEX_LOGIN = ("Codex benötigt eine ChatGPT-Anmeldung in `auth.json`. "
               'Auf dem Rechner der Engine in der Codex-Konfiguration `cli_auth_credentials_store = "file"` '
               "setzen und `codex login` erneut ausführen.")
CODEX_SANDBOX = ("Die Sandbox-Prüfung für Codex ist fehlgeschlagen. "
                 "Codex auf dem Rechner der Engine aktualisieren und `gladsheim doctor` ausführen.")


def reason(message):
    if message.startswith("Codex needs a ChatGPT login in auth.json"):
        return CODEX_LOGIN
    if message.startswith("Codex sandbox check failed"):
        return CODEX_SANDBOX
    if message.startswith("Insufficient budget for the writer"):
        return "Die verbleibenden Aufrufe reichen nicht für die Umsetzung und die Prüfung."
    if message.startswith("Insufficient budget"):
        return "Die verbleibenden Aufrufe reichen nicht für alle vorgeschriebenen Prüfungen."
    if message.startswith("Correction or turn limit"):
        return "Die Grenze für Korrekturen oder Aufrufe ist erreicht."
    if message.startswith("Owner decision required"):
        question=message.removeprefix("Owner decision required").lstrip(".: ").removesuffix(
            ". Owner can inspect retained work or cancel and replan.")
        return "Rückfrage: "+safe(question)[:500] if question else "Eine Rückfrage ist offen."
    if message.startswith(("Project permissions changed","Authority expired")):
        return "Die Freigabe ist nicht mehr gültig."
    if message.startswith("Approved time elapsed"):
        return "Die freigegebene Zeit ist abgelaufen."
    if message.startswith("room, decision"):
        return "Der Raum, der Beschluss oder der freigegebene Umfang hat sich geändert."
    if message.startswith(("writer checkout changed","Writer checkout changed","The permitted checkout changed")):
        return "Die Arbeitskopie hat sich geändert."
    if message.startswith("Red-green "):
        return "Für Rot-Grün ist eine Korrektur eingeplant."
    if message.startswith("Project test failed. Correction queued"):
        return "Der Projekttest ist fehlgeschlagen. Eine Korrektur ist eingeplant."
    if message.startswith(("Project test stopped","stopped after","Owner stopped the work")):
        return "Der Projekttest wurde gestoppt oder die Zeit ist abgelaufen."
    if message.startswith(("Project test ","The project test needs")):
        return "Der Projekttest konnte nicht starten. Bitte im Terminal prüfen."
    if message.startswith("The project test must pass"):
        return "Der Projekttest muss bestanden sein."
    if message.startswith(("Start or receipt uncertain","Client receipt uncertain")):
        return "Der Start oder die Antwort wurde nicht bestätigt."
    if message.startswith(("Missing structured response","Missing independent verdict")):
        return "Die erwartete Antwort fehlt."
    return ""


LOCAL=("Nur ein Hinweis, hier im Kanal geht es nicht weiter. "
       "Am Rechner in Gladsheim `/` drücken und die Nummer eintippen. Im Raum mit **8** prüfen und abnehmen.")


def notice(item):
    state=item["state"]
    status={"complete":"fertig zur Abnahme","held":"angehalten","uncertain":"Ausgang unklar"}[state]
    if "local" in item:
        status="fertig" if state=="complete" else status
        return (f"**Auftrag am Rechner · {status}** · Raum `{item['local']}`\n{LOCAL}")
    plan=item["assignment"]
    lines=[f"**Auftrag · {status}**",safe(plan["task"]), "Umsetzung: "+safe(plan["writer"])]
    lines.extend(judgment(plan,review) for review in plan["reviews"])
    test={True:"bestanden",False:"nicht bestanden",None:"noch kein Ergebnis"}[plan["passed"]]
    if red_green(plan):
        lines.append(red_green(plan))
    if plan.get("base_failed"):
        lines.append(BASE_FAILED)
    lines.append("Projekttest: "+(test if plan["project_test"] else "nicht eingerichtet · nur Diff-Prüfung"))
    if state!="complete":
        lines.append(reason(plan["reason"]) or "Der Auftrag konnte nicht sicher fortgesetzt werden.")
    lines.append("Einzelheiten mit `!glad work`.")
    asked=any(r.get("verdict") == "question" for r in plan["reviews"])
    lines.append(ANSWER if plan.get("awaiting_answer") else AFTER_QUESTION if asked else next_step(item))
    return "\n".join(lines)


def assignment_text(order):
    plan=order["plan"]
    policy=plan.get("policy") or {}
    scope=plan["scope"]
    if scope=="ordinary project text files only":
        scope="nur gewöhnliche Textdateien im Projekt"
    lines=[f"Auftrag: {plan['task']}",f"Basis: {plan.get('review_base',plan['base']) or 'noch offen'}",
           f"Umfang: {scope}",f"Kriterien: {plan['criteria']}",f"Prüfung: {plan['tests']}",
           f"Umsetzung: {plan['writer']}",f"Prüfung laut Auftragsplan: {plan['reviewer']}",
           f"Grenzen: {plan['budget']} Aufrufe · {plan['minutes']} Minuten · Korrekturen (fixes) {plan['fixes']}"]
    if plan.get("red_green"):
        lines.append("Rot-Grün: Nach bestandenem Projekttest folgt derselbe Test auf der Basis mit nur den geänderten Tests. Besteht er auch dort oder fehlen Teständerungen, kostet das eine Korrektur. Ein fehlgeschlagener Build zählt als Fehlschlag.")
    choice=plan["choices"].get(plan["reference"])
    if isinstance(choice,dict) and choice.get("revision"):
        lines.append(f"Raum: {plan['room_revision']} · Punkt: {choice['revision']}")
    if not plan["reference"]:
        lines.extend(f"{key}: {value if isinstance(value,str) else value['task']}" for key,value in plan["choices"].items())
    if policy:
        lines.extend([f"Projekt: {policy.get('source','work-policy.json')}",
                      "Dateien: "+(", ".join(policy.get("files",[])) or "Projektdateien außerhalb versteckter Verzeichnisse"),
                      "Projekttest: "+(" ".join(policy.get("test",[])) or "nur Diff-Prüfung"),
                      f"Testdauer: bis zu {policy.get('test_minutes',15)} Minuten",
                      "Zusätzlicher Lesezugriff: "+(", ".join(policy.get("test_read",[])) or "keiner"),
                      "Ohne Sandbox: Der Test kann deine Dateien lesen und ändern und das Netzwerk nutzen."
                      if policy.get("test_unsandboxed") else "In der Sandbox ohne Netzwerk.",
                      "Getrennte Sitzungen in privaten Arbeitskopien. Kein Push oder Merge."])
        if plan.get("follow_up") and policy.get("test"):
            lines.append("Zuerst läuft der Test auf der Basis. Schlägt er nach der Umsetzung fehl, verbraucht das eine Korrektur.")
        for rule in policy.get("review_files",[]):
            path,profile=rule.split("=",1)
            lines.append(f"Bei Änderungen an {path} prüft {profile}.")
        if "possible_calls" in order:
            lines.append(f"Mit allen Prüfungen und Korrekturen bis zu {order['possible_calls']} Aufrufe.")
    if order["missing"]:
        lines.append("Bitte ergänzen: "+", ".join(order["missing"]))
    return secret_notice(order) + safe("\n".join(lines))


def acceptance(b, room, root, post, signature, order, say, explanation):
    if order["state"]!="complete":
        say("Keine Abnahme möglich. "+next_step(order))
        return
    plan=order["plan"]
    if plan["transport"]!="native":
        say(next_step({"state":"rehearsed"}))
        return
    diff=order.get("diff")
    if not diff:
        say("Diff nicht verfügbar. Bitte die Arbeitskopie im Terminal unter 8 prüfen.")
        return
    result=order["result"]
    revision=result["reviewed"]
    history=result["history"]
    start=max(i for i,h in enumerate(history) if h["role"]=="writer")
    writer=history[start]
    # Keep code and reviewer text inside their blocks, even across a post boundary.
    def literal(text):
        return safe(text).replace("``","`\u200b`")

    files=[]
    for f in diff["files"]:
        counts="binär" if f["added"] is None else f"+{f['added']} −{f['removed']}"
        files.append(counts+"  "+f["path"])
    listing=literal("\n".join(files) or "Keine Änderungen")
    msg=post["id"]
    def blocks(key,text,language=""):
        for receipt, part in b.parts(f"{key}-{msg}", text, block=language):
            b.checked(root,msg,signature(post))
            b.send(root, receipt, part)

    text=literal(diff["text"])
    note=""
    changed=[]
    for f in diff.get("changed_tests",[]):
        status={"added":"hinzugefügt","changed":"geändert","deleted":"gelöscht"}[f["status"]]
        counts="binär" if f["added"] is None else f"+{f['added']} −{f['removed']}"
        skip=" · neue Markierung zum Überspringen" if f["skip"] else ""
        changed.append(f"{status} {counts}  {f['path']}{skip}")
    if changed:
        tests=literal("Geänderte Testdateien\n"+"\n".join(changed))
        blocks("tests",tests)
        note+="```\n"+tests+"\n```\n" if len(tests)<=500 else "Geänderte Testdateien siehe oben.\n"
    if red_green(writer):
        note+=red_green(writer)+"\n"
    if len(text)>4*3500:
        note+=(f"**Diff nicht vollständig gezeigt.** Nur die Dateiliste ist hier zu sehen. "
              f"Es fehlen {diff['lines']} Zeilen. Den vollständigen Diff zeigt das Terminal unter **8**.\n")
    else:
        blocks("diff",text,"diff")

    if writer.get("summary"):
        summary="Zusammenfassung der Umsetzung\n"+literal(writer["summary"])
        if len(summary)>500:
            blocks("summary",summary)
        else:
            note+="```\n"+summary+"\n```\n"
    if result.get("base_test",{}).get("test_status")=="failed":
        note+=BASE_FAILED+"\n"
    test=writer["tests"]
    if test=="diff-check passed, no project test configured":
        test="Diff-Prüfung bestanden, kein Projekttest eingerichtet"
    else:
        test=test.replace("passed","bestanden",1).replace("(unsandboxed)","(ohne Sandbox)",1).replace("Possible secrets removed","Mögliche Zugangsdaten entfernt",1)
    reviews=[]
    for review in history[start+1:]:
        if review.get("answer"):
            continue
        finding=literal(review["finding"])
        if len(finding)>800:
            finding="…"+finding[-800:]
        finding += "\n" + literal(coverage_text(review))
        if model_note(review):
            finding += "\n" + literal(model_note(review))
        reviews.append((judgment(plan,review),finding))
    verdicts="".join(f"{label}\n```\n{finding}\n```\n" for label,finding in reviews)
    if len(verdicts)+len(note)>2200:
        blocks("reviews","\n".join(f"{label}\n{finding}" for label,finding in reviews))
        verdicts="".join(label+"\n" for label,_ in reviews)+"Begründungen siehe oben.\n"
        if len(verdicts)+len(note)>2200:
            verdicts="Urteile und Begründungen siehe oben.\n"
    if order.get("criterion_table"):
        table = literal(criterion_table(order["criterion_table"]))
        if len(note+verdicts+table) > 2100:
            blocks("criteria",table)
            verdicts += "Urteile je Kriterium siehe oben.\n"
        else:
            verdicts += "```\n" + table + "\n```\n"
    limits=limit_text(order.get("limits",[]))
    base=plan.get("review_base",plan["base"])
    if "review_base" in plan:
        note=f"Mit den Änderungen der übergebenden Sitzung aus `{plan['base']}`.\n"+note
    header=(f"**Lokale Revision abnehmen?**\nGeprüfter Commit `{revision}`\nBasis `{base}`\n"+note)
    details=(f"Projekttest und Prüfungen\n```\n{literal(test)[:500]}\n```\n"
             f"{verdicts}"
             f"Grenzen · {plan['budget']} Aufrufe · {plan['minutes']} Minuten · {plan['fixes']} Korrekturen\n")
    if limits and len(header+details+limits)>3300:
        blocks("limits",limits)
        limits="Nutzungslimits siehe oben."
    if limits:
        details+=limits+"\n"
    if len(header+details+listing)>3300:
        blocks("files",listing)
        listing=f"{len(files)} Dateien · Liste oben"
    body=header+"```\n"+listing+"\n```\n"+details+"✅ auf genau diese Nachricht nimmt nur diesen Commit ab. Kein Push oder Merge."
    binding="accept:"+revision+":"+order["stamp"]
    if explanation:
        body+="\nAbnahmegrund: "+safe(explanation)
        if len(body)>3900:
            say("Grund zu lang für die Karte. Bitte kürzen.")
            return
        binding+=":"+explanation
    card(b,room,root,post,signature,body,binding)


def live_status(view, ticket, body):
    order = view.get("implementation") or {}
    if order.get("ticket") != ticket or order["state"] not in ("queued", "running"):
        return None
    step = order.get("progress")
    if not step:
        return body
    if view["phase"] == "blind":
        return "Auftrag läuft · " + step_text(step, True)
    return (step_text(step, False, duration=True) + "\n" + body)[:3500]


def refresh(b):
    for room, (msg, root, stamp, ticket, body) in list(b.work_posts.items()):
        if b.one("SELECT ticket FROM work_threads JOIN active_threads USING(room,root) WHERE room=? AND root=?",
                 room, root) == ticket:
            try:
                text = live_status(b.call("show", room), ticket, body)
            except (Blocked, OSError, ValueError):
                continue
            if text is not None:
                b.update(msg, root, stamp, text, set(), live=True)
                continue
            b.update(msg, root, stamp, "Auftrag läuft nicht mehr. Stand mit `!glad work` prüfen.", set())
        del b.work_posts[room]
        b.last.pop(msg, None)


def request(b, room, root, post, op, question, signature, say, order=None):
    command,_,explanation=question.partition("|")
    accepting=op=="work" and command.strip().lower()=="accept"
    parts=question.split(None,1)
    answering=op=="work" and parts[:1]==["answer"] and str(post.get("message","")).lstrip().startswith("!glad")
    if answering and (not room or not post.get("root_id") or len(parts)!=2):
        say("Bitte im ursprünglichen Thread mit `!glad work answer Text` antworten.")
        return
    if accepting and (not room or not post.get("root_id")):
        say("Bitte im ursprünglichen Thread des Auftrags mit `!glad work accept` antworten.")
        return
    # An explicit `!glad work adopt|handover`, also mistyped or in the wrong phase,
    # is answered here and never becomes an assignment.
    if op=="work" and not accepting and not answering and str(post.get("message","")).lstrip().startswith("!glad") and b.call("intent","--",question)["git"]:
        handoff(b,room,root,post,question,say)
        return
    proposing = not accepting and not answering and op in ("work","fix") and bool(question) and question not in ("pause","resume","stop")
    # A proposal can open a dedicated thread from the current channel topic.
    # Editing, approval and lifecycle controls stay in that exact thread.
    if not room or (not post.get("root_id") and not (b.conversation and proposing)):
        say("Bitte direkt im Git-Review antworten. Zum Beispiel !glad work Codex implementiert, Claude prüft.")
        return

    def work(*args):
        return b.call("work",room,*args)

    if proposing:
        options = {}
        flags=[]
        while question.strip():
            word,*rest=question.split(None,1)
            if word.lower() in ("rot-grün","red-green","--red-green"):
                if not rest or flags:
                    say("Beispiel: !glad fix rot-grün Fehler beheben.")
                    return
                flags.append("--red-green")
                question=rest[0]
                continue
            if word not in ("--template","--criteria"):
                break
            match = re.match(r'(--template|--criteria)\s+(?:"([^"]+)"|([^"\s]+))\s+(.+)', question, re.S)
            if not match or match[1] in options or (match[2] or match[3]).startswith("-"):
                say('Beispiel !glad work --template "Abnahme" --criteria "Tests bestehen" Codex setzt um, Claude prüft.')
                return
            options[match[1]] = match[2] or match[3]
            question = match[4]
        flags.extend(part for pair in options.items() for part in pair)
        order=work("plan",*(["--direct"] if op=="fix" else []),*flags,"--",question)
        b.db.execute("INSERT OR REPLACE INTO work_threads VALUES(?,?,?)",(room,root,order["plan"]["ticket"]))
    else:
        order=order or work("status")
        if order["state"] == "none":
            say("Kein Auftrag in diesem Review. Mit `!glad work Auftrag` oder `!glad fix Auftrag` beginnen.")
            return
        if b.one("SELECT ticket FROM work_threads WHERE room=? AND root=?",room,root)!=order["plan"]["ticket"]:
            say("Der Auftrag gehört zu einem anderen Verlauf. Im ursprünglichen Thread oder im Terminal mit 8 öffnen.")
            return
        if answering:
            result=order.get("result") or {}
            stamp=result.get("answer_stamp")
            if (order["state"]!="held" or not stamp or not result.get("awaiting_answer")
                    or post["create_at"] < result["history"][-1]["asked_at"]*1000):
                say("Keine passende Rückfrage. Bitte mit `!glad work` prüfen.")
                return
            try:
                work("answer","--expected",stamp,"--",parts[1])
            except Blocked as error:
                detail=getattr(error,"detail","")
                say((reason(detail) or "Antwort nicht bestätigt.")+" Bitte mit `!glad work` prüfen.")
                return
            say("Antwort gespeichert. Den aktuellen Stand zeigt `!glad work`.")
            return
        if accepting:
            acceptance(b,room,root,post,signature,order,say,explanation.strip())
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
        result=order.get("result") or {}
        state={"queued":"wartet","running":"läuft","paused":"pausiert","held":"angehalten",
               "uncertain":"Ausführung unklar","complete":"geprüft","accepted":"abgenommen",
               "cancelled":"beendet"}.get(order["state"],"im Terminal prüfen")
        title="Übergebener Auftrag" if order["plan"].get("delegated") else "Umsetzung"
        history=result.get("history",[])
        # An ended assignment needs no advice about its last question.
        asked = order["state"]=="held" and history and history[-1].get("verdict") == "question" and not history[-1].get("answer") and not result.get("awaiting_answer")
        step = AFTER_QUESTION if asked else next_step(order)
        lines=[title+" · "+state,step,notice]
        if result.get("base_test",{}).get("test_status")=="failed":
            lines.append(BASE_FAILED)
        if "started" in result:
            lines.append(f"Bisherige Aufrufe: {result['started']}")
        lines.append(reason(result.get("message","")))
        if result.get("acceptance_reason"):
            lines.append("Abnahmegrund: "+safe(result["acceptance_reason"]))
        if order.get("criterion_table"):
            lines.append(criterion_table(order["criterion_table"]))
        for item in history:
            if item.get("answer"):
                lines.append("Rückfrage: "+safe(item["finding"])+"\nAntwort: "+safe(item["answer"]))
                continue
            if item["role"]=="writer":
                # Only the latest account counts.
                if item.get("summary") and not any(later["role"]=="writer" for later in history[history.index(item)+1:]):
                    lines.append("Zusammenfassung der Umsetzung: "+safe(item["summary"]))
                lines.append("Commit "+item["revision"])
                if red_green(item):
                    lines.append(red_green(item))
                if item.get("tests_passed") is False:
                    lines.append("Projekttest nicht bestanden.")
            else:
                lines.append(judgment(order["plan"],item))
                lines.append(safe(coverage_text(item)))
            if model_note(item):
                lines.append(safe(model_note(item)))
        lines.extend(judgment(order["plan"],item) for item in order.get("pending_reviews",[]))
        for item in history:
            if "finding" in item and item.get("verdict")!="question":
                lines.append(safe(item.get("profile",order["plan"]["reviewer"])+": "+item["finding"]))
        if "task" in order["plan"]:
            lines.append(assignment_text(order))
        body = "\n".join(line for line in lines if line)[:3400]
        if order["state"] in ("queued", "running"):
            ticket = order["plan"]["ticket"]
            text = live_status(b.call("show", room), ticket, body)
            if text is not None:
                b.work_posts.setdefault(room, (post["id"], root, signature(post), ticket, body))
                body = text
        say(body)
        return
    live=order["plan"]["transport"]=="native"
    heading="Umsetzung · Entwurf für echte Modellaufrufe" if live else "Nur Probelauf · keine Modellaufrufe oder Projektänderungen"
    body="**"+heading+"**\n"+assignment_text(order)
    choices=seats(b,room,order)
    if choices:
        labels=" · ".join(f"{key.upper()} {profile}" for key,profile in choices.items())
        example=next(iter(choices)).upper()
        body+=f"\nProfile: {labels}\nMit `!glad adjust writer {example}` oder `!glad adjust reviewer {example}` ändern."
    body+="\nKriterium mit `!glad adjust criteria Test bestanden` ändern. !glad drop verwirft den Entwurf."
    if len(body)>3400:
        say("Langer Entwurf. Bitte mit 8 im selben Review im Terminal ansehen und bearbeiten.")
        return
    if order["missing"]:
        say(body)
        return
    action="den gesamten Ablauf" if live else "nur diesen Probelauf"
    body+=f"\n✅ auf genau diese Nachricht gibt {action} frei."
    card(b,room,root,post,signature,body,order["stamp"])


def refusal(error):
    detail=getattr(error,"detail","").lower()
    for key,reason in (
        ("required isolation","Die geforderte Isolierung ist nicht verfügbar"),
        ("current reviewed revision","Die Freigabe passt nicht mehr zur geprüften Revision"),
        ("project test","Der Projekttest ist für diesen Commit nicht bestanden"),
        ("policy","Die Berechtigung für den Auftrag ist nicht mehr gültig"),
        ("permission","Die Berechtigung für den Auftrag fehlt"),
        ("room, decision","Der Raum, der Beschluss oder der Umfang hat sich geändert"),
        ("profiles","Die gewählten Profile sind nicht mehr zugelassen"),
        ("specific reviewer","Die vorgeschriebene Prüfung fehlt"),
        ("checkout changed","Die Arbeitskopie hat sich seit der Prüfung geändert"),
    ):
        if key in detail:
            return reason+" – nichts geändert."
    return "Abnahme nicht bestätigt, bitte mit `!glad work` den Stand prüfen."


def reactions(b, signature):
    for room,root,msg,stamp,card,token,body,created in b.db.execute("SELECT * FROM work_cards").fetchall():
        code,_,binding=token.partition(":")
        accepting=binding.startswith("accept:")
        try:
            if time.time()>created+600:
                b.db.execute("DELETE FROM work_cards WHERE room=?",(room,))
                b.send(root,"expiry-"+card,"Abnahme abgelaufen. Mit `!glad work accept` erneut prüfen."
                       if accepting else "Entwurf abgelaufen. Mit !glad work erneut prüfen.")
                continue
            at=b.channel.approval(card)
            if at is None:
                continue
            b.checked(root,msg,stamp)
            p=b.channel.get(card)
            if (p["user_id"]!=b.channel.bot or p["root_id"]!=root or p["message"]!=body
                    or p["channel_id"]!=b.channel.channel
                    or p.get("edit_at") or p.get("delete_at") or at<created*1000
                    or b.one("SELECT room FROM active_threads WHERE root=?",root)!=room):
                raise Blocked("Assignment changed")
            # Consume before either engine call. A lost reply must never repeat the action.
            b.db.execute("DELETE FROM work_cards WHERE room=?",(room,))
            b.approvals.redeem(code,"mm:work:"+room,hashlib.sha256(binding.encode()).hexdigest() if binding.count(":")>=3 else binding)
            if accepting:
                _,revision,mandate,*why=binding.split(":",3)
                try:
                    order=b.call("work",room,"accept",revision,mandate,*["--reason="+s for s in why])
                except Blocked as error:
                    b.send(root,"held-"+card,refusal(error))
                    continue
                b.send(root,"approved-"+card,next_step(order))
                continue
            order=b.call("work",room,"approve",binding)
            body = "Freigabe bestätigt. " + next_step(order)
            if order["state"] in ("queued", "running"):
                b.send(root, "notice-"+msg, body)
                b.work_posts[room] = (msg, root, stamp, order["plan"]["ticket"], body)
            else:
                b.send(root, "approved-"+card, body)
        except Blocked:
            b.db.execute("DELETE FROM work_cards WHERE room=?",(room,))
            try:
                b.checked(root,msg,stamp)
                b.send(root,"held-"+card,"Freigabe nicht bestätigt. Bitte mit !glad work den aktuellen Stand prüfen.")
            except Blocked:
                pass
