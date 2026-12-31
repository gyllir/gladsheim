"""A synthetic, fully local acceptance rehearsal using the installed CLI."""

import argparse
import json
import sys
import os
from pathlib import Path
import shutil
import signal
import subprocess as sp
import tempfile
import time

root = Path(__file__).resolve().parents[1]
binary = (
    Path(os.getenv("CARGO_TARGET_DIR", root / "target")).resolve()
    / "debug"
    / ("gladsheim.exe" if os.name == "nt" else "gladsheim")
)
if not binary.is_file():
    binary = shutil.which("gladsheim")
if not binary:
    raise SystemExit("Build first with cargo build --locked")


if not shutil.which("git"):
    raise SystemExit("Gladsheim needs Git 2.45 or later. Install it, then open a new terminal")


def choose(prompt, choices):
    tty_input = sys.stdin.isatty()
    if tty_input and os.name == "nt":
        import msvcrt
    elif tty_input:
        import termios
        import tty
        fd = sys.stdin.fileno()
        saved = termios.tcgetattr(fd)
        tty.setcbreak(fd, termios.TCSANOW)
    try:
        print(prompt, file=sys.stderr, flush=True)
        while True:
            if not tty_input:
                line = sys.stdin.readline()
            elif os.name == "nt":
                line = msvcrt.getwch()
                if line in ("\x00", "\xe0"):
                    msvcrt.getwch()
                    continue
            else:
                line = sys.stdin.read(1)
            if not line or line in ("\x03", "\x04", "\x1b"):
                return "q"
            choice = line.strip().lower()
            if choice in (*choices, "q"):
                if tty_input:
                    print(f"  › {choice}" if os.name != "nt" else f"  > {choice}", file=sys.stderr)
                return choice
    finally:
        if tty_input and os.name != "nt":
            termios.tcsetattr(fd, termios.TCSANOW, saved)


