"""Git sources in the channel. The engine decides and stores; this module only
translates `!glad repo ...` and the check mark on a preview."""
import json
import os
import re
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

from transport import Blocked

USAGE = ("**Quellen verwalten**\n"
         "`!glad repo add NAME URL [BRANCH]` Vorschau, dann ✅ zum Herunterladen\n"
         "`!glad repo update NAME` neuesten Stand per Fast-Forward holen\n"
         "`!glad repo pin NAME COMMIT` Commit festhalten · `!glad repo unpin NAME`\n"
         "`!glad repo switch NAME BRANCH` Vorschau, dann ✅ zum Wechsel auf einen anderen Branch\n"
         "`!glad repo remove NAME` Vorschau, dann ✅ zum Entfernen\n"
         "`!glad repos` zeigt alle Quellen")
STARTED = {"switch": "Branchwechsel läuft.", "adopt": "Übernahme läuft."}
REMOTE = re.compile(r"(?:https://|ssh://|[\w.-]+@[\w.-]+:).+")
REMOTE_ONLY = "Aus dem Kanal nur HTTPS- oder SSH-Adressen. Einen lokalen Pfad im Terminal auf dem Rechner eintragen."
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
        return None, (f"{head}\nDer Text lässt sich hier nicht vollständig und unverändert zeigen "
                      f"({len(text)} Zeichen). " + ("Hier ist deshalb nichts freigebbar. " if approval else "")
                      + "Auf dem Host lesen" + (" und dort freigeben" if approval else "") + f":\n`{host}`")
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


def result(bridge, key):
    out = jobs_dir(bridge) / key
    try:
        data, error = json.loads(out.with_suffix(".json").read_text())["data"], None
    except (OSError, ValueError, KeyError, TypeError):
        data = None
        err = out.with_suffix(".err")
        error = err.read_text(errors="replace").strip().removeprefix("Error: ")[:500] if err.exists() else ""
    for suffix in (".json", ".err"):
        out.with_suffix(suffix).unlink(missing_ok=True)
    return data, error or "Abgebrochen ohne Meldung, etwa durch einen Neustart. Erneut versuchen."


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
        bridge.db.execute("UPDATE source_jobs SET done=1 WHERE key=?", (key,))
        data, error = result(bridge, key)
        if active and data is None:
            bridge.send(root, "source-timeout-" + key,
                        f"Abgebrochen nach {LIMIT // 60} Minuten ohne Ergebnis. Nichts eingetragen. "
                        "Erneut versuchen oder Verbindung des Hosts prüfen.")
            continue
        bridge.send(root, "source-done-" + key, report(bridge, args, data, error, root))


def report(bridge, args, data, error, root=None):
    if data is None:
        return f"Nicht ausgeführt: {error}"
    if args[0] == "adopt":
        # The core's own sentence and steps, unchanged.
        body, refusal = shown("**Übernommen**", "\n".join([data["message"], *data["steps"]]),
                              "Push-Befehle zum Selbstausführen zeigt `!glad work handover`.",
                              "gladsheim work " + args[2] + " status", approval=False)
        return body or refusal + "\nDer Branch ist angelegt. `!glad work handover` zeigt die Push-Befehle."
    refresh(bridge)
    s = data["source"]
    if args[0] == "switch":
        return (f"Branch gewechselt von `{data['previous']['branch']}`: " + line(s["name"], s, s)
                + ("" if data["pin_on_branch"] else "\nDer angeheftete Commit liegt nicht auf diesem Branch und gilt weiter."))
    if args[0] == "add":
        waiting = root and bridge.one("SELECT data FROM proposals WHERE root=?", root)
        hint = ("\nMit `!glad refresh` in diesem Thread die Review-Vorschau für den Link öffnen."
                if waiting and json.loads(waiting).get("unavailable") else "")
        return "Heruntergeladen: " + line(s["name"], s, s) + hint
    if args[0] == "update":
        return ("Unverändert: " if data["result"] == "unchanged" else "Aktualisiert: ") + line(s["name"], s, s)
    return f"Entfernt: **{s['name']}**" + (" · Kopie gelöscht" if data["deleted_copy"] else " · Checkout unverändert")


def cancel(bridge, root):
    """Abbrechen in a thread also ends its source offers, pending link checks and running
    downloads. An update or removal already running finishes: stopping it halfway helps nobody."""
    bridge.db.execute("UPDATE source_previews SET consumed=1 WHERE root=?", (root,))
    bridge.source_checks = [c for c in getattr(bridge, "source_checks", []) if c[1] != root]
    for key, pid, started_ident in bridge.db.execute(
            "SELECT key,pid,ident FROM source_jobs WHERE root=? AND NOT done "
            "AND json_extract(args,'$[0]')='add'", (root,)).fetchall():
        if not stop(bridge, key, pid, started_ident):
            continue
        bridge.db.execute("UPDATE source_jobs SET done=1 WHERE key=?", (key,))
        result(bridge, key)


