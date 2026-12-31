"""One approval on the exact assignment in its original private thread."""
import hashlib
import re
import subprocess
import time

from addressing import command_words, criterion_table, SEATS, safe, limit_text, model_note, coverage_text, secret_notice, step_text
import texts
from texts import t
from transport import Blocked, transient


def answer():
    return t(
        "Reply here with `!glad work answer Text`. The same profile gets another turn. End with `!glad work "
        "stop`."
    )


def base_failed():
    return t("The project test already fails on the base.")


def setup_failed(message):
    """A setup that ended early is no result of the project test."""
    if message.startswith("Project setup changed"):
        files=message.partition(": ")[2].partition(". Use a command")[0]
        return (t("Project setup changed files that Git does not ignore: ")+safe(files)[:500]).rstrip(": ")
    text=t("Project setup failed. This says nothing about the project test.")
    if "The sandbox has no network" in message:
        text+=" "+t("The sandbox has no network.")
    return text


def after_question():
    return t("Then use `!glad work stop` and submit the assignment again. No automatic restart.")


def red_green(record):
    return {
        "proven": t("Red-green proven. The project test fails without the change. A build failure also counts."),
        "not proven": t("Red-green not proven. The project test also passes without the change."),
        "no test files changed": t("Red-green: No test files changed."),
        "could not run": t("Red-green: Could not run the test on the base."),
    }.get(record.get("red_green"), "")


def next_step(order):
    state=order["state"]
    if state=="held" and (order.get("result") or {}).get("awaiting_answer"):
        return answer()
    if state=="rehearsed":
        return t(
            "Dry run complete. No model calls or project changes. The operator must enable implementation "
            "for real assignments."
        )
    if state=="none":
        return t("Start with !glad work Assignment or !glad fix Correction.")
    if state=="cancelled":
        return t("Assignment closed. Working copies retained. Start again with !glad work Assignment.")
    if state=="draft":
        return t("Check the draft with `!glad work` or discard it with `!glad drop`.")
    if state=="accepted":
        return (t(
            "Local revision accepted. No push or merge. `!glad work adopt` creates a branch in your "
            "checkout. Then `!glad work handover` shows the push commands."
        ))
    if state=="complete":
        return (t(
            "Send `!glad work accept` in this thread for a card with the diff. React with ✅ to accept or "
            "send `!glad work stop` to decline."
        ))
    if state=="paused":
        return t("!glad work resume or !glad work stop.")
    if state in ("queued","running"):
        if (order.get("result") or {}).get("pause"):
            return t("Pause requested before the next handover. Check !glad work.")
        return t("Check !glad work. Pause before the next handover with !glad work pause or stop with !glad work stop.")
    return t("Press 8 in the terminal to check the result. No automatic restart. !glad work stop ends the assignment.")


def seats(b, room, order):
    # A local follow-up can have a different model from the shared thread.
    current = order.get("seat_profiles", {})
    return {key: profile for key, profile in zip(SEATS, b.launched(b.call("show",room))["pair"])
            if current.get(key) == profile}


def way():
    return t(
        "In the accepted assignment thread use `!glad work adopt [SOURCE [BRANCH]] [| Message]` and ✅ to create a "
        "branch. Then `!glad work handover` shows the push commands."
    )


def verbatim(text):
    """Engine wording unchanged where a code block can hold it."""
    return "\n```\n"+text+"\n```\n" if "```" not in text else " "+safe(text)+"\n"


