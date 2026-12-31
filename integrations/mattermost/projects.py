"""A link proposes an allowlisted source. Only an approved snapshot starts work."""

import json
import re
import subprocess
import time

import addressing
import sources
from texts import t
from transport import Blocked, InvalidPost

SLUG = re.compile(r"[A-Za-z0-9][A-Za-z0-9-]{0,38}/[A-Za-z0-9_.-]{1,100}")


def offer(bridge, p, root, room, name, say, signature, *, detailed):
    """Availability is a channel property. A checkout belongs to one review."""
    sources.refresh(bridge)
    body = sources.inventory(bridge)
    if name and name not in bridge.projects:
        say(body + t("\nThis project is not enabled."))
        return
    try:
        detail, active = bridge.context(room, detailed=detailed)
    except (Blocked, OSError, subprocess.SubprocessError) as error:
        if p.get("root_id") or "room was deleted" not in getattr(error, "detail", ""):
            say(body + t("\nConversation context unavailable. No model started."))
            return
        bridge.db.execute("DELETE FROM links WHERE root=?", (root,))
        room = None
        detail, active = bridge.context(None, detailed=detailed)
    body += "\n\n" + detail
    if not bridge.projects or (active and not name):
        if active and bridge.projects:
            body += t("\nSelect another repository with `!glad context NAME`.")
        say(body)
        return
    saved = bridge.one("SELECT data FROM proposals WHERE root=?", root)
    ticket = json.loads(saved) if saved else {}
    if saved and not ticket.get("attach"):
        say(body + t("\nReview proposal pending. See `!glad refresh` or discard with `!glad cancel`."))
        return
    if saved and not name:
        if 0 < deadline(bridge,ticket) < int(time.time()*1000):
            say(body + t("\nSelection expired. Renew with `!glad refresh`."))
        elif ticket.get("ready"):
            say(body + t(
                "\n**{name}** selected for your next question {scope}. Clear with `!glad cancel`.",
                name=ticket['name'], scope=scope_hint(ticket),
            ))
        elif ticket.get("attach") and not ticket.get("pin"):
            say(body + t("\nReply with the project number."))
        else:
            say(body + t("\nThis thread has a proposal. See it again with `!glad refresh`."))
        return
    if len(bridge.projects) > 1 and not name:
        data = dict(origin=p["id"], stamp=signature(p), room=room, remote=False,
                    attach=True, names=list(bridge.projects))
        bridge.db.execute("INSERT INTO proposals VALUES(?,?)", (root,json.dumps(data)))
        say(body + t("\nChoose a number for a review in this thread. Try `!glad pick 1`.")
            + (t(" The number alone works too.") if bridge.conversation else ""))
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
            if int(time.time()*1000) > deadline(bridge,ticket,"renewable"):
                # Nobody can use or renew it any more. The topic goes on.
                bridge.db.execute("DELETE FROM proposals WHERE root=?", (root,))
                continue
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
        action = (t("Approve the preview there with ✅.") if pin and selection_current(bridge,ticket)
                  else t("Renew the preview there with `!glad refresh`."))
        return (t(
            "{title} · Your question in the original project thread awaits approval. {action} Cancel with "
            "`!glad cancel` in the channel or the original thread. No model received this message.",
            title=title, action=action,
        ))
    where = t("in the channel or the selection thread") if ticket.get("channel") else t("here in the thread")
    return (t(
        "{title} selected. Ask your next question {where}. Roll with `!glad d20 Question` or clear with "
        "`!glad cancel`. No new checkout yet.",
        title=title, where=where,
    ))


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
    return t("in the channel or here in the thread") if ticket.get("channel") else t("here in the thread")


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
    if (passive or ticket.get("room") and ticket.get("ready")) and int(time.time()*1000) > deadline(bridge,ticket,"renewable"):
        # Nobody can use or renew it any more. The conversation goes on.
        bridge.db.execute("DELETE FROM proposals WHERE root=?", (root,))
        return "next"
    return "use"


def github_alias(spec):
    """A pinned URL is only an alias. It must never trigger a public lookup."""
    return spec.get("github_snapshot", spec.get("github_pinned", spec.get("github")))


