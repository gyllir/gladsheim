"""Git sources in the channel. The engine decides and stores; this module only
translates `!glad repo ...` and the check mark on a preview."""
import hashlib
import json
import os
import re
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

from texts import t
from transport import Blocked, InvalidPost, transient


def usage():
    return t(
        "**Manage sources**\n`!glad repo add NAME URL [BRANCH]` preview, then ✅ to download\n`!glad repo "
        "update NAME` fast-forward to the latest revision\n`!glad repo pin NAME COMMIT` pin a commit · `!glad"
        " repo unpin NAME`\n`!glad repo switch NAME BRANCH` preview, then ✅ to switch branches\n`!glad repo "
        "remove NAME` preview, then ✅ to remove\n`!glad repos` lists all sources"
    )


def started():
    return {"switch": t("Switching branches."), "adopt": t("Adopting changes.")}
REMOTE = re.compile(r"(?:https://|ssh://|[\w.-]+@[\w.-]+:).+")


def remote_only():
    return t("Only HTTPS or SSH addresses are allowed here. Enter local paths in the terminal.")
WINDOW = 600000
LIMIT = 900  # seconds for one clone or fetch


CARD = 3400  # characters of one post; a longer preview is read and approved on the host


def shown(head, text, foot, host, approval=True):
    """Core text for a post, complete and unchanged: a code block renders neither
    mentions nor Markdown. Returns (body, None), or (None, refusal) when the text
    does not fit or would leave the block. Never shortened: what cannot be read
    in full is not approvable here."""
    body = f"{head}\n```\n{text}\n```\n{foot}"
    if "```" in text or len(body) > CARD:
        return None, (t(
            "{head}\nCannot show the full text unchanged here ({length} characters). ",
            head=head, length=len(text),
        ) + (t("Approval unavailable here. ") if approval else "")
                      + t("Read on the host") + (t(" and approve there") if approval else "") + f":\n`{host}`")
    return body, None


def setup(db):
    db.execute("""CREATE TABLE IF NOT EXISTS source_previews(post TEXT PRIMARY KEY, root TEXT NOT NULL,
        args TEXT NOT NULL, created INTEGER NOT NULL, consumed INTEGER NOT NULL DEFAULT 0)""")
    db.execute("""CREATE TABLE IF NOT EXISTS source_jobs(key TEXT PRIMARY KEY, root TEXT NOT NULL,
        args TEXT NOT NULL, pid INTEGER NOT NULL, started REAL NOT NULL, done INTEGER NOT NULL DEFAULT 0,
        ident TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL DEFAULT 'source')""")
    # State from before ident/kind existed.
    columns = {row[1] for row in db.execute("PRAGMA table_info(source_jobs)")}
    for column, kind in (("ident", "TEXT NOT NULL DEFAULT ''"), ("kind", "TEXT NOT NULL DEFAULT 'source'")):
        if column not in columns:
            db.execute(f"ALTER TABLE source_jobs ADD COLUMN {column} {kind}")


def jobs_dir(bridge):
    path = bridge.state_file.parent / "bridge-jobs"
    path.mkdir(mode=0o700, exist_ok=True)
    return path


def ident(pid):
    """Return the process start time, None after exit or an empty string if unknown."""
    if sys.platform == "win32":
        import ctypes
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel.OpenProcess.restype = ctypes.c_void_p
        handle = ctypes.c_void_p(kernel.OpenProcess(0x1000, False, pid))  # Query limited information.
        if not handle:
            return None if ctypes.get_last_error() == 87 else ""  # Invalid PID.
        try:
            created, exited, system, user = (ctypes.c_ulonglong() for _ in range(4))
            if not kernel.GetProcessTimes(handle, ctypes.byref(created), ctypes.byref(exited),
                                          ctypes.byref(system), ctypes.byref(user)):
                return ""
            status = ctypes.c_ulong()
            if not kernel.GetExitCodeProcess(handle, ctypes.byref(status)):
                return ""
            return str(created.value) if status.value == 259 else None  # STILL_ACTIVE
        finally:
            kernel.CloseHandle(handle)
    try:
        os.kill(pid, 0)
        if sys.platform == "darwin":
            info = subprocess.check_output(["ps", "-p", str(pid), "-o", "stat=", "-o", "lstart="],
                                           env=dict(os.environ, LC_ALL="C", TZ="UTC"), text=True, timeout=5)
            state, started = info.split(None, 1)
            return None if state.startswith("Z") else started.strip()
        fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
        return None if fields[0] == "Z" else fields[19]
    except ProcessLookupError:
        return None
    except (OSError, IndexError, ValueError, subprocess.SubprocessError):
        return ""


