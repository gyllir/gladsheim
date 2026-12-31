"""Opt-in owner test. Submits two synthetic requests, four with --follow-up."""

import argparse
import json
import os
import re
from pathlib import Path
import secrets
import shutil
import shlex
import subprocess as sp
import tempfile
import time

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--authorize-owner-test", action="store_true", required=True)
parser.add_argument(
    "--pair",
    action="store_true",
    help="Submit both jobs together and restart after both finish",
)
parser.add_argument("--claude", default="sonnet")
mode = parser.add_mutually_exclusive_group(required=True)
mode.add_argument("--codex")
mode.add_argument("--codex-pair", metavar="MODEL", help="Use two separate Codex sessions")
mode.add_argument(
    "--gjallarhorn",
    type=Path,
    help="POSIX: test Claude Read with one allowed and one denied checkout",
)
parser.add_argument(
    "--follow-up",
    action="store_true",
    help="Spend two additional turns to verify session continuation",
)
parser.add_argument(
    "--system-temp",
    action="store_true",
    help="Use the OS temp root in an isolated test directory",
)
parser.add_argument(
    "--blind-drafts", action="store_true",
    help="Test sequential clients with one shared note and private draft markers",
)
args = parser.parse_args()
if args.blind_drafts and (not args.codex or args.pair or args.follow_up or os.name != "posix"):
    parser.error("Use --blind-drafts with --codex on POSIX, without --pair or --follow-up")
if args.follow_up and args.gjallarhorn:
    parser.error("Use --follow-up with --codex")
