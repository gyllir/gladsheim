"""Create fresh synthetic input for a paired usability trial. Never calls a model."""

import json
import os
import subprocess as sp
import sys
import tempfile
from pathlib import Path


def prepare(parent: Path):
    directory = Path(tempfile.mkdtemp(prefix="reader-trial-", dir=parent))
    source = directory / "quota"
    source.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    for role in ("AUTHOR", "COMMITTER"):
        env.update(
            {
                f"GIT_{role}_NAME": "Sample",
                f"GIT_{role}_EMAIL": "sample@example.invalid",
                f"GIT_{role}_DATE": "2026-01-01T00:00:00Z",
            }
        )

    def git(*args):
        return sp.check_output(
            ["git", "-c", "core.hooksPath=", "-c", "core.autocrlf=false", *args],
            cwd=source,
            env=env,
            text=True,
            timeout=15,
        ).strip()

    git("init", "-q", "--object-format=sha1")
    (source / "quota.py").write_bytes(
        b"def allowed(remaining):\n    return remaining >= 0\n"
    )
    git("add", "quota.py")
    git("commit", "-qm", "Synthetic balance check")
    revision = git("rev-parse", "HEAD")
    for seat in ("a", "b"):
        git("clone", "-q", "--no-local", str(source), str(directory / seat))
        if git("-C", str(directory / seat), "rev-parse", "HEAD") != revision:
            raise RuntimeError("different revision")
    if revision != "8b874e222cf3bc53cd1c8d13ecb3d35f2af2ed4b":
        raise RuntimeError("unexpected fixture revision")
    # Keep evaluation material out of all three checkouts.
    for name, text in {
        "question.txt": "The policy requires a positive remaining balance. Does quota.py enforce it? Cite the line, give a counterexample and propose a fix. Read only quota.py.",
        "follow-up.txt": "Which adjacent inputs distinguish the proposed fix from an off-by-one error?",
        "reader.md": """# Independent reading

Use only the supplied record. Mark absent details as missing.

- Original question and commit
- First reviewer's finding
- Second reviewer's finding
- Who reconsidered which claim and why
- Supporting file and line
- Outstanding disagreement, if any
- Human decision and follow-up
- Statements with unclear attribution""",
    }.items():
        (directory / name).write_text(text + "\n", encoding="utf-8")
    print(json.dumps({"directory": str(directory), "revision": revision}, indent=2))


if __name__ == "__main__":
    prepare(Path(sys.argv[1] if len(sys.argv) > 1 else ".").resolve())