def start(bridge, key, root, args, kind="source"):
    """Clone, fetch and link checks run detached, so the channel keeps answering."""
    out = jobs_dir(bridge) / key
    env = dict(os.environ)
    env.pop("CREDENTIALS_DIRECTORY", None)
    with open(out.with_suffix(".json"), "w") as stdout, open(out.with_suffix(".err"), "w") as stderr:
        # Adoption of accepted work is its own command; everything else is a source operation.
        words = args if args[0] == "adopt" else ["source", *args]
        process = subprocess.Popen([os.environ.get("GLADSHEIM_BIN", "gladsheim"), "--json", *words],
                                   stdin=subprocess.DEVNULL, stdout=stdout, stderr=stderr, env=env,
                                   start_new_session=sys.platform != "win32",
                                   creationflags=subprocess.CREATE_NEW_PROCESS_GROUP if sys.platform == "win32" else 0)
    bridge.source_processes = getattr(bridge, "source_processes", {})
    bridge.source_processes[key] = process
    bridge.db.execute("INSERT INTO source_jobs VALUES(?,?,?,?,?,0,?,?)",
                      (key, root, json.dumps(args), process.pid, time.time(), ident(process.pid) or "", kind))


def running(bridge, key, pid, started_ident):
    process = getattr(bridge, "source_processes", {}).get(key)
    if process:
        return process.poll() is None
    current = ident(pid)
    if current is None:
        return False
    if not started_ident or not current:
        return None
    return current == started_ident


def stop(bridge, key, pid, started_ident):
    active = running(bridge, key, pid, started_ident)
    if not active:
        return active is False
    process = getattr(bridge, "source_processes", {}).get(key)
    try:
        if sys.platform == "win32":
            subprocess.run(["taskkill", "/PID", str(pid), "/T", "/F"], check=True,
                           capture_output=True, timeout=5)
        else:
            os.killpg(pid, signal.SIGTERM)
        if process:
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                if sys.platform == "win32":
                    return False
                os.killpg(pid, signal.SIGKILL)
                process.wait(timeout=5)
    except (OSError, subprocess.SubprocessError):
        pass
    return running(bridge, key, pid, started_ident) is False


def checkout_change(problem):
    name = re.sub(r"[^\w./ +~-]", "_", problem["file"])[:250]
    return t("The checkout of `{name}` differs from HEAD. Check .gitattributes and local edits.", name=name)


def result(bridge, key):
    out = jobs_dir(bridge) / key
    try:
        reply = json.loads(out.with_suffix(".json").read_text())
        problem = reply.get("workspace_problem", {})
        if problem.get("kind") == "changed":
            data, error = None, checkout_change(problem)
        else:
            data, error = reply["data"], None
    except (OSError, ValueError, KeyError, TypeError):
        data = None
        err = out.with_suffix(".err")
        error = err.read_text(errors="replace").strip().removeprefix("Error: ")[:500] if err.exists() else ""
    return data, error or t("Stopped without a report, possibly after a restart. Try again.")


def done(bridge, key):
    bridge.db.execute("UPDATE source_jobs SET done=1 WHERE key=?", (key,))
    for suffix in (".json", ".err"):
        (jobs_dir(bridge) / key).with_suffix(suffix).unlink(missing_ok=True)


def poll(bridge):
    for key, root, args, pid, started, started_ident, kind in bridge.db.execute(
            "SELECT key,root,args,pid,started,ident,kind FROM source_jobs WHERE NOT done").fetchall():
        args = json.loads(args)
        active = running(bridge, key, pid, started_ident)
        if active is None:
            continue
        if active and (time.time() - started <= LIMIT or not stop(bridge, key, pid, started_ident)):
            continue
        # Keep the result until the channel can receive it.
        try:
            bridge.channel.check()
        except (Blocked, OSError, ValueError):
            continue
        data, error = result(bridge, key)
        if active and data is None:
            # A second attempt must send the same notice.
            kind = "timeout"
            bridge.db.execute("UPDATE source_jobs SET kind=? WHERE key=?", (kind, key))
        try:
            if kind == "timeout":
                bridge.send(root, "source-timeout-" + key,
                            t(
                                "Stopped after {minutes} minutes without a result. Nothing added. Retry or check"
                                " the host connection.",
                                minutes=LIMIT // 60,
                            ))
            else:
                bridge.send(root, "source-done-" + key, report(bridge, args, data, error, root))
        except (Blocked, OSError, ValueError) as failure:
            if transient(failure):
                # The result stays. The next pass searches for a lost post before anything else.
                continue
            print("Repository result unconfirmed. Check the thread.", file=sys.stderr)
        done(bridge, key)