budget = 4 if args.follow_up else 2
root = Path(__file__).resolve().parents[1]
exe = (
    Path(os.environ.get("CARGO_TARGET_DIR", root / "target")).resolve()
    / "debug"
    / ("gladsheim.exe" if os.name == "nt" else "gladsheim")
)
with tempfile.TemporaryDirectory() as tmp:
    work = Path(tmp).resolve()
    env = {
        k: v
        for k, v in os.environ.items()
        if not k.startswith("GIT_") and k not in {
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENAI_API_KEY",
            "CODEX_API_KEY",
            "CLAUDE_MODEL",
        }
    }
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    env.update(GLADSHEIM_HOME=str(work / "state"), GLADSHEIM_WORK=str(work))
    checkout_root = work
    if args.system_temp:
        if os.name != "posix":
            raise SystemExit("OS temp isolation probe requires POSIX. Use the default owned workspace.")
        checkout_root = work / "os-temp"
        checkout_root.mkdir()
        env.update(
            GLADSHEIM_WORK=str(checkout_root),
            TMPDIR=str(checkout_root), TMP=str(checkout_root), TEMP=str(checkout_root)
        )
    if args.gjallarhorn:
        if os.name != "posix" or not shutil.which("claude"):
            raise SystemExit("Hook test requires Claude Code on POSIX")
        settings = work / "hook.json"
        wrapper = work / "claude"
        actual = shlex.quote(shutil.which("claude"))
        wrapper.write_text(
            f'#!/bin/sh\nif [ "$1" = auth ]; then exec {actual} "$@"; fi\nexec {actual} "$@" --settings {shlex.quote(str(settings))}\n'
        )
        wrapper.chmod(0o700)
        env["PATH"] = str(work) + os.pathsep + env["PATH"]
    repo = work / "sample"
    repo.mkdir()

    def git(*words):
        sp.run(
            [
                "git",
                "-c",
                "user.name=Sample",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "core.hooksPath=",
                "-c",
                "commit.gpgSign=false",
                *words,
            ],
            env=env,
            cwd=repo,
            check=True,
        )

    def cli(*words):
        return json.loads(
            sp.check_output([exe, "--json", *words], cwd=repo, env=env, timeout=15)
        )["data"]

    git("init", "-q")
    marker = secrets.token_hex(8)
    (repo / "sample.txt").write_text(marker + "\n")
    git("add", "sample.txt")
    git("commit", "-qm", "Synthetic local file")
    def blind_review():
        import socket

        # A synthetic vault, separate from the repository. Send the owner's
        # snapshot through the same local setup protocol as the room editor.
        note = work / "vault" / "Shared.md"
        note.parent.mkdir()
        note.write_text(shared)
        (repo / "sample.txt").write_text(dirty)
        before = checkout_root / "pre-existing"
        before.mkdir()
        (before / "keep").write_text(dirty)
        request = {
            "question": (
                "Read sample.txt in this checkout using Read or cat ./sample.txt. "
                "Return its content, the value from the attached Shared.md, then "
                "draft- followed by 16 hex digits you invent for this reply. "
                "No other files, commands, network or edits."
            ),
            "repo": str(repo), "revision": "HEAD", "budget": 2, "seconds": 900,
            "root": env.get("GLADSHEIM_WORK"),
            "setup": {"sources": [{"label": note.name, "text": note.read_text()}]},
        }
        with socket.socket(socket.AF_UNIX) as peer:
            peer.settimeout(15)
            peer.connect(str(work / "state" / "engine.sock"))
            data = {"v": 1, "minimum": "trusted", "cmd": {"New": request}}
            peer.sendall(json.dumps(data).encode() + b"\n")
            with peer.makefile("rb") as stream:
                reply = json.loads(stream.readline())
        if "data" not in reply:
            raise SystemExit("Unable to set up a shared snapshot")
        return reply["data"]

    engine = sp.Popen([exe, "engine", "--enable-native"], cwd=work, env=env)

    def wait_ready():
        for _ in range(100):
            if (
                sp.run(
                    [exe, "list"], env=env, cwd=repo, capture_output=True, timeout=5
                ).returncode
                == 0
            ):
                break
            time.sleep(0.05)
        else:
            raise SystemExit("Engine failed to start")

    try:
        wait_ready()
        shared, dirty = secrets.token_hex(8), secrets.token_hex(8)
        hidden_views = []
        r = blind_review() if args.blind_drafts else cli(
            "new",
            "This is a tool integration test. Use your Read tool or run the single command cat ./sample.txt in the current repository. Return the line exactly as read. Do not access any other files, edit anything or access the network. On failure report the reason in one sentence.",
            "--budget",
            str(budget),
        )
        i = r["id"]
        paths = [Path(cli("prompt", i, seat)["path"]) for seat in "ab"]
        if paths[0].samefile(paths[1]) or not all(
            p.parent.samefile(checkout_root) for p in paths
        ):
            raise SystemExit("Unexpected checkout roots")
        for path in paths:
            actual = sp.check_output(
                ["git", "rev-parse", "HEAD"], cwd=path, env=env, text=True
            ).strip()
            if actual != r["revision"]:
                raise SystemExit("Checkout changed")
        print("Two separate checkouts at", r["revision"], flush=True)
        providers = [("claude", args.claude), ("codex", args.codex)]
        if args.codex_pair:
            providers = [("codex", args.codex_pair)] * 2
        if args.gjallarhorn:
            providers[1] = providers[0]
            rules = ["version = 2", 'revision = "blind-read"']
            for seat, effect in (("a", "allow"), ("b", "deny")):
                path = Path(cli("prompt", i, seat)["path"]) / "sample.txt"
                rules.extend(
                    [
                        "[[rules]]",
                        f'id = "{effect}"',
                        f'effect = "{effect}"',
                        'action = { kind = "file.read", path = '
                        + json.dumps(str(path), ensure_ascii=False)
                        + " }",
                    ]
                )
            (work / "rules.toml").write_text("\n".join(rules) + "\n")
            config = work / "device.toml"
            config.write_text(
                'mode = "enforce"\npolicy = "rules.toml"\naudit = "audit.jsonl"\n'
            )
            settings.write_bytes(
                sp.check_output(
                    [
                        args.gjallarhorn.absolute(),
                        "claude-settings",
                        "--config",
                        config,
                        "--tool",
                        "Read",
                    ],
                    env=env,
                )
            )
        if args.pair:
            cli(
                "pair",
                i,
                "--a",
                f"{providers[0][0]}:{providers[0][1]}:low",
                "--b",
                f"{providers[1][0]}:{providers[1][1]}:low",
            )
        for index, (provider, model) in enumerate(providers):
            job = r["jobs"][index]["job"]
            if args.blind_drafts:
                prompt = cli("prompt", i, "ab"[index])["prompt"]
                if shared not in prompt or dirty in prompt:
                    raise SystemExit("Incorrect snapshot")
                hidden_views.extend([prompt, cli("show", i), cli("list")])
            if not args.pair:
                cli("run", job, provider, "--model", model, "--effort", "low")
            for _ in range(420):
                row = cli("show", i)["jobs"][index]
                if row["state"] not in ("queued", "reserved"):
                    break
                time.sleep(0.25)
            print(
                provider,
                row["state"],
                "usage",
                row.get("native", {}).get("usage_reported"),
                flush=True,
            )
            if row["state"] != "done" or "answer" in row:
                trace = cli("trace", job)
                print("Delivery",trace["delivery"],"session recorded",bool(trace["session"]),
                      "events",[event["kind"] for event in trace["history"]])
                raise SystemExit("Failed to complete independent round")
            if args.pair and index == 0:
                continue
            before = cli("trace", job)
            if not before.get("session"):
                raise SystemExit("Native session was not recorded")
            cli("shutdown")
            engine.wait(timeout=5)
            engine = sp.Popen([exe, "engine", "--enable-native"], cwd=work, env=env)
            wait_ready()
            report = cli("recover", job)
            restored = cli("show", i)
            if (
                report.get("automatic_retry") is not False
                or cli("trace", job) != before
                or restored["remaining"] != budget - 1 - index
                or restored["jobs"][index] != row
            ):
                raise SystemExit("Restart changed job, budget or hidden result")
            print(provider, "after restart", report.get("native"), flush=True)
        if args.gjallarhorn or args.codex_pair:
            hidden = cli("show", i)
            sessions = {cli("trace", j["job"]).get("session") for j in hidden["jobs"]}
            if (len(sessions) != 2 or not all(sessions)
                    or not hidden.get("same_model_pair", {}).get("separate_sessions")
                    or any("answer" in j for j in hidden["jobs"])):
                raise SystemExit("Independent sessions not verified before reveal")
            print("Two distinct session IDs verified before reveal")
        if args.blind_drafts:
            hidden_views.extend([cli("show", i), cli("list")])
        answers = cli("reveal", i)["jobs"]
        if args.blind_drafts:
            match = re.search(r"draft-[a-fA-F0-9]{16}", answers[0]["answer"])
            if not match or match[0] in json.dumps(hidden_views + [answers[1]]):
                raise SystemExit("Cannot verify draft separation")
            if not all(shared in j["answer"] and dirty not in j["answer"] for j in answers):
                raise SystemExit("Incorrect source in answer")
            if ((repo / "sample.txt").read_text() != dirty
                    or (checkout_root / "pre-existing" / "keep").read_text() != dirty
                    or (work / "vault" / "Shared.md").read_text() != shared):
                raise SystemExit("Unexpected local modification")
            print("Common note visible, first draft private, local files preserved")
        matches = [bool(re.search(rf"\b{marker}\b", a["answer"])) for a in answers]
        print("Random file matched", matches)
        if args.gjallarhorn:
            print("Tool issue flags", [j.get("tool_issue") for j in answers])
            events = [
                json.loads(line)
                for line in (work / "audit.jsonl").read_text().splitlines()
            ]
            facts = {
                (e["rule_id"], e["verdict"], e["response"])
                for e in events
                if e["kind"] == "file.read"
            }
            print("Read hook decisions", facts)
            sessions = {cli("trace", j["job"])["session"] for j in answers}
            expected = {("allow", "allow", "continue"), ("deny", "deny", "block")}
            if (
                matches != [True, False]
                or facts != expected
                or [bool(j.get("tool_issue")) for j in answers] != [False, True]
                or len(sessions) != 2
                or None in sessions
            ):
                raise SystemExit("Read enforcement not confirmed")
        elif not all(matches):
            raise SystemExit("Read capability not confirmed")
        if args.follow_up:
            for index, (provider, model) in enumerate(providers):
                seat = "ab"[index]
                prior = answers[index]["job"]
                cli(
                    "challenge",
                    i,
                    seat,
                    "From our previous exchange, repeat only the random text from sample.txt. Do not read the file again or use any tools.",
                )
                spec = cli("prompt", i, seat)
                if marker in spec["prompt"]:
                    raise SystemExit("Continuation prompt already included the expected answer")
                follow = spec["job"]
                cli(
                    "run",
                    follow,
                    provider,
                    "--model",
                    model,
                    "--effort",
                    "low",
                    "--continue-from",
                    prior,
                )
                for _ in range(420):
                    row = cli("show", i)["jobs"][-1]
                    if row["state"] not in ("queued", "reserved"):
                        break
                    time.sleep(0.25)
                same = cli("trace", follow)["session"] == cli("trace", prior)["session"]
                recalled = marker in (row.get("answer") or "")
                print(
                    provider,
                    "continuation",
                    row["state"],
                    "same session",
                    same,
                    "repeated marker",
                    recalled,
                    flush=True,
                )
                if row["state"] != "done" or not same or not recalled:
                    raise SystemExit("Continuation not verified")
    finally:
        if engine.poll() is None:
            # One reviewer can fail while its peer still owns a worker.
            # Only stop jobs in this disposable home. Preserve the first failure.
            try:
                for review in cli("list"):
                    if review["phase"] in ("blind", "open"):
                        cli("stop", review["id"])
                for _ in range(50):
                    if sp.run([exe, "shutdown"], cwd=repo, env=env, capture_output=True,
                              timeout=5).returncode == 0:
                        break
                    time.sleep(.1)
            finally:
                try:
                    engine.wait(timeout=5)
                except sp.TimeoutExpired:
                    engine.kill()
                    engine.wait()
                    raise