def unavailable(projects, *, first):
    reason = (t("Source not enabled. ") if first else t("A link alone gives models no read access. "))
    return (reason + (t("Enabled projects: ") + ", ".join(projects) + ". "
                      if projects else t("No Git project configured in this channel. "))
            + t(
                "The operator must enable a local copy and commit on the engine host. For a private "
                "repository they can link the URL to this revision. The request stays in the original "
                "thread. After setup use `!glad refresh` there to preview or `!glad cancel` to discard. No "
                "checkout or model call."
            ))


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
        return (t(
            "This request lacked project approval. Use `!glad refresh` in the original thread to check for "
            "access. No model call."
        ))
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


def material_error():
    return t(
        "Source unavailable. Check the full link for public GitHub issues and pull requests. Paste the text "
        "for private or missing items. All sources together must fit in 64 KiB. Nothing sent."
    )


def material_summary(pin):
    lines = []
    for item in pin.get("material", []):
        when = item.get("snapshot", "").removeprefix("Snapshot ")
        lines.append(t("Source · `{label}` · {bytes} bytes", label=item['label'], bytes=item['bytes'])
                     + (t(" · as of {when}", when=when) if when else "") + f" · SHA-256 `{item['sha256']}`\n")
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


# The bridge waits for this download. A control command stays valid for 120 seconds.
FIRST_DOWNLOAD = 100