def handoff(b, room, root, post, question, say):
    """Checks that need no Git: wording, place and phase. Every refusal names the way."""
    command,_,message=question.partition("|")
    words=command.split()
    word=b.call("intent","--",question)["git"]
    none=t(" No assignment started. Nothing changed.\n")
    if word=="?":
        say(t("Unknown command.")+none+way()+t(" To start an assignment use a different first word."))
        return
    if any(w.startswith("-") for w in words) or len(words)>(3 if word=="adopt" else 1) or (message and word!="adopt"):
        host=(f"`gladsheim adopt branch {room} --onto BRANCH`" if word=="adopt"
              else f"`gladsheim adopt handover {room} --remote NAME`") if room else "`gladsheim adopt --help`"
        say(t("Options and extra words are not accepted here.")+none+way()
            +t(" To start an assignment use a different first word.")
            +t("\nChoose another branch or remote on the host: ")+host)
        return
    if not room or not post.get("root_id"):
        say(t("Use this in the accepted assignment thread.")+none+way())
        return
    order=b.call("work",room,"status")
    ticket=(order.get("plan") or {}).get("ticket")
    if not ticket or b.one("SELECT ticket FROM work_threads WHERE room=? AND root=?",room,root)!=ticket:
        say(t("No accepted assignment in this thread.")+none+way())
        return
    if order["state"]!="accepted":
        say(t("Accept the assignment first. Status: {state}.", state=order['state'])+none+next_step(order))
        return
    adoption(b,room,root,post,[word,*words[1:]],message.strip(),ticket,say)


def adoption(b, room, root, post, words, message, ticket, say):
    """Accepted work as a branch in the owner's checkout, and the push plan after it.
    The core offers checkout and branch name, previews and checks the approval."""
    import sources
    try:
        if words[0]=="handover":
            plan=b.call("adopt","handover",room,"--ticket",ticket)["handover"]
            body,refusal=sources.shown(t("**Handover · Commands to run yourself**"),secret_notice(plan)+plan["summary"],
                t("Nothing sent."),f"gladsheim adopt handover {room}",approval=False)
            say(body or refusal)
            return
        args=["adopt","branch",room,"--ticket",ticket]
        for flag,word in zip(("--source","--branch"),words[1:]):
            args+=[flag,word]
        text=[f"--message={message}"] if message else []
        args+=text
        p=b.call(*args)["preview"]
    except Blocked as error:
        say(t("Could not run:")+verbatim(getattr(error,"detail","") or t("Engine unreachable."))+way())
        return
    body,refusal=sources.shown(t("**Adopt accepted commit**"),p["summary"].replace("\nAcceptance reason · ", t("\nAcceptance reason · ")),
        t("React to this message with ✅ within 10 minutes to create the branch. No push or merge.")
        +t("\nFor another commit message use `!glad work adopt {source} {branch} | Message`. Choose another author on the host "
           "with `--author`.", source=p["source"], branch=p["branch"]),
        f"gladsheim adopt branch {room} --source {p['source']} --branch {p['branch']}"+(" --message TEXT" if message else ""))
    if refusal:
        say(refusal)
        return
    card=b.send(root,"adopt-"+post["id"],body)
    # ponytail: no --onto here, another target branch is chosen in the terminal.
    sources.remember(b,card,root,["adopt","branch",room,"--ticket",ticket,"--source",p["source"],
        "--branch",p["branch"],*text,"--approve",p["approval"]],scope="mm:git:"+root)


def card(b, room, root, post, signature, body, binding):
    msg=post["id"]
    b.checked(root,msg,signature(post))
    approval=hashlib.sha256(binding.encode()).hexdigest() if binding.count(":")>=3 else binding
    code=b.approvals.grant("mm:work:"+room,approval,replace=True)
    body+=t(" Valid for 10 minutes.")
    receipt=b.send(root,"work-"+msg,body)
    b.db.execute("INSERT OR REPLACE INTO work_cards VALUES(?,?,?,?,?,?,?,?)",
        (room,root,msg,signature(post),receipt,code+":"+binding,body,int(time.time())))


def judgment(plan, review):
    profile=review.get("profile",plan["reviewer"])
    reasons=[t("Assignment plan")] if profile==plan["reviewer"] else []
    reasons.extend(review.get("paths",[]))
    verdict={"pass":t("passed"),"fix":t("correction needed"),"question":t("question"),None:t("no verdict yet")}[review.get("verdict")]
    if review.get("verdict")=="question":
        verdict+=" · "+{
            "requirements":t("Requirements · Answer the question about the requirement."),
            "permission":t("Permission · Start a new assignment to extend permissions."),
            "environment":t("Environment · Fix the environment before continuing."),
        }.get(review.get("reason"),t("Other · Answer the question."))
    return safe(t(
        "Verdict by {profile} · {verdict} · Reason: {reasons}",
        profile=profile, verdict=verdict, reasons=', '.join(reasons),
    ))