def demo(tmp, interactive=False, tui=False):
    source = tmp / "sample"
    source.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    env.update(GLADSHEIM_HOME=str(tmp / "state"), GLADSHEIM_WORK=str(tmp))

    def git(*args):
        return sp.check_output(
            [
                "git",
                "-c",
                "user.name=Sample",
                "-c",
                "user.email=demo@example.invalid",
                "-c",
                "core.hooksPath=",
                "-c",
                "commit.gpgSign=false",
                *args,
            ],
            cwd=source,
            env=env,
        )

    def cli(*args):
        raw = sp.check_output(
            [binary, "--json", *args], cwd=source, env=env, timeout=30
        )
        return json.loads(raw)["data"]

    git("init", "-q")
    (source / "quota.py").write_text(
        "def allowed(remaining):\n    return remaining >= 0\n"
    )
    git("add", "quota.py")
    git("commit", "-qm", "Example")
    rev = git("rev-parse", "HEAD").decode().strip()
    # The walkthrough owns the screen across all short-lived Rust views.
    entered = False

    def screen(step):
        nonlocal entered
        if not entered:
            if not sys.stdout.isatty() or not sys.stdin.isatty():
                raise SystemExit("--tui requires an interactive terminal")
            entered = True
            sys.stdout.write("\x1b[?1049h\x1b[?25l")
            sys.stdout.flush()
        result = sp.run([binary, "demo-choice", step], cwd=source, env=env,
                        text=True, stderr=sp.PIPE)
        if result.returncode:
            raise RuntimeError(result.stderr)
        key = result.stderr.strip()
        if key not in {"reveal": ("r","q"), "challenge": ("a","b","q"),
                       "decide": ("f","d","q"), "summary": ("q",)}[step]:
            raise RuntimeError("Unexpected demo selection")
        return key

    cli("up")
    try:
        r = cli(
            "new",
            "Does the quota reject a job at zero remaining turns?",
            "--budget",
            "3",
            "--reviewer",
            "Boundary reviewer",
            "--reviewer",
            "Maintainer",
        )
        i = r["id"]

        def answer(seat, body):
            j = cli("prompt", i, seat)["job"]
            if not cli("start", j)["new"]:
                raise RuntimeError("Demo job already started")
            cli("answer", j, body)

        answer("a", "No. quota.py line 2 accepts zero.")
        assert "accepts zero" not in str(cli("show", i))
        answer("b", "Yes. Negative balances are rejected.")
        if tui and screen("reveal") == "q":
            return
        if interactive:
            print(
                "GLADSHEIM   Offline demo   /   scripted reviewers   /   q quits",
                file=sys.stderr,
            )
            print(r["question"], file=sys.stderr)
            print((source / "quota.py").read_text(), file=sys.stderr)
            if (
                choose("Both answers are hidden. [r] Reveal together   [q] Leave", "r")
                == "q"
            ):
                return
        shown = cli("reveal", i)
        if tui:
            seat = screen("challenge")
            if seat == "q":
                return
        elif interactive:
            for job in shown["jobs"]:
                print(f"{job['seat'].upper()}  {job['answer']}", file=sys.stderr)
            seat = choose(
                "Who should check zero again? [a] Boundary reviewer   [b] Maintainer   [q] Leave",
                "ab",
            )
            if seat == "q":
                return
        else:
            seat = "b"
        cli("challenge", i, seat, "Evaluate the equality case at zero.")
        reply = (
            "Correction. At zero the comparison is true. The last job was already spent."
            if seat == "b"
            else "Confirmed. At zero, 0 >= 0 evaluates to True. The maintainer's objection concerns negative balances."
        )
        answer(seat, reply)
        if tui:
            decision = screen("decide")
            if decision == "q":
                return
        elif interactive:
            print(seat.upper(), reply, file=sys.stderr)
            decision = choose(
                "Your decision? [f] Fix the comparison   [d] Defer for clarification   [q] Leave without a decision",
                "fd",
            )
            if decision == "q":
                return
        else:
            decision = "f"
        resolution = (
            "Change the comparison to > 0 and add a boundary test."
            if decision == "f"
            else "Defer changes until the meaning of zero is confirmed."
        )
        objection = (
            "Concurrency remains untested."
            if seat == "b"
            else "The maintainer's original claim remains unresolved."
        )
        cli(
            "decide",
            i,
            resolution,
            "quota.py line 2, allowed(0) is True.",
            "--owner",
            "Demo participant" if interactive or tui else "Demo owner",
            "--scope",
            "Single counter",
            "--objection",
            objection,
            "--acceptance",
            "Both zero and negative values are rejected."
            if decision == "f"
            else "The owner documents the intended behavior at zero.",
        )
        output = cli("export", i)
        assert all(
            value in output
            for value in (
                rev,
                reply,
                "Boundary reviewer",
                "Maintainer",
                resolution,
                objection,
            )
        )
        if tui:
            screen("summary")
            return
        print("Synthetic review · scripted reviewers · no model calls\n")
        print(output)
    finally:
        try:
            cli("shutdown")
        finally:
            if entered:
                sys.stdout.write("\x1b[0m\x1b[?25h\x1b[?1049l")
                sys.stdout.flush()
        for _ in range(100):
            if not (tmp / "state" / "engine.sock").exists():
                break
            time.sleep(0.01)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--tui", action="store_true", help="Reveal, challenge and decide a sample review in the terminal UI")
    mode.add_argument(
        "--interactive",
        action="store_true",
        help="Choose a reviewer to challenge and decide how to proceed",
    )
    args = parser.parse_args()
    if sp.run(["git", "--no-lazy-fetch", "--version"], capture_output=True).returncode:
        raise SystemExit("Gladsheim needs Git 2.45 or later. Found " + sp.getoutput("git --version"))
    if hasattr(signal, "SIGHUP"):  # A closed terminal must not leave the engine running.
        signal.signal(signal.SIGHUP, lambda *_: sys.exit(1))
    with tempfile.TemporaryDirectory() as work:
        demo(Path(work).resolve(), args.interactive, args.tui)