def run(bridge, *args, timeout=40):
    try:
        return bridge.call("source", *args, timeout=timeout), None
    except Exception as error:  # the engine names the cause, the channel shows it
        detail = getattr(error, "detail", "") or "Engine nicht erreichbar oder Befehl abgelehnt."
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
    return changed


def line(name, spec, view):
    if not view:
        return f"**{name}** · `{spec['revision'][:8]}` · Lesezugriff"
    origin = view["remote"] or f"lokaler Checkout {view['path']}"
    state = f"angeheftet `{view['pinned'][:8]}`" if view["pinned"] else f"folgt `{view['branch'] or 'HEAD'}`"
    newer = f" · neuer verfügbar `{view['head'][:8]}`" if view["newer"] else ""
    return f"**{name}** · `{view['revision'][:8]}` · {state}{newer} · {origin}"


def inventory(bridge):
    hint = "\nNeues Repo: `!glad repo add NAME URL [BRANCH]` · Hilfe: `!glad repo`"
    if not bridge.projects:
        return "**Freigegebene Repositories**\nIn diesem Kanal ist kein Projekt freigegeben." + hint
    views = getattr(bridge, "source_views", {})
    return "**Freigegebene Repositories**\n" + "\n".join(f"{i}. " + line(n, s, views.get(n))
                                     for i, (n, s) in enumerate(bridge.projects.items(), 1)) + hint


def command(bridge, root, text, say, reply):
    words = text.split()
    sub = words[0].lower() if words else "help"
    rest = words[1:]
    # Registering a host path stays with the operator on the host (CLI or terminal).
    shapes = {"add": (2, 3), "update": (1, 1), "pin": (2, 2), "unpin": (1, 1), "remove": (1, 1),
              "switch": (2, 2)}
    if sub not in shapes or not shapes[sub][0] <= len(rest) <= shapes[sub][1] or any(w.startswith("-") for w in rest):
        say(USAGE)
        return
    if sub == "add" and not REMOTE.fullmatch(rest[1]):
        say(REMOTE_ONLY)
        return
    args = [sub, *rest[:2]]
    if sub == "add" and len(rest) == 3:
        args += ["--branch", rest[2]]
    if sub == "update":
        busy = [r for (r,) in bridge.db.execute("SELECT args FROM source_jobs WHERE NOT done").fetchall()
                if json.loads(r)[1:2] == [rest[0]]]
        if busy:
            say(f"Für **{rest[0]}** läuft schon ein Vorgang. Das Ergebnis abwarten.")
            return
        say(f"Hole den neuesten Stand von **{rest[0]}**. Das Ergebnis folgt hier.")
        start(bridge, "update-" + root + "-" + str(int(time.time() * 1000)), root, args)
        return
    data, error = run(bridge, *args, timeout=60)
    if error:
        say(f"Nicht ausgeführt: {error}")
        return
    refresh(bridge)
    if sub == "add":
        p = data["preview"]
        post = reply("**Neue Quelle prüfen**\n"
                     f"Name **{p['name']}** · {p['url']}\nBranch `{p['branch']}` · Commit `{p['revision']}`\n"
                     f"Ziel `{p['path']}` · braucht vorher {p['reserve_mib']} MiB freien Platz\nMit ✅ auf dieser Nachricht herunterladen, innerhalb von zehn Minuten.")
        remember(bridge, post, root, args + ["--approve", p["approval"]])
    elif sub == "switch":
        p = data["preview"]
        body, refusal = shown("**Branch wechseln**", p["summary"],
                              "Mit ✅ auf dieser Nachricht wechseln, innerhalb von zehn Minuten.",
                              "gladsheim source switch " + " ".join(rest))
        if refusal:
            say(refusal)
            return
        remember(bridge, reply(body), root, args + ["--approve", p["approval"]], scope="mm:git:" + root)
    elif sub == "remove":
        what = ("Die von Gladsheim angelegte Kopie wird gelöscht." if data["delete_copy"]
                else "Nur der Eintrag wird entfernt. Der Checkout bleibt unverändert.")
        post = reply(f"**Quelle entfernen**\n{line(data['source']['name'], data['source'], data['source'])}\n{what}\n"
                     "Mit ✅ auf dieser Nachricht bestätigen, innerhalb von zehn Minuten. "
                     "Bestehende Gespräche behalten ihre Kopien.")
        remember(bridge, post, root, args + ["--approve", data["approval"]])
    else:
        result = {"unchanged": "Unverändert", "update": "Aktualisiert", "pin": "Angeheftet",
                  "unpin": "Angeheftung gelöst", "add": "Eingetragen"}[data["result"]]
        s = data["source"]
        say(f"{result}: " + line(s["name"], s, s))