def codex_login():
    return t(
        "Codex needs a ChatGPT login in `auth.json`. Set `cli_auth_credentials_store = \"file\"` in the Codex "
        "configuration on the engine host and run `codex login` again."
    )


def codex_sandbox():
    return t("Codex sandbox check failed. Update Codex on the engine host and run `gladsheim doctor`.")


def reason(message):
    if texts.current == "en":
        return safe(message)
    if message.startswith("Codex needs a ChatGPT login in auth.json"):
        return codex_login()
    if message.startswith("Codex sandbox check failed"):
        return codex_sandbox()
    if message.startswith("Insufficient budget for the writer"):
        return t("Too few turns left for implementation and review.")
    if message.startswith("Insufficient budget"):
        return t("Too few turns left for all required reviews.")
    if message.startswith("Correction or turn limit"):
        return t("Correction or turn limit reached.")
    if message.startswith("Owner decision required"):
        question=message.removeprefix("Owner decision required").lstrip(".: ").removesuffix(
            ". Owner can inspect retained work or cancel and replan.")
        return t("Question: ")+safe(question) if question else t("A question is open.")
    if message.startswith(("Project permissions changed","Authority expired")):
        return t("Approval no longer valid.")
    if message.startswith("Approved time elapsed"):
        return t("Approved time elapsed.")
    if message.startswith("Room paused"):
        return t("Room paused. Resume the room to continue.")
    if message.startswith("Binary change outside the text-only scope"):
        return t("Binary changes are outside the approved text-only scope.")
    if message.startswith("room, decision"):
        return t("The room, decision or approved scope changed.")
    if message.startswith(("writer checkout changed","Writer checkout changed","The permitted checkout changed")):
        return t("The working copy changed.")
    if message.startswith("Red-green "):
        return t("Correction queued for red-green.")
    if message.startswith("Project test failed. Correction queued"):
        return t("Project test failed. Correction queued.")
    if message.startswith(("Project setup did not finish","Project setup changed")):
        return setup_failed(message)
    if message.startswith(("Project test stopped","stopped after","Owner stopped the work")):
        return t("Project test stopped or timed out.")
    if message.startswith(("Project test ","The project test needs")):
        return t("Could not start the project test. Check in the terminal.")
    if message.startswith("The project test must pass"):
        return t("The project test must pass.")
    if message.startswith("Unresolved conflict markers"):
        return t("Unresolved conflict markers in the saved worktree.")
    if message.startswith("The writer undid the whole change"):
        return t("The correction undid the whole change.")
    if message.startswith(("Client output line exceeds", "answer exceeds the pilot limit")):
        return t("The client output was too large.")
    if message.startswith("Usage limit reached"):
        return t("Usage limit reached.")
    if message.startswith(("Start or receipt uncertain","Client receipt uncertain")):
        return t("Start or answer unconfirmed.")
    known,_,said=message.removesuffix(". Owner can inspect retained work or cancel and replan.").partition(": ")
    if known in ("The client finished without an answer","The sign-in expired during the work",
                 "The provider ended the call without an answer"):
        text={"The client finished without an answer":t("The client returned an empty answer."),
              "The sign-in expired during the work":t("The client needs a new login.")}.get(known,t("Expected answer missing."))
        return text+(" "+t("Provider: {message}",message=safe(said)) if said else "")
    if message.startswith("No prompt was sent."):
        if "auth.json" in message:
            return codex_login()
        return t("The client could not start.")+(" "+t("Sign in again.") if " login" in message else "")
    if message.startswith(("Missing structured response","Missing independent verdict")):
        return t("Expected answer missing.")
    return ""


def local_notice():
    return t(
        "For information only. In the terminal press `/` and type the room number. Press **8** in the room "
        "to review and accept."
    )


