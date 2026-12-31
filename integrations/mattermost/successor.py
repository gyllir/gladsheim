"""Continue from a decision in the private channel. The engine builds the
preview, keeps the one-time approval and opens the room; this module translates
`!glad continue ...`, keeps the approval code out of the channel and gives the new
room its own thread, linked with the decided one in both directions.

The channel never chooses the bridge scope and never releases local content:
only a decision recorded in this channel travels, with its recorded evidence,
objection and follow-up."""
import json
import subprocess

import addressing
import sources
from texts import t
from transport import Blocked, transient, unposted

YES = ("ja", "start", "yes")
NO = ("nein", "abbrechen", "cancel", "no")


def labels():
    return {"Decision": t("Decision"), "Evidence": t("Evidence"), "Remaining objection": t("Remaining objection"),
          "Follow-up": t("Follow-up question")}


def usage():
    return t(
        "`!glad continue Question` previews a follow-up to this decision. `!glad continue yes` starts it in "
        "a new thread. `!glad continue no` cancels. `!glad continue` lists linked conversations."
    )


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
        # A review keeps its original thread after `!glad back`.
        target = bridge.one("SELECT root FROM rooms WHERE room=?1 UNION ALL "
                            "SELECT root FROM review_threads WHERE room=?1 UNION ALL "
                            "SELECT root FROM desktop_origins WHERE room=?1", item["id"])
        if not target:
            return None
        try:
            bridge.channel.get(target)
        except Blocked:
            return t("(thread no longer available)")
        return bridge.channel.permalink(target)

    origin = found.get("origin")
    if origin:
        link = thread(origin)
        if link:
            lines.append(t("Original decision: ") + link)
        else:
            elsewhere += 1
    for item in found.get("successors", []):
        link = thread(item)
        if link:
            lines.append(t("Follow-up: ") + link)
        else:
            elsewhere += 1
    if not lines:
        lines.append(t("No linked conversations in this channel."))
    if elsewhere:
        lines.append(t("Outside this channel: {elsewhere}.", elsewhere=elsewhere))
    if view.get("phase") == "decided":
        lines.append(usage())
    say("\n".join(lines))


def cancel(bridge, root, room, view):
    bridge.db.execute("DELETE FROM continuations WHERE root=?", (root,))
    return bridge.call("--send-id", "mm-cancel-"+root, "--channel-origin", bridge.scope, "continue", room, "--cancel")


