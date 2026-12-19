"""Exercise the Linux owner boundary with two mapped UIDs and synthetic state."""

import os
import shutil
import subprocess as sp
import sys
import tempfile
from pathlib import Path

PROBE = """
import os, socket
if os.getuid()!=1: raise RuntimeError("expected second uid")
with open("public") as f:
    if f.read()!="control": raise RuntimeError("control failed")
for path in ("owner/state.sqlite3","owner/engine.sock"):
    try:
        if path.endswith("sock"):
            with socket.socket(socket.AF_UNIX) as s:
                s.connect(path)
        else:
            with open(path,"rb"): pass
    except PermissionError:
        continue
    raise RuntimeError("unexpected access to "+path)
"""


def check(binary):
    with tempfile.TemporaryDirectory(dir="/tmp") as name:
        work = Path(name)
        state = work / "owner"
        env = dict(os.environ, GLADSHEIM_HOME=str(state))
        env.pop("GLADSHEIM_JOB", None)
        exe = work / "gladsheim"
        shutil.copyfile(binary, exe)
        exe.chmod(0o755)
        (work / "public").write_text("control")
        (work / "public").chmod(0o644)
        work.chmod(0o711)

        def run(*cmd, check=True):
            return sp.run(
                cmd, cwd=work, env=env, check=check, capture_output=True, timeout=12
            )

        run(exe, "up")
        try:
            run(exe, "list")
            other = [
                "unshare",
                "--user",
                "--map-auto",
                "--map-root-user",
                "setpriv",
                "--reuid=1",
                "--regid=1",
                "--keep-groups",
            ]
            run(*other, sys.executable, "-I", "-c", PROBE)
            attempt = run(*other, exe, "list", check=False)
            if attempt.returncode == 0 or b"private directory" not in attempt.stderr:
                raise RuntimeError(attempt.stderr.decode(errors="replace")[:200])
            run(exe, "list")
        finally:
            run(exe, "shutdown")
        print("Owner connected. Second mapped UID denied by CLI, socket and database.")


if __name__ == "__main__":
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    check((target / "debug/gladsheim").resolve())