def notice(item):
    state=item["state"]
    status={"complete":t("ready for acceptance"),"held":t("held"),"uncertain":t("outcome uncertain")}[state]
    if "local" in item:
        status=t("complete") if state=="complete" else status
        return (t(
            "**Assignment in the terminal · {status}** · Room `{local}`\n{notice}",
            status=status, local=item['local'], notice=local_notice(),
        ))
    plan=item["assignment"]
    lines=[t("**Assignment · {status}**", status=status),safe(plan["task"]), t("Writer: ")+safe(plan["writer"])]
    lines.extend(judgment(plan,review) for review in plan["reviews"])
    test={True:t("passed"),False:t("failed"),None:t("no result yet")}[plan["passed"]]
    if red_green(plan):
        lines.append(red_green(plan))
    if plan.get("base_failed"):
        lines.append(base_failed())
    lines.append(t("Project test: ")+(test if plan["project_test"] else t("not configured · diff check only")))
    if state!="complete":
        lines.append(reason(plan["reason"]) or t("Could not safely continue the assignment."))
    lines.append(t("See `!glad work` for details."))
    asked=any(r.get("verdict") == "question" for r in plan["reviews"])
    lines.append(answer() if plan.get("awaiting_answer") else after_question() if asked else next_step(item))
    return "\n".join(lines)


def assignment_text(order):
    plan=order["plan"]
    policy=plan.get("policy") or {}
    scope=plan["scope"]
    if scope=="ordinary project text files only":
        scope=t("ordinary project text files only")
    lines=[t("Assignment: {task}", task=plan['task']),t("Base: {base}", base=plan.get('review_base',plan['base']) or t("pending")),
           t("Scope: {scope}", scope=scope),t("Criteria: {criteria}", criteria=plan['criteria']),t("Tests: {tests}", tests=plan['tests']),
           t("Writer: {writer}", writer=plan['writer']),t("Reviewer in the assignment plan: {reviewer}", reviewer=plan['reviewer']),
           t(
               "Limits: {budget} calls · {duration} · corrections (fixes) {fixes}",
               budget=plan["budget"], fixes=plan["fixes"],
               duration=t("1 minute") if plan["minutes"] == 1 else t("{minutes} minutes", minutes=plan["minutes"]),
           )]
    if plan.get("red_green"):
        lines.append(t(
            "Red-green: After the project test passes, run it again on the base with only the test changes. "
            "A pass there or missing test changes costs one correction. A build failure counts as a failure."
        ))
    choice=plan["choices"].get(plan["reference"])
    if isinstance(choice,dict) and choice.get("revision"):
        lines.append(t(
            "Room: {room_revision} · Point: {revision}",
            room_revision=plan['room_revision'], revision=choice['revision'],
        ))
    if not plan["reference"]:
        lines.extend(f"{key}: {value if isinstance(value,str) else value['task']}" for key,value in plan["choices"].items())
    if policy:
        lines.extend([t("Project: {project}", project=policy.get('source','work-policy.json')),
                      t("Files: ")+(", ".join(policy.get("files",[])) or t("project files except dotfiles, files in dot directories and agent instruction files (AGENTS.md, CLAUDE.md and variants)")),
                      t("Project test: ")+(" ".join(policy.get("test",[])) or t("diff check only"))])
        if policy.get("setup"):
            lines.append(t(
                "Project setup: {setup} · runs in each fresh checkout before implementation and before the test, "
                "with the same rights and time limit",
                setup=" ".join(policy["setup"]),
            ))
        lines.extend([
                      t("Test duration: up to {duration}", duration=t("1 minute") if policy.get("test_minutes") == 1
                        else t("{minutes} minutes", minutes=policy.get("test_minutes", 15))),
                      t("Additional read access: ")+(", ".join(policy.get("test_read",[])) or t("none")),
                      t("No sandbox. The test can read and change your files and use the network.")
                      if policy.get("test_unsandboxed") else t("In a sandbox without network access."),
                      t("Separate sessions in private working copies. No push or merge.")])
        if policy.get("gjallarhorn"):
            lines.append(t("Gjallarhorn checks every command and edit during implementation."))
        if plan.get("follow_up") and policy.get("test"):
            lines.append(t("The test runs on the base first. Failure after implementation costs one correction."))
        for rule in policy.get("review_files",[]):
            path,profile=rule.split("=",1)
            lines.append(t("{profile} reviews changes to {path}.", path=path, profile=profile))
        if "possible_calls" in order:
            lines.append(t(
                "Up to {possible_calls} calls including all reviews and corrections.",
                possible_calls=order['possible_calls'],
            ))
    if order["missing"]:
        lines.append(t("Fill in: ")+", ".join(order["missing"]))
    return secret_notice(order) + safe("\n".join(lines))