def report(bridge, args, data, error, root=None):
    if data is None:
        return t("Could not run: {error}", error=error)
    if args[0] == "adopt":
        # The core's own sentence and steps, unchanged.
        body, refusal = shown(t("**Adopted**"), "\n".join([data["message"], *data["steps"]]),
                              t("Use `!glad work handover` for push commands to run yourself."),
                              "gladsheim work " + args[2] + " status", approval=False)
        return body or refusal + t("\nBranch created. Use `!glad work handover` for push commands.")
    refresh(bridge)
    s = data["source"]
    if args[0] == "switch":
        return (t("Switched branches from `{previous}`: ", previous=data['previous']['branch']) + line(s["name"], s, s)
                + ("" if data["pin_on_branch"] else t("\nThe pinned commit is outside this branch and still applies.")))
    if args[0] == "add":
        waiting = root and bridge.one("SELECT data FROM proposals WHERE root=?", root)
        hint = (t("\nUse `!glad refresh` in this thread to preview the review for the link.")
                if waiting and json.loads(waiting).get("unavailable") else "")
        return t("Downloaded: ") + line(s["name"], s, s) + hint
    if args[0] == "update":
        return (t("Unchanged: ") if data["result"] == "unchanged" else t("Updated: ")) + line(s["name"], s, s)
    return t("Removed: **{name}**", name=s['name']) + (t(" · copy deleted") if data["deleted_copy"] else t(" · checkout unchanged"))


def cancel(bridge, root):
    """Cancel in a thread also ends its source offers, pending link checks and running
    downloads. An update or removal already running finishes: stopping it halfway helps nobody.
    Returns what ended: "download", "preview" or None."""
    ended = "preview" if bridge.db.execute(
        "UPDATE source_previews SET consumed=1 WHERE root=? AND NOT consumed", (root,)).rowcount else None
    bridge.source_checks = [c for c in getattr(bridge, "source_checks", []) if c[1] != root]
    for key, pid, started_ident in bridge.db.execute(
            "SELECT key,pid,ident FROM source_jobs WHERE root=? AND NOT done "
            "AND json_extract(args,'$[0]')='add'", (root,)).fetchall():
        # A finished download still reports its result.
        if (running(bridge, key, pid, started_ident) is False or not stop(bridge, key, pid, started_ident)
                or result(bridge, key)[0]):
            continue
        done(bridge, key)
        ended = "download"
    return ended


def run(bridge, *args, timeout=40):
    try:
        return bridge.call("source", *args, timeout=timeout), None
    except Exception as error:  # the engine names the cause, the channel shows it
        detail = getattr(error, "detail", "") or t("Engine unreachable or command refused.")
        return None, detail


def refresh(bridge):
    data, _ = run(bridge, "list")
    if data is None:
        return False
    bridge.source_views = {s["name"]: s for s in data["sources"]}
    merged = dict(bridge.room_projects)
    for name, view in bridge.source_views.items():
        spec = {"path": view["path"], "revision": view["revision"]}
        if view.get("github"):
            # An alias only: a shared link finds this source, never a public lookup.
            spec["github_pinned"] = view["github"]
        merged[name] = spec
    changed = merged != bridge.projects
    if changed:
        previous = bridge.projects
        bridge.projects = merged
        try:
            bridge.write_catalog()
        except OSError:
            bridge.projects = previous
            raise
    return True


def line(name, spec, view):
    if not view:
        return t("**{name}** · `{revision}` · read access", name=name, revision=spec['revision'][:8])
    origin = view["remote"] or t("local checkout {path}", path=view['path'])
    state = t("pinned `{pinned}`", pinned=view['pinned'][:8]) if view["pinned"] else t("tracking `{branch}`", branch=view['branch'] or 'HEAD')
    newer = t(" · newer revision available `{head}`", head=view['head'][:8]) if view["newer"] else ""
    return f"**{name}** · `{view['revision'][:8]}` · {state}{newer} · {origin}"


def inventory(bridge):
    hint = t("\nNew repository: `!glad repo add NAME URL [BRANCH]` · Help: `!glad repo`")
    if not bridge.projects:
        return t("**Enabled repositories**\nNo projects enabled in this channel.") + hint
    views = getattr(bridge, "source_views", {})
    return t("**Enabled repositories**\n") + "\n".join(f"{i}. " + line(n, s, views.get(n))
                                     for i, (n, s) in enumerate(bridge.projects.items(), 1)) + hint