def preview(bridge, root, msg, room, view, choice, question, say, stamp):
    if view.get("phase") != "decided":
        say(t("Continue after recording a decision. None recorded here yet (`!glad decide Decision | Evidence`)."))
        return
    if ((view.get("record") or {}).get("basis") or {}).get("via") != "mattermost":
        say(t(
            "This decision was recorded in the terminal. Use “Continue from decision” there. Nothing shared "
            "or started here."
        ))
        return
    if len(question.encode()) > 8192:
        say(t("Send a question of at most 8192 UTF-8 bytes."))
        return
    members = [p["label"] for p in view.get("participants", [])]
    profiles = choice["pair"]
    if len(members) != len(profiles) or len(profiles) > choice.get("turns", 0):
        say(t("Nothing started. Check profiles and limits with `!glad defaults`."))
        return
    if missing := [seat.upper() for seat, profile in zip(addressing.SEATS, profiles) if ":" not in profile]:
        # Only a running session ever answered for this seat.
        say(t("Seat {seat} has no model profile. Open the follow-up in the terminal. Nothing started.",
              seat=", ".join(missing)))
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
        say(t("No preview. ") + (t("Parts of this decision were recorded locally. Continue in the terminal. ")
                                  if "recorded locally" in detail or "local room" in detail else
                                  t("Check `!glad status`. ")) + t("Nothing started."))
        return
    text = addressing.secret_notice(shown) + t("Question\n") + shown.get("question",question) + t("\n\nCarried over\n") + "\n".join(
        f"{labels().get(item['label'], item['label'])}: {item['text']}" for item in shown["items"])
    seats = ", ".join(f"{member} (`{profile}`)" for member, profile in zip(members, profiles))
    foot = (t(
        "Recipients: {seats}. They receive your question and the text above.\nLimit: up to {turns} turns in "
        "{hours} h. The first round starts immediately.\nA new thread opens. This decision stays unchanged. "
        "Roles, sessions, notes and project revisions stay behind.\n`!glad continue yes` starts · `!glad "
        "continue no` cancels · valid for 10 minutes",
        seats=addressing.safe(seats), turns=choice['turns'], hours=choice['hours'],
    ))
    body, refusal = sources.shown(t("**Continue from decision · Preview** · nothing started yet"), text, foot,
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
        say(t("No open preview. Start with `!glad continue Question`. Nothing started."))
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
    except Blocked as error:
        if transient(error):
            say(t("Follow-up start unconfirmed. Check in the terminal or repeat `!glad continue yes` with this preview."))
            return
        cancel(bridge, root, room, view)
        say(t("Preview no longer valid. Ask again with `!glad continue Question`. Nothing started."))
        return
    try:
        bridge.checked(root, msg, signature(p))
    except Blocked as error:
        if not transient(error):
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
    except (Blocked, OSError, ValueError, subprocess.SubprocessError) as error:
        if getattr(error, "detail", "").startswith(("Approval expired.", "Approval was withdrawn.",
                                                    "Content changed since the preview.")):
            bridge.db.execute("DELETE FROM continuations WHERE root=?", (root,))
            say(t("Preview expired, withdrawn or changed. Start again with `!glad continue Question`. Nothing started."))
        else:
            say(t("Follow-up start unconfirmed. Check in the terminal or repeat `!glad continue yes` with this preview."))
        return
    new = opened["room"]
    target = bridge.one("SELECT root FROM rooms WHERE room=?", new["id"])
    if not target:
        receipt = "continue-root-" + new["id"]
        try:
            header = (t("**Follow-up** to a decision · [Original thread](") + bridge.channel.permalink(root) + ")\n\n"
                      + addressing.safe(question))
            bridge.channel.check()
        except (Blocked, OSError, ValueError):
            say(t("Follow-up opened without a thread. Repeat `!glad continue yes` to open the thread."))
            return
        # One POST per room, also across a crash or a lost receipt.
        try:
            if not bridge.db.execute("INSERT OR IGNORE INTO desktop_posts(room) VALUES(?)", (new["id"],)).rowcount:
                raise Blocked("Thread already requested")
            try:
                target = bridge.channel.post_thread(header, receipt)
            except Blocked as error:
                if unposted(error):
                    bridge.db.execute("DELETE FROM desktop_posts WHERE room=?", (new["id"],))
                    say(t("Follow-up opened without a thread. Repeat `!glad continue yes` to open the thread."))
                    return
                raise
            post = bridge.channel.get(target)
            if (post.get("user_id") != bridge.channel.bot or post.get("message") != header or post.get("root_id")
                    or post.get("props", {}).get("gladsheim_receipt") != receipt):
                raise Blocked("Changed thread")
        except (Blocked, OSError, ValueError):
            say(t("Follow-up opened but the thread is uncertain. Check in the terminal. No second start."))
            return
        stamp = signature(post)
        bridge.db.execute("UPDATE desktop_posts SET root=?,stamp=? WHERE room=?", (target, stamp, new["id"]))
        bridge.bind(target, new["id"], stamp, False)
        choice = bridge.launched(new)
        jobs = new["jobs"][:len(choice["pair"])]
        if new.get("notice") and opened.get("fresh"):
            bridge.send(target, "notice-"+target, t("Saved. Start uncertain. Check locally. No automatic restart."))
        else:
            bridge.track(post, target, jobs, "publish")
            bridge.send(target, "notice-"+target, bridge.activity(bridge.seated(choice, new), jobs, "publish")[0])
    bridge.db.execute("DELETE FROM continuations WHERE root=?", (root,))
    say(t("Follow-up opened: ") + bridge.channel.permalink(target)
        + t("\nThis decision stays unchanged.")
        + ("" if opened.get("fresh") else t(" Already open. Nothing restarted.")))


def command(bridge, p, root, msg, room, view, choice, question, say, signature):
    if view.get("mattermost") != bridge.scope:
        say(t("No unique channel link. Continue in the terminal. Nothing shared or started."))
        return
    word = question.strip().lower()
    if not word:
        links(bridge, root, room, view, say)
    elif word in NO:
        done = cancel(bridge, root, room, view)
        if (done or {}).get("withdrawn") == 0:
            say(t("No open preview to cancel. A conversation that is already open continues. End it there with `!glad stop`."))
        else:
            say(t("Cancelled. No conversation opened. Nothing started."))
    elif word in YES:
        confirm(bridge, p, root, msg, room, view, choice, say, signature)
    else:
        preview(bridge, root, msg, room, view, choice, question.strip(), say, signature(p))