def acceptance(b, room, root, post, signature, order, say, explanation):
    if order["state"]!="complete":
        say(t("Cannot accept. ")+next_step(order))
        return
    plan=order["plan"]
    if plan["transport"]!="native":
        say(next_step({"state":"rehearsed"}))
        return
    diff=order.get("diff")
    if not diff:
        say(t("Diff unavailable. Check the working copy with 8 in the terminal."))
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
        counts=t("binary") if f["added"] is None else f"+{f['added']} −{f['removed']}"
        if f.get("non_utf8"):
            counts+=" · "+t("non-UTF-8")
        files.append(counts+"  "+f["path"])
    listing=literal("\n".join(files) or t("No changes"))
    msg=post["id"]
    def blocks(key,text,language=""):
        for receipt, part in b.parts(f"{key}-{msg}", text, block=language):
            b.checked(root,msg,signature(post))
            b.send(root, receipt, part)

    text=literal(diff["text"])
    note=""
    changed=[]
    for f in diff.get("changed_tests",[]):
        status={"added":t("added"),"changed":t("changed"),"deleted":t("deleted")}[f["status"]]
        counts=t("binary") if f["added"] is None else f"+{f['added']} −{f['removed']}"
        skip=t(" · new skip marker") if f["skip"] else ""
        changed.append(f"{status} {counts}  {f['path']}{skip}")
    if changed:
        tests=literal(t("Changed test files\n")+"\n".join(changed))
        blocks("tests",tests)
        note+="```\n"+tests+"\n```\n" if len(tests)<=500 else t("See changed test files above.\n")
    if red_green(writer):
        note+=red_green(writer)+"\n"
    if len(text)>4*3500 or len(list(b.parts("diff-"+msg,text,block="diff")))>4:
        note+=(t(
            "**Incomplete diff.** Only the file list is shown. Lines omitted: {lines}. Press **8** in the "
            "terminal for the full diff.\n",
            lines=diff['lines'],
        ))
    else:
        blocks("diff",text,"diff")

    if writer.get("summary"):
        summary=t("Implementation summary\n")+literal(writer["summary"])
        if len(summary)>500:
            blocks("summary",summary)
        else:
            note+="```\n"+summary+"\n```\n"
    if result.get("base_test",{}).get("test_status")=="failed":
        note+=base_failed()+"\n"
    test=writer["tests"]
    if test=="diff-check passed, no project test configured":
        test=t("diff-check passed, no project test configured")
    else:
        test=test.replace("passed",t("passed"),1).replace("(unsandboxed)",t("(unsandboxed)"),1).replace("Possible secrets removed",t("Possible secrets removed"),1).replace("Long lines removed",t("Long lines removed"),1)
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
        verdicts="".join(label+"\n" for label,_ in reviews)+t("See reasons above.\n")
        if len(verdicts)+len(note)>2200:
            verdicts=t("See verdicts and reasons above.\n")
    if order.get("criterion_table"):
        table = literal(criterion_table(order["criterion_table"]))
        if len(note+verdicts+table) > 2100:
            blocks("criteria",table)
            verdicts += t("See criterion verdicts above.\n")
        else:
            verdicts += "```\n" + table + "\n```\n"
    limits=limit_text(order.get("limits",[]))
    base=plan.get("review_base",plan["base"])
    if "review_base" in plan:
        note=t("Includes changes from the handing session at `{base}`.\n", base=plan['base'])+note
    header=(t("**Accept local revision?**\nReviewed commit `{revision}`\nBase `{base}`\n", revision=revision, base=base)+note)
    details=(t(
        "Project test and reviews\n```\n{test}\n```\n{verdicts}Limits · {budget} calls · {duration} · "
        "{corrections}\n",
        test=literal(test)[:500], verdicts=verdicts, budget=plan["budget"],
        duration=t("1 minute") if plan["minutes"] == 1 else t("{minutes} minutes", minutes=plan["minutes"]),
        corrections=t("1 correction") if plan["fixes"] == 1 else t("{fixes} corrections", fixes=plan["fixes"]),
    ))
    if limits and len(header+details+limits)>3300:
        blocks("limits",limits)
        limits=t("See usage limits above.")
    if limits:
        details+=limits+"\n"
    if len(header+details+listing)>3300:
        blocks("files",listing)
        listing=t("Files: {count} · list above", count=len(files))
    body=header+"```\n"+listing+"\n```\n"+details+t("React to this message with ✅ to accept only this commit. No push or merge.")
    binding="accept:"+revision+":"+order["stamp"]
    if explanation:
        body+=t("\nAcceptance reason: ")+safe(explanation)
        if len(body)>3900:
            say(t("Reason too long for the card. Shorten it."))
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
        return t("Assignment running · ") + step_text(step, True)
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
            b.update(msg, root, stamp, t("Assignment no longer running. Check `!glad work`."), set())
        del b.work_posts[room]
        b.last.pop(msg, None)