def command(bridge, root, text, say, reply):
    words = text.split()
    sub = words[0].lower() if words else "help"
    rest = words[1:]
    # Registering a host path stays with the operator on the host (CLI or terminal).
    shapes = {"add": (2, 3), "update": (1, 1), "pin": (2, 2), "unpin": (1, 1), "remove": (1, 1),
              "switch": (2, 2)}
    if sub not in shapes or not shapes[sub][0] <= len(rest) <= shapes[sub][1] or any(w.startswith("-") for w in rest):
        say(usage())
        return
    if sub == "add" and not REMOTE.fullmatch(rest[1]):
        say(remote_only())
        return
    args = [sub, *rest[:2]]
    if sub == "add" and len(rest) == 3:
        args += ["--branch", rest[2]]
    if sub == "update":
        busy = [r for (r,) in bridge.db.execute("SELECT args FROM source_jobs WHERE NOT done").fetchall()
                if json.loads(r)[1:2] == [rest[0]]]
        if busy:
            say(t("An operation is already running for **{name}**. Wait for the result.", name=rest[0]))
            return
        say(t("Fetching the latest revision of **{name}**. Results will appear here.", name=rest[0]))
        start(bridge, "update-" + root + "-" + str(int(time.time() * 1000)), root, args)
        return
    data, error = run(bridge, *args, timeout=60)
    if error:
        say(t("Could not run: {error}", error=error))
        return
    refresh(bridge)
    if sub == "add":
        p = data["preview"]
        post = reply(t(
            "**Check new source**\nName **{name}** · {url}\nBranch `{branch}` · Commit `{revision}`\n"
            "Destination `{path}` · requires {reserve_mib} MiB free before download\nReact to this message "
            "with ✅ within ten minutes to download.",
            name=p['name'], url=p['url'], branch=p['branch'], revision=p['revision'], path=p['path'],
            reserve_mib=p['reserve_mib'],
        ))
        remember(bridge, post, root, args + ["--approve", p["approval"]])
    elif sub == "switch":
        p = data["preview"]
        body, refusal = shown(t("**Switch branches**"), p["summary"],
                              t("React to this message with ✅ within ten minutes to switch."),
                              "gladsheim source switch " + " ".join(rest))
        if refusal:
            say(refusal)
            return
        remember(bridge, reply(body), root, args + ["--approve", p["approval"]], scope="mm:git:" + root)
    elif sub == "remove":
        what = (t("The copy created by Gladsheim will be deleted.") if data["delete_copy"]
                else t("Only the entry will be removed. The checkout stays unchanged."))
        post = reply(t(
            "**Remove source**\n{source}\n{what}\nReact to this message with ✅ within ten minutes to confirm. "
            "Existing conversations keep their copies.",
            source=line(data['source']['name'], data['source'], data['source']), what=what,
        ))
        remember(bridge, post, root, args + ["--approve", data["approval"]])
    else:
        result = {"unchanged": t("Unchanged"), "update": t("Updated"), "pin": t("Pinned"),
                  "unpin": t("Unpinned"), "add": t("Added")}[data["result"]]
        s = data["source"]
        say(f"{result}: " + line(s["name"], s, s))


def binding(args):
    """What the engine compares. It takes at most 512 bytes."""
    text = json.dumps(args)
    return text if len(text) <= 512 else hashlib.sha256(text.encode()).hexdigest()


def remember(bridge, post, root, args, scope=None):
    # A card that is posted twice keeps its first approval.
    if post and not bridge.one("SELECT 1 FROM source_previews WHERE post=?", post):
        # The engine keeps deadline and single use of every card. With a scope, a newer
        # preview in the same thread withdraws this one (docs/development/git-handover.md).
        scope = scope or "mm:source:" + post
        args = {"args": args, "scope": scope, "grant": bridge.approvals.grant(scope, binding(args), replace=True)}
        # A card is bound to its own preview. A used or expired card never comes back.
        bridge.db.execute("INSERT OR IGNORE INTO source_previews VALUES(?,?,?,?,0)",
                          (post, root, json.dumps(args), int(time.time() * 1000)))


