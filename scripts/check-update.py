"""Rehearse a signed private upgrade with a disposable discussion."""
import argparse
from contextlib import contextmanager
import hashlib
import io
import json
import os
from pathlib import Path
import runpy
import subprocess as sp
import sys
import tempfile
import time
from zipfile import ZipFile


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def install(root, archive, signers, target):
    verify = runpy.run_path(str(Path(__file__).with_name("verify-update.py")))["verify"]
    receipt = verify(archive, signers, target)
    data = archive.read_bytes()
    require(hashlib.sha256(data).hexdigest() == receipt["archive_sha256"], "archive changed")
    damaged = root / "changed.zip"
    damaged.write_bytes(bytes([data[0] ^ 1]) + data[1:])
    try:
        verify(damaged, signers, target, Path(str(archive) + ".sig"))
    except ValueError as exc:
        require("untrusted build" in str(exc), "signature must fail before extraction")
    else:
        raise RuntimeError("modified ZIP passed verification")
    with ZipFile(io.BytesIO(data)) as z:
        z.extractall(root / "package")
    sp.run([sys.executable, "-I", "-c",
            "import sys; sys.path.insert(0,'.'); import bridge, assignment"],
           cwd=root / "package/integrations/mattermost", check=True, timeout=20)
    binary = root / "package" / ("gladsheim.exe" if os.name == "nt" else "gladsheim")
    binary.chmod(0o700)
    return binary, receipt


def rehearse(root, old, new, receipt):
    env = {k: v for k, v in os.environ.items() if not k.startswith("GLADSHEIM_")}

    def cli(binary, *args, refused=None):
        p = sp.run([binary, "--json", *args], env=env, cwd=root,
                   capture_output=True, timeout=30)
        if refused:
            require(p.returncode and refused in (p.stderr + p.stdout).decode(),
                    f"expected {refused}, got {p.stdout!r} {p.stderr!r}")
            return
        if p.returncode:
            if args != ("list",):
                print(p.stderr, p.stdout, file=sys.stderr)
            p.check_returncode()
        return json.loads(p.stdout)["data"]

    @contextmanager
    def engine(binary, home):
        env.update(GLADSHEIM_HOME=str(home), GLADSHEIM_WORK=str(home.parent / (home.name + "-work")))
        Path(env["GLADSHEIM_WORK"]).mkdir(mode=0o700, exist_ok=True)
        proc = sp.Popen([binary, "engine"], env=env, cwd=root)
        try:
            for _ in range(150):
                require(proc.poll() is None, "engine exited")
                try:
                    cli(binary, "list")
                    break
                except sp.CalledProcessError:
                    time.sleep(.1)
            else:
                raise RuntimeError("engine failed to start")
            yield
            cli(binary, "shutdown")
            require(proc.wait(timeout=10) == 0, "shutdown failed")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()

    report = cli(new, "compatibility", "--peer", "other-laptop=legacy")
    require(report["incompatible"] == ["other-laptop"] and not report["ready"]
            and all(report[k] == receipt[k] for k in ("protocol", "schema")), "wrong peer report")
    print(report["incompatible"], report["guidance"], flush=True)
    require(report["git_ready"], report["guidance"])
    help_text = sp.check_output([old, "--help"], cwd=root, env=env, timeout=30)
    commands = {line.split()[0] for line in help_text.splitlines() if line.strip()}
    # Work requests changed at v10. Mixed peers that both implement v10
    # must reject an implementation plan for a text chat on domain grounds.
    protocol = cli(old, "compatibility")["protocol"] if b"compatibility" in commands else None
    # M14, R24: any earlier build counts as a baseline, also one of the last
    # protocol (ca94050 reports 15) or the current one with a newer program.
    require(protocol is None or 10 <= protocol <= receipt["protocol"],
            "expected a legacy baseline or v10 up to the new protocol")
    original = root / "old"
    settings = "notifications=false\n"
    with engine(old, original):
        (original / "config.toml").write_text(settings)
        topic = cli(old, "chat", "Upgrade rehearsal", "--budget", "6")
        rid = topic["id"]
        for job in topic["jobs"]:
            cli(old, "start", job["job"])
            cli(old, "answer", job["job"], "Keep reply " + job["seat"])
        before = cli(old, "show", rid)
        require(before["phase"] == "open" and before["remaining"] == 4, "expected open discussion")
        require(cli(new, "show", rid) == before, "new client cannot read old discussion")
        # N27: the expected refusal follows what the old engine supports. From v12 it
        # understands chat-preview and refuses this unbound test room on domain grounds.
        cli(new, "chat-preview", rid, refused="Missing channel scope" if protocol and protocol >= 12
            else "unsupported protocol" if protocol else "Older engine")
        if not protocol or protocol < 11:
            cli(new, "reading-copy", rid, refused="Older engine")
            cli(new, "project-chat", "--repo", str(root), "--revision", "0"*40, "Test", refused="Older engine")
        require(cli(old, "show", rid) == before, "old conversation changed during version check")
        plan = ["work", rid, "plan", "Fix help", "--direct"]
        cli(new, *plan, refused="use a revealed Git review" if protocol else "Older engine")
        if b"work" in commands:
            require(cli(old, "work", rid, "status")["state"] == "none", "old engine changed")
    archive = cli(old, "backup", root)
    restored = Path(cli(new, "restore-home", archive["directory"], archive["sha256"], root)["home"])

    def compare(view, path):
        require((path / "config.toml").read_text() == settings, "settings changed")
        for key in ("id", "phase", "question", "revision", "remaining", "deadline"):
            require(view[key] == before[key], f"{key} changed")
        require(len(view["jobs"]) == len(before["jobs"]), "turn count changed")
        for prior, turn in zip(before["jobs"], view["jobs"]):
            for key in ("job", "seat", "state", "question", "answer"):
                require(turn[key] == prior[key], f"turn {key} changed")

    with engine(new, restored):
        view = cli(new, "show", rid)
        compare(view, restored)
        # Only the new client and engine must report the completion sequence.
        done = {e["job"]: e["event_id"] for e in cli(new, "history", rid) if e["kind"] == "done"}
        for turn in view["jobs"]:
            seq = turn.get("answer_seq")
            require(type(seq) is int and seq > 0 and done.get(turn["job"]) == f"{rid}/{seq}",
                    "answer_seq does not match the answer event")
        require(cli(old, "show", rid)["paused"], "restored room should start paused")
        cli(new, "resume", rid)
        if b"work" in commands:
            cli(old, *plan, refused="use a revealed Git review" if protocol else "Basic reading")
        require(cli(new, "work", rid, "status")["state"] == "none", "new engine changed")
        compare(cli(old, "show", rid), restored)
    inventory = cli(new, "retention", before["jobs"][0]["job"], "--inventory")
    require(inventory["room"] == rid and len(inventory["checkouts"]) == 2,
            "restored job cannot be traced to its room and workspaces")
    require("approve" not in cli(new, "retention", rid, "--conversation-days", "0"),
            "an active room was offered for removal")
    with engine(old, original):
        compare(cli(old, "show", rid), original)
    print(receipt["target"], "verified signature, tamper rejection, bridge, mixed clients,"
          " upgrade, rollback and open discussion")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("previous", "archive", "signers"):
        parser.add_argument(name, type=Path)
    parser.add_argument("target")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="gu-") as directory:
        root = Path(directory).resolve()
        new, receipt = install(root, args.archive, args.signers, args.target)
        rehearse(root, args.previous.resolve(), new, receipt)