def request(b, room, root, post, op, question, signature, say, order=None):
    command,_,explanation=question.partition("|")
    accepting=op=="work" and command.strip().lower()=="accept"
    parts=question.split(None,1)
    explicit = command_words(str(post.get("message","")))[:1] == ["!glad"]
    answering=op=="work" and question.lower().split(None,1)[:1]==["answer"] and explicit
    if answering and (not room or not post.get("root_id") or len(parts)!=2):
        say(t("Reply in the original thread with `!glad work answer Text`."))
        return
    if accepting and (not room or not post.get("root_id")):
        say(t("Reply in the original assignment thread with `!glad work accept`."))
        return
    # An explicit `!glad work adopt|handover`, also mistyped or in the wrong phase,
    # is answered here and never becomes an assignment.
    if op=="work" and not accepting and not answering and explicit and b.call("intent","--",question)["git"]:
        handoff(b,room,root,post,question,say)
        return
    proposing = not accepting and not answering and op in ("work","fix") and bool(question) and question not in ("pause","resume","stop")
    # A proposal can open a dedicated thread from the current channel topic.
    # Editing, approval and lifecycle controls stay in that exact thread.
    if not room or (not post.get("root_id") and not (b.conversation and proposing)):
        say(t("Reply in the Git review. Try !glad work Codex implements, Claude reviews."))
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
                    say(t("Try !glad fix red-green Fix the bug."))
                    return
                flags.append("--red-green")
                question=rest[0]
                continue
            if word not in ("--template","--criteria"):
                break
            match = re.match(r'(--template|--criteria)\s+(?:"([^"]+)"|([^"\s]+))\s+(.+)', question, re.S)
            if not match or match[1] in options or (match[2] or match[3]).startswith("-"):
                say(t(
                    "Try !glad work --template \"Acceptance\" --criteria \"Tests pass\" Codex implements, Claude"
                    " reviews."
                ))
                return
            options[match[1]] = match[2] or match[3]
            question = match[4]
        flags.extend(part for pair in options.items() for part in pair)
        order=work("plan",*(["--direct"] if op=="fix" else []),*flags,"--",question)
        b.db.execute("INSERT OR REPLACE INTO work_threads VALUES(?,?,?)",(room,root,order["plan"]["ticket"]))
    else:
        order=order or work("status")
        if order["state"] == "none":
            say(t("No assignment in this review. Start with `!glad work Assignment` or `!glad fix Assignment`."))
            return
        if b.one("SELECT ticket FROM work_threads WHERE room=? AND root=?",room,root)!=order["plan"]["ticket"]:
            say(t("This assignment belongs to another room. Open the original thread or press 8 in the terminal."))
            return
        if answering:
            result=order.get("result") or {}
            stamp=result.get("answer_stamp")
            if (order["state"]!="held" or not stamp or not result.get("awaiting_answer")
                    or post["create_at"] < result["history"][-1]["asked_at"]*1000):
                say(t("No matching question. Check `!glad work`."))
                return
            try:
                work("answer","--expected",stamp,"--",parts[1])
            except Blocked as error:
                detail=getattr(error,"detail","")
                say((reason(detail) or t("Answer unconfirmed."))+t(" Check `!glad work`."))
                return
            say(t("Answer saved. Check `!glad work` for status."))
            return
        if accepting:
            acceptance(b,room,root,post,signature,order,say,explanation.strip())
            return
        if op=="work" and question in ("pause","resume"):
            order=work(question)
        elif op=="work" and question=="stop":
            order=work("cancel",order["stamp"])
            b.db.execute("DELETE FROM work_cards WHERE room=?",(room,))
        elif op=="adjust" and order["state"]=="draft":
            key, _, value=question.partition(" ")
            if key.lower() in ("writer","reviewer"):
                choices=seats(b,room,order)
                value=value.strip()
                named=[p["seat"] for p in b.call("show",room)["participants"] if p["label"].casefold()==value.casefold()]
                value=choices.get(value.lower()) or choices.get("".join(named),value)
                if value not in choices.values():
                    labels=", ".join(choices).upper()
                    say(t("Available seats in this thread: ")+labels+t(". Draft kept.")
                        if labels else t("No matching profile. Check the draft in the terminal."))
                    return
            order=work("set","--expected",order["stamp"],"--",key.lower(),value)
        elif op=="drop" and order["state"]=="draft":
            order=work("cancel",order["stamp"])
            b.db.execute("DELETE FROM work_cards WHERE room=?",(room,))
    if order["state"]!="draft":
        notice = limit_text(order.get("limits", []))
        result=order.get("result") or {}
        state={"queued":t("queued"),"running":t("running"),"paused":t("paused"),"held":t("held"),
               "uncertain":t("execution uncertain"),"complete":t("reviewed"),"accepted":t("accepted"),
               "cancelled":t("ended")}.get(order["state"],t("check in the terminal"))
        title=t("Handed over assignment") if order["plan"].get("delegated") else t("Implementation")
        history=result.get("history",[])
        # An ended assignment needs no advice about its last question.
        asked = order["state"]=="held" and history and history[-1].get("verdict") == "question" and not history[-1].get("answer") and not result.get("awaiting_answer")
        step = after_question() if asked else next_step(order)
        lines=[title+" · "+state,step,notice]
        if result.get("base_test",{}).get("test_status")=="failed":
            lines.append(base_failed())
        if "started" in result:
            lines.append(t("Calls so far: {started}", started=result['started']))
        lines.append(reason(result.get("message","")))
        if result.get("acceptance_reason"):
            lines.append(t("Acceptance reason: ")+safe(result["acceptance_reason"]))
        if order.get("criterion_table"):
            lines.append(criterion_table(order["criterion_table"]))
        for item in history:
            if item.get("answer"):
                lines.append(t("Question: ")+safe(item["finding"])+t("\nAnswer: ")+safe(item["answer"]))
                continue
            if item["role"]=="writer":
                # Only the latest account counts.
                if item.get("summary") and not any(later["role"]=="writer" for later in history[history.index(item)+1:]):
                    lines.append(t("Implementation summary: ")+safe(item["summary"]))
                lines.append("Commit "+item["revision"])
                if red_green(item):
                    lines.append(red_green(item))
                if item.get("tests_passed") is False:
                    # Without a verdict the test did not fail.
                    lines.append({"failed":t("Project test failed."),"timeout":t("Project test stopped or timed out."),
                                  "stopped":t("Project test stopped or timed out.")}.get(
                        item.get("test_status","failed"),t("Could not start the project test. Check in the terminal.")))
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
        body = "\n".join(line for line in lines if line)
        active = order["state"] in ("queued", "running")
        if len(body) > 3400:
            for key, part in b.parts("order-"+post["id"], body):
                b.checked(root, post["id"], signature(post))
                b.send(root, key, part)
            if not active:
                return
            # The report stays above. Only this post follows the assignment.
            body = "\n".join(line for line in lines[:3] if line)
        if active:
            ticket = order["plan"]["ticket"]
            text = live_status(b.call("show", room), ticket, body)
            if text is not None:
                b.work_posts.setdefault(room, (post["id"], root, signature(post), ticket, body))
                body = text
        say(body)
        return
    live=order["plan"]["transport"]=="native"
    heading=t("Implementation · Draft for real model calls") if live else t("Dry run only · no model calls or project changes")
    body="**"+heading+"**\n"+assignment_text(order)
    choices=seats(b,room,order)
    if choices:
        labels=" · ".join(f"{key.upper()} {profile}" for key,profile in choices.items())
        example=next(iter(choices)).upper()
        body+=t(
            "\nProfiles: {labels}\nChange with `!glad adjust writer {example}` or `!glad adjust reviewer "
            "{example}`.",
            labels=labels, example=example,
        )
    body+=t("\nChange the criterion with `!glad adjust criteria Test passed`. !glad drop discards the draft.")
    if len(body)>3400:
        say(t("Long draft. Press 8 in the same review in the terminal to inspect and edit it."))
        return
    if order["missing"]:
        say(body)
        return
    action=t("the entire assignment") if live else t("only this dry run")
    body+=t("\nReact to this message with ✅ to approve {action}.", action=action)
    card(b,room,root,post,signature,body,order["stamp"])