def take(bridge, root, pin, request, *flags):
    """Everything shown is compared again by the engine. Returns its refusal, if any."""
    return bridge.call("offer","take","--scope","mm:"+root,
                       "--source",json.dumps(bridge.projects.get(pin["name"]),sort_keys=True),
                       "--pin",json.dumps(pin),*flags,"--",request,
                       **({"timeout":FIRST_DOWNLOAD} if pin.get("download") and "--hold" not in flags else {})).get("refused")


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
        ended = sources.cancel(bridge, root)
        db.execute("DELETE FROM proposals WHERE root=?", (root,))
        said = [t("Proposal discarded. Conversation kept.")] if ticket else []
        if ended == "download":
            said.append(t("Download stopped. Nothing added."))
        elif ended and not ticket:
            said.append(t("Source preview discarded. Nothing changed."))
        say(" ".join(said) or t("No pending proposal."))
        return
    pending = db.execute("SELECT stage,jobs FROM pending JOIN active_threads USING(root) WHERE room=?", (room,)).fetchall()
    # A question among participants gives way only until its turn starts.
    asked = [job for stage, jobs in pending if stage == "asked" for job in json.loads(jobs)]
    running = any(stage != "asked" for stage, _ in pending) or asked and any(
        j["job"] in asked and (j["state"] in ("queued", "reserved") or j.get("answer"))
        for j in bridge.call("show", room)["jobs"])
    if op == "back":
        if running:
            say(t("Round in progress. Wait for it to finish or use !glad stop."))
            return
        if db.execute("DELETE FROM review_threads WHERE root=?", (root,)).rowcount:
            db.execute("DELETE FROM proposals WHERE root=?", (root,))
            say(t("Back in the conversation. The review remains available in the terminal."))
        else:
            say(t("No parent conversation."))
        return
    if (ticket or op in ("source", "link", "attach")) and bridge.one("SELECT 1 FROM review_threads WHERE root=?", root):
        # One thread keeps one parent. A second level would lose the way back.
        say(t("This thread already switched to another room. Return with `!glad back` first or send the command in the channel. Nothing started."))
        return
    if running:
        say(
            t("Round in progress. Wait for answers before changing projects.")
            + (t(" Check again with !glad refresh.") if reaction is not None else "")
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
                say(t("No unchanged GitHub link in the first post. Send a new request."))
                return
        ticket = dict(
            origin=origin["id"], stamp=signature(origin), room=room, remote=op == "link"
        )
        if op == "source":
            ticket["name"] = question.split()[0] if question else ""
        db.execute("DELETE FROM proposals WHERE root=?", (root,))
    elif not ticket or ticket["room"] != room:
        say(
            t("No current proposal. Share an enabled link or use !glad source NAME Question.")
        )
        return
    if (op in ("start","use") and "args" not in ticket and not sources.refresh(bridge)
            and (ticket.get("pin") or {}).get("name") not in bridge.room_projects):
        say(t("Cannot check the enabled sources. Nothing started. Check again with !glad refresh."))
        return
    try:
        original = bridge.channel.get(ticket["origin"])
    except InvalidPost:
        if not ticket.get("attach") and not ticket.get("renewal"):
            raise
        bridge.approvals.withdraw(f"mm:{root}")
        db.execute("DELETE FROM proposals WHERE root=?", (root,))
        say(t("Selection withdrawn or changed. This question was not sent. Send it again to continue the conversation or select a repository with `!glad repos`."))
        return
    if signature(original) != ticket["stamp"]:
        if ticket.get("attach") or ticket.get("renewal"):
            db.execute("DELETE FROM proposals WHERE root=? AND data=?", (root,saved))
            say(t("Selection edited. Nothing started. Select again with !glad repos."))
            return
        if op!="refresh":
            say(t("Original question edited. Nothing started. Preview the change with !glad refresh."))
            return
        words=addressing.command_words(original["message"].strip(), 3)
        if (ticket["remote"] and original.get("file_ids") or original.get("type") or original.get("props",{}).get("from_webhook")
                or (not ticket["remote"] and (words[:2] not in (["!glad","source"],["!glad","project"]) or len(words)<3))):
            say(t("Source no longer unique. Propose it again with !glad source NAME Question."))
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
            say(t("Resend the question with its sources."))
            return
        names, request = [None], text[-ticket["length"]:]
    elif ticket.get("renewal"):
        names = [ticket["name"]] if ticket["name"] in bridge.projects else []
        request = re.sub(r"^!glad\s+(?:next|w20|d20)\s+", "", text, flags=re.I)
        if not request or len(request.encode())>8192 or request == "-":
            say(t("Ask a question of at most 8192 UTF-8 bytes."))
            return
    elif ticket.get("attach") and not ticket["remote"]:
        names = ticket.get("names") or [ticket["name"]]
        if ("names" in ticket and names != list(bridge.projects)) or any(name not in bridge.projects for name in names):
            db.execute("DELETE FROM proposals WHERE root=? AND data=?", (root,saved))
            say(t("Project list changed. Check !glad repos."))
            return
        request = ""
    elif ticket["remote"]:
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
                    say(t("Try `!glad source NAME --issue URL Question`."))
                    return
                issues.append(fields[1])
                request = fields[2]
            elif fields[0] == "--test":
                test = True
                request = request[len("--test"):].strip()
            elif fields[0] == "--base":
                if base or len(fields) < 2 or fields[1].startswith("-"):
                    say(t("Try `!glad source NAME --base main Question`."))
                    return
                base = fields[1]
                request = fields[2] if len(fields) == 3 else ""
            elif fields[0] == "--criteria":
                match = re.match(r'--criteria\s+(?:"([^"]+)"|([^"\s]+))(?=\s|$)', request)
                if criteria or not match or (match[1] or match[2]).startswith("-"):
                    say(t("Give criteria such as --criteria \"All tests pass\"."))
                    return
                criteria = match[1] or match[2]
                request = request[match.end():].strip()
            elif fields[0] == "--template":
                match = re.match(r'--template\s+(?:"([^"]+)"|([^"\s]+))(?=\s|$)', request)
                if template or not match or (match[1] or match[2]).startswith("-"):
                    say(t("Give a template such as `!glad source NAME --template \"Requirements and rules\" Question`."))
                    return
                template = match[1] or match[2]
                request = request[match.end():].strip()
            else:
                break
        if criteria and not template:
            say(t("Criteria replace those of a template. Add `--template NAME` or write them into the question."))
            return
    if not names:
        # Keep a reference to the original post, never an old approval or its contents.
        waiting = {k: ticket[k] for k in ("origin", "stamp", "remote", "room", "name",
                                          # A renewal keeps its question, its place in the channel and its order.
                                          "renewal", "channel", "topic", "discussion") if k in ticket}
        waiting["unavailable"] = True
        db.execute("INSERT OR REPLACE INTO proposals VALUES(?,?)", (root, json.dumps(waiting)))
        if ticket["remote"]:
            if not sources.offer(bridge, root, ticket["origin"], text):
                say(t(
                    "Checking links without host credentials. Suggestions will appear here. No checkout or "
                    "model call yet."
                ))
            return
        say(unavailable(bridge.projects, first=True))
        return
    ticket.pop("unavailable", None)
    if not ticket.get("attach") and not request and room:
        request = bridge.call("show", room)["question"]
    if not request and not ticket.get("attach"):
        request = t("Review this commit.")
    if len(request.encode()) > 8192 or request == "-":
        say(t("Shorten the question to at most 8192 UTF-8 bytes."))
        return

    def save():
        db.execute(
            "INSERT OR REPLACE INTO proposals VALUES(?,?)", (root, json.dumps(ticket))
        )

    def withdrawn():
        if not room and not (ticket.get("channel") and current_topic(bridge)):
            # No conversation to return to, so the selection can be confirmed again.
            say(t("Approval withdrawn or changed. Nothing started. Select again with !glad refresh."))
            return
        bridge.approvals.withdraw(f"mm:{root}")
        db.execute("DELETE FROM proposals WHERE root=?", (root,))
        say(t("Selection withdrawn or changed. This question was not sent. Send it again to continue the conversation or select a repository with `!glad repos`."))

    if op in ("start", "use"):
        if ticket.get("channel") and (not bridge.conversation or ticket["topic"] != current_topic(bridge)):
            say(t("Current conversation changed. Nothing started. Select again with !glad repos."))
            return
        pin = ticket.get("pin")
        key = ticket.get("code")
        if not pin or not key or (op == "start" and question != key):
            say(t(
                "Approval does not match the current preview. Nothing started. Use !glad refresh in this "
                "thread to see the draft."
            ))
            return
        row=db.execute("SELECT stamp,created FROM previews WHERE post=? AND root=? AND code=? AND consumed=?",
                       (ticket["preview"],root,key,int("ready" in ticket))).fetchone()
        vote = reaction
        when = reaction if reaction is not None else p["create_at"]
        if op == "use":
            if not ticket.get("attach") or not question or len(question.encode()) > 8192 or question == "-":
                say(t("Ask a question of at most 8192 UTF-8 bytes."))
                return
            # A reaction and the first question can arrive in the same poll.
            at = ticket.get("ready")
            if not at or ticket.get("reaction"):
                vote = bridge.channel.approval(ticket["preview"])
                if at and at != vote:
                    withdrawn()
                    return
                at = vote
            elif ticket.get("approval_post"):
                try:
                    bridge.checked(root, ticket["approval_post"], ticket["approval_stamp"])
                except InvalidPost:
                    withdrawn()
                    return
                except Blocked:
                    say(t("Approval changed. Nothing started. Select again with !glad refresh."))
                    return
            if not row:
                say(t("Selection expired. Select again with !glad refresh."))
                return
            if not at or not row[1] <= at <= when:
                say(t("Select the repository with ✅ first. No question sent."))
                return
        if not row or not row[1] <= when <= int(time.time()*1000)+30000 or int(time.time()*1000)>deadline(bridge,ticket):
            say(t("Approval expired. Select again in the channel with !glad repos. Nothing started.")
                if ticket.get("channel") else t("Approval expired. !glad refresh shows your draft question. Nothing started."))
            return
        try:
            bridge.checked(root,ticket["trigger"],ticket["trigger_stamp"])
            display=bridge.channel.get(ticket["preview"])
            if signature(display)!=row[0] or display["root_id"]!=root or display["user_id"]!=bridge.channel.bot:
                raise Blocked("preview changed")
        except Blocked:
            say(t("Preview missing or changed. Check again with !glad refresh."))
            return
        spec = bridge.projects.get(pin.get("name"))
        destination = p.get("root_id") or p["id"]
        if destination != root and not (op == "use" and ticket.get("channel") and destination == p["id"]):
            raise Blocked("Wrong conversation for this selection")
        bridge.checked(destination, p["id"], signature(p))
        bridge.checked(root, ticket["origin"], ticket["stamp"])
        if ticket.get("ready") and op != "use":
            say(t("Already selected. Reply with your question in this thread."))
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
                # After a check mark the card itself becomes the status of the round.
                bridge.start_material(ticket,original,root,p,say,None if reaction is None else
                                      lambda text: bridge.update(p["id"],root,signature(p),text,set()) or say(text))
            except (Blocked,OSError,ValueError,subprocess.SubprocessError):
                say(t("Start unconfirmed. Check status before trying again."))
            return
        selecting = ticket.get("attach") and op == "start"
        try:
            refused = ("changed" if pin["name"] not in names else
                       take(bridge, root, pin, request, *(["--selected"] if ticket.get("ready") else []),
                            *(["--hold"] if selecting else [])))
            if not refused and ("acquire" in pin or "material" in pin) and not selecting:
                verify_posts(bridge,ticket,root,destination,p,row,vote,signature)
        except (Blocked,OSError,ValueError,subprocess.SubprocessError) as error:
            detail = error.describe() if hasattr(error,"describe") else t("Source or approval no longer confirmed. No model started.")
            if isinstance(error, subprocess.TimeoutExpired) and pin.get("download") and not selecting:
                detail = t("Download timed out. No model started.")
            say(detail+t(" Check again with !glad refresh."))
            return
        if refused:
            say({"changed": t("Source, question, template or recipients changed. Check again with !glad refresh."),
                 "source": t(
                     "Approved Git working copy unavailable. No model started. Contact the operator and "
                     "check again with !glad refresh."
                 )}.get(
                refused, t(
                    "Approval expired, used or withdrawn, or content changed. Nothing started. Check again "
                    "with !glad refresh."
                )))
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
            hint = t("your question") if bridge.conversation else t("`!glad next Question`")
            say(t(
                "**{name}** selected. Reply {scope} with {hint}. No model started yet. Cancel with `!glad "
                "cancel`.",
                name=pin['name'], scope=scope_hint(ticket), hint=hint,
            ))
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
            say(t("Use !glad pick and the number."))
            return
        name = names[int(question) - 1]
    elif len(names) > 1:
        save()
        say(
            t("Which project? ")
            + " · ".join(f"{i} {name}" for i, name in enumerate(names, 1))
            + t("\n!glad pick 1 or !glad pick 2 · !glad cancel")
        )
        return
    else:
        name = names[0]
    if ticket.get("attach"):
        ticket["name"] = name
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
            say("\n".join(errors) + t("\nNothing sent."))
            return
        bridge.checked(root,ticket["origin"],ticket["stamp"])
    try:
        pin = preview(bridge, root, name, request, live=ticket["remote"], before=previous, base=base,
                      template=template, criteria=criteria, test=test, issues=issues, files=files)
    except (Blocked, OSError, subprocess.SubprocessError) as error:
        if hasattr(error,"describe"):
            say(error.describe() + t(" Check again with !glad pick {number}.", number=names.index(name)+1))
            return
        # The engine reads attached sources last, once project, base, template and test are settled.
        if (issues or files) and "Attached source unavailable" in (getattr(error,"detail","") or "Attached source unavailable"):
            say(material_error())
            return
        if test and "needs native clients" in getattr(error,"detail",""):
            say(t("The project test needs native clients. Start the engine with `--enable-native`."))
            return
        if test and "source allow" in getattr(error,"detail",""):
            say(t(
                "Project test missing. Enable on the host with `gladsheim source allow {name} --profile "
                "PROFILE --profile REVIEWER -- COMMAND`.",
                name=name,
            ))
            return
        if template:
            say(t("Cannot preview. Check the template name, roles for A and B and the project. Nothing started."))
            return
        if base:
            say(t("Cannot preview the change. Check the local project, base and profiles. Nothing started."))
            return
        say(
            t(
                "Source {name} unavailable. Check access, local Git revision and profiles. Question kept. "
                "!glad pick {number} checks again. !glad cancel",
                name=name, number=names.index(name) + 1,
            )
        )
        return
    bridge.checked(root, ticket["origin"], ticket["stamp"])
    bridge.checked(root, p["id"], signature(p))
    shown = pin.get("shown_request", request)
    # The cut can open a code span and with it a mention.
    summary = "\n".join("> " + line for line in addressing.safe(shown[:2000]).splitlines())
    if len(shown) > 2000:
        summary += t("… (full question in the original post)")
    code = pin["code"]
    delta=""
    if previous:
        changes=[]
        if "revision" in pin["changed"]:
            changes.append("Commit "+previous["revision"][:12]+" → "+pin["revision"][:12])
        if "base" in pin["changed"]:
            changes.append(t("Base"))
        if "request" in pin["changed"]:
            changes.append(t("Question"))
        if "material" in pin["changed"]:
            changes.append(t("Attached material"))
        if "test" in pin["changed"]:
            changes.append(t("Project test or approval"))
        if "choice" in pin["changed"]:
            changes.append(t("Recipients, template or limits"))
        delta=(t("Changed · ")+", ".join(changes) if changes else t("New preview · previous approval invalid"))+"\n"
    source = bridge.projects[name]
    if "acquire" in pin:
        delta += t(
            "GitHub {github_snapshot} · one commit without earlier history. ",
            github_snapshot=source['github_snapshot'],
        )
        if pin["download"]:
            delta += (t(
                "First download to {host} on approval when the question starts. Size unknown. {reserve_mib} "
                "MiB reserve, no download limit. The copy stays there.\n",
                host=pin['host'], reserve_mib=source['reserve_mib'],
            ))
        else:
            delta += t("Existing copy, no download.\n")
    if ticket["remote"] and "github_pinned" in source:
        delta += t(
            "Local copy of {github_pinned} · pinned commit, no download from GitHub.\n",
            github_pinned=source['github_pinned'],
        )
    copy = t("Git working copy of this commit") if "acquire" in pin else t("Git working copy with history")
    history = "" if "acquire" in pin else t("For questions about changes both receive up to 40 commit titles with dates.")
    revision = pin["revision"]
    if "base" in pin:
        revision = (t(
            "Base `{base}`\nRevision `{revision}`\nThe change starts at the last common commit.",
            base=pin['base'], revision=revision,
        ))
    if "test" in pin:
        policy=pin["test"]
        mode=t("without a sandbox, with network access and your permissions") if policy.get("test_unsandboxed") else t("in a sandbox")
        revision += addressing.safe(t(
            "\nProject test · {test} · up to {duration} · {mode}",
            test=json.dumps(policy['test'],ensure_ascii=False), mode=mode,
            duration=t("1 minute") if policy["test_minutes"] == 1 else t("{minutes} minutes", minutes=policy["test_minutes"]),
        ))
        if policy.get("setup"):
            revision += addressing.safe(t(
                "\nProject setup · {setup} · runs first with the same rights and time limit",
                setup=json.dumps(policy["setup"],ensure_ascii=False),
            ))
    if template:
        roles = pin["choice"]["template"]
        if value := pin["choice"].get("criteria", roles.get("criteria")):
            revision += t("\nCriteria · ") + addressing.safe(value)
        revision += addressing.safe(t("\nTemplate · {name} · A {a} · B {b}", name=roles['name'], a=roles['a'], b=roles['b']))
    body = delta + (
        t(
            "**Git review · {name}**\n{revision}\n{choice}\nQuestion\n{summary}\nBoth receive the question and a "
            "{copy} each. No previous conversation history.\nLocal changes stay out. Gladsheim holds drafts "
            "until approval. Operating system access is unchecked.\nReact to this preview with ✅ within 10 "
            "minutes to start. Or send `!glad start {code}` in the thread. Discard with !glad cancel.",
            name=name, revision=revision, choice=bridge.describe(pin['choice']), summary=summary, copy=copy,
            code=code,
        )
    )
    if ticket.get("attach"):
        body = delta + (f"{summary}\n" if request else "") + (
            t(
                "**Select {name} for both?** React with ✅ and ask your question {scope}.\nBoth receive your "
                "question and a {copy} each, without previous conversation history. They answer in turn. Use"
                " `!glad d20 Question` to roll for order. {history}\n{choice}\n`{revision}` · valid for 10 "
                "minutes · Or use `!glad start {code}`",
                name=name, scope=scope_hint(ticket), copy=copy, history=history,
                choice=bridge.describe(pin['choice']), revision=pin['revision'], code=code,
            ))

    if ticket.get("renewal"):
        order = t("D20") if ticket["renewal"] == "d20" else t("Round robin")
        body = delta + (t(
            "**Selection expired. Continue with {name} in the channel?**\n{summary}\n{choice}\n`{revision}` · "
            "{order}\nWith ✅ both start in the channel with this question and a {copy} each, without previous"
            " conversation history. {history} Valid for 10 minutes. Or use `!glad start {code}`. Cancel with"
            " `!glad cancel`.",
            name=name, summary=summary, choice=bridge.describe(pin['choice']), revision=pin['revision'],
            order=order, copy=copy, history=history, code=code,
        ))
    body = addressing.secret_notice(pin) + material_summary(pin) + body
    # Until here a failed attempt keeps the numbers of the list.
    ticket.pop("names", None)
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
                    hint = (t("Resend question with sources.") if "args" in current_ticket
                            else t("Check the draft again with !glad refresh."))
                    bridge.send(root,"expired-"+post,t("Preview expired. Nothing started. ")+hint)
                continue
            at = bridge.channel.approval(post)
            if at is None:
                continue
            bridge.channel.check()
            current = bridge.one("SELECT data FROM proposals WHERE root=?", root)
            ticket = json.loads(current) if current else {}
            if ticket.get("preview") != post:
                db.execute("UPDATE previews SET consumed=1 WHERE post=?", (post,))
                bridge.send(root,"stale-"+post,t("Preview replaced or discarded. Nothing started. Check the current draft with !glad refresh."))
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