def remember(bridge, post, root, args, scope=None):
    if post:
        # The engine keeps deadline and single use of every card. With a scope, a newer
        # preview in the same thread withdraws this one (docs/git-handover.md).
        scope = scope or "mm:source:" + post
        args = {"args": args, "scope": scope, "grant": bridge.approvals.grant(scope, json.dumps(args), replace=True)}
        # A card is bound to its own preview. A used or expired card never comes back.
        bridge.db.execute("INSERT OR IGNORE INTO source_previews VALUES(?,?,?,?,0)",
                          (post, root, json.dumps(args), int(time.time() * 1000)))


def reactions(bridge):
    now = int(time.time() * 1000)
    for post, root, args, created in bridge.db.execute(
            "SELECT post,root,args,created FROM source_previews WHERE NOT consumed").fetchall():
        if now > created + WINDOW:
            bridge.db.execute("UPDATE source_previews SET consumed=1 WHERE post=?", (post,))
            bridge.send(root, "source-expired-" + post, "Vorschau abgelaufen. Nichts geändert.")
            continue
        # R20: an unreadable reaction list skips this card for now; others and the
        # rest of the tick go on, the card expires as usual.
        try:
            if bridge.channel.approval(post) is None:
                continue
        except Blocked:
            continue
        bridge.db.execute("UPDATE source_previews SET consumed=1 WHERE post=?", (post,))
        # H10: only the card as posted counts; an edited or foreign card starts nothing.
        try:
            card = bridge.channel.get(post)
        except Blocked:
            card = {}
        if card.get("user_id") != bridge.channel.bot or card.get("edit_at") or card.get("root_id") != root:
            bridge.send(root, "source-edited-" + post,
                        "Vorschau geändert oder nicht mehr verfügbar. Nichts geändert. Bitte neu anfordern.")
            continue
        args = json.loads(args)
        try:
            bridge.approvals.redeem(args["grant"], args["scope"], json.dumps(args["args"]))
        except (Blocked, TypeError):  # a list is a card from before the engine kept them
            bridge.send(root, "source-replaced-" + post,
                        "Diese Vorschau wurde durch eine neuere ersetzt oder ist abgelaufen. Nichts geändert.")
            continue
        args = args["args"]
        if args[0] == "add" and not REMOTE.fullmatch(args[2]):
            bridge.send(root, "source-local-" + post, REMOTE_ONLY)
            continue
        bridge.send(root, "source-started-" + post,
                    "Herunterladen läuft. Der Kanal bleibt bedienbar, das Ergebnis folgt hier."
                    if args[0] == "add" else STARTED.get(args[0], "Entfernen läuft."))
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
        bridge.source_checks.remove(item)
        suggestions(bridge, root, key, *box.get("r", (None, "")))
        answered = True
    return answered


def suggestions(bridge, root, key, data, error):
    new = [s for s in data["suggestions"] if "source" not in s] if data else []
    if not new:
        from projects import unavailable
        bridge.send(root, "source-offer-" + key, unavailable(bridge.projects, first=True))
        return
    for i, s in enumerate(new):
        if "error" in s:
            bridge.send(root, f"source-missing-{key}-{i}",
                        f"**{s['slug']}**: {s['error']}\nDie Frage bleibt hier. Danach mit `!glad link` in diesem Thread erneut vorschlagen.")
            continue
        p = s["preview"]
        post = bridge.send(root, f"source-offer-{key}-{i}",
                           f"**{s['slug']}** ist noch keine Quelle. Als **{p['name']}** anlegen?\n"
                           f"Branch `{p['branch']}` · Commit `{p['revision']}` · Ziel `{p['path']}` · braucht {p['reserve_mib']} MiB frei\n"
                           "Mit ✅ auf dieser Nachricht herunterladen, innerhalb von zehn Minuten. "
                           "Ohne ✅ geht die Diskussion ohne Checkout weiter, `!glad cancel` verwirft das Angebot.")
        remember(bridge, post, root, ["add", p["name"], p["url"], "--branch", p["branch"], "--approve", p["approval"]])