def refusal(error):
    detail=getattr(error,"detail","").lower()
    for key,reason in (
        ("required isolation",t("Required isolation unavailable")),
        ("current reviewed revision",t("Approval no longer matches the reviewed revision")),
        ("project test",t("Project test has not passed for this commit")),
        ("policy",t("Assignment permission expired")),
        ("permission",t("Assignment permission missing")),
        ("room, decision",t("Room, decision or scope changed")),
        ("profiles",t("Selected profiles no longer allowed")),
        ("specific reviewer",t("Required review missing")),
        ("checkout changed",t("Working copy changed since review")),
    ):
        if key in detail:
            return reason+t(" – nothing changed.")
    return t("Acceptance unconfirmed. Check `!glad work`.")


def reactions(b, signature):
    for room,root,msg,stamp,card,token,body,created in b.db.execute("SELECT * FROM work_cards").fetchall():
        code,_,binding=token.partition(":")
        accepting=binding.startswith("accept:")
        try:
            if time.time()>created+600:
                if b.tell(root,"expiry-"+card,t("Acceptance expired. Check again with `!glad work accept`.")
                          if accepting else t("Draft expired. Check again with !glad work.")):
                    b.db.execute("DELETE FROM work_cards WHERE room=?",(room,))
                continue
            at=b.channel.approval(card)
            if at is None:
                continue
            b.checked(root,msg,stamp)
            p=b.channel.get(card)
            if (p["user_id"]!=b.channel.bot or p["root_id"]!=root or p["message"]!=body
                    or p["channel_id"]!=b.channel.channel
                    or p.get("edit_at") or p.get("delete_at") or at<p["create_at"]
                    or b.one("SELECT room FROM active_threads WHERE root=?",root)!=room):
                raise Blocked("Assignment changed")
        except (Blocked, OSError) as error:
            if transient(error):
                continue
            if b.tell(root,"held-"+card,t("Approval unconfirmed. Check !glad work.")):
                b.db.execute("DELETE FROM work_cards WHERE room=?",(room,))
            continue
        try:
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
            body = t("Approval confirmed. ") + next_step(order)
            if order["state"] in ("queued", "running"):
                b.send(root, "notice-"+msg, body)
                b.work_posts[room] = (msg, root, stamp, order["plan"]["ticket"], body)
            else:
                b.send(root, "approved-"+card, body)
        except (Blocked, subprocess.SubprocessError) as error:
            try:
                b.checked(root,msg,stamp)
                b.send(root,"held-"+card,t("Room paused. Draft kept. Send `!glad resume`, then `!glad work` for a new card.")
                       if getattr(error,"detail","").startswith("Room paused") else t("Approval unconfirmed. Check !glad work."))
            except Blocked:
                pass