def reactions(bridge):
    now = int(time.time() * 1000)
    for post, root, args, created in bridge.db.execute(
            "SELECT post,root,args,created FROM source_previews WHERE NOT consumed").fetchall():
        if now > created + WINDOW:
            if bridge.tell(root, "source-expired-" + post, t("Preview expired. Nothing changed.")):
                bridge.db.execute("UPDATE source_previews SET consumed=1 WHERE post=?", (post,))
            continue
        at = None
        try:
            at = bridge.channel.approval(post)
            if at is None:
                continue
            card = bridge.channel.get(post)
        except (Blocked, OSError) as error:
            if transient(error):
                continue
            if at is None and not isinstance(error, InvalidPost) and not str(error).startswith("Mattermost HTTP "):
                bridge.tell(root, "source-retry-" + post,
                            t("Could not read the check mark. I will try again until the preview expires."))
                continue
            card = {}
        if card.get("user_id") != bridge.channel.bot or card.get("edit_at") or card.get("root_id") != root:
            if bridge.tell(root, "source-edited-" + post,
                           t("Preview changed or unavailable. Nothing changed. Request a new preview.")):
                bridge.db.execute("UPDATE source_previews SET consumed=1 WHERE post=?", (post,))
            continue
        bridge.db.execute("UPDATE source_previews SET consumed=1 WHERE post=?", (post,))
        args = json.loads(args)
        try:
            bridge.approvals.redeem(args["grant"], args["scope"], binding(args["args"]))
        except (Blocked, TypeError):  # a list is a card from before the engine kept them
            bridge.send(root, "source-replaced-" + post,
                        t("Preview replaced or expired. Nothing changed."))
            continue
        args = args["args"]
        if args[0] == "add" and not REMOTE.fullmatch(args[2]):
            bridge.send(root, "source-local-" + post, remote_only())
            continue
        # The approval is used up. A notice that fails must not lose the operation.
        bridge.tell(root, "source-started-" + post,
                    t("Downloading. You can keep using the channel. Results will appear here.")
                    if args[0] == "add" else started().get(args[0], t("Removing source.")))
        start(bridge, post, root, args)
    checks(bridge)


def offer(bridge, root, origin, text):
    """Ask the engine which GitHub links in the post are new sources. Quick answers
    come at once; slow network checks finish in the background and post here.
    Nothing is downloaded before ✅ on a card. Returns True if already answered."""
    taken = [arg for name in bridge.room_projects for arg in ("--taken", name)]
    key = f"suggest-{origin}-{int(time.time() * 1000)}"
    box = {}
    thread = threading.Thread(target=lambda: box.update(r=run(bridge, "suggest", *taken, "--", text, timeout=200)),
                              daemon=True)
    thread.start()
    bridge.source_checks = getattr(bridge, "source_checks", []) + [(key, root, thread, box)]
    thread.join(timeout=3)
    return checks(bridge, key)


def checks(bridge, only=None):
    answered = False
    for item in list(getattr(bridge, "source_checks", [])):
        key, root, thread, box = item
        if thread.is_alive() or (only and key != only):
            continue
        try:
            suggestions(bridge, root, key, *box.get("r", (None, "")))
        except (Blocked, OSError) as error:
            if transient(error):
                continue  # The next pass posts what is missing.
            bridge.source_checks.remove(item)
            raise
        bridge.source_checks.remove(item)
        answered = True
    return answered


def suggestions(bridge, root, key, data, error):
    if data is None:
        bridge.send(root, "source-offer-" + key,
                    t("Link check failed: {error}\nThe question stays here. Use `!glad link` in this thread to try again.",
                      error=error or t("Engine unreachable or command refused.")))
        return
    new = [s for s in data["suggestions"] if "source" not in s]
    if known := [s["source"] for s in data["suggestions"] if "source" in s]:
        refresh(bridge)
        if known := [name for name in known if name in bridge.projects]:
            bridge.send(root, "source-known-" + key,
                        t("**{name}** is already a source. Use `!glad refresh` in this thread to preview the review.",
                          name=", ".join(known)))
            if not new:
                return
    if not new:
        from projects import unavailable
        bridge.send(root, "source-offer-" + key, unavailable(bridge.projects, first=True))
        return
    for i, s in enumerate(new):
        if "error" in s:
            bridge.send(root, f"source-missing-{key}-{i}",
                        t(
                            "**{slug}**: {error}\nThe question stays here. Use `!glad link` in this thread to"
                            " suggest it again.",
                            slug=s['slug'], error=s['error'],
                        ))
            continue
        p = s["preview"]
        post = bridge.send(root, f"source-offer-{key}-{i}",
                           t(
                               "**{slug}** is not a source yet. Add as **{name}**?\nBranch `{branch}` · "
                               "Commit `{revision}` · Destination `{path}` · requires {reserve_mib} MiB free"
                               "\nReact to this message with ✅ within ten minutes to download. Without ✅ the "
                               "conversation continues without a checkout. `!glad cancel` discards the "
                               "offer.",
                               slug=s['slug'], name=p['name'], branch=p['branch'], revision=p['revision'],
                               path=p['path'], reserve_mib=p['reserve_mib'],
                           ))
        remember(bridge, post, root, ["add", p["name"], p["url"], "--branch", p["branch"], "--approve", p["approval"]])
