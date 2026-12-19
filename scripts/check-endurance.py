"""Check the evidence from one uninterrupted 24-hour endurance.py run."""
import argparse
from pathlib import Path
import re


STEP = re.compile(r"([0-9]+\.[0-9]{2})s ([0-9]+) rounds ([0-9]+) restarts")


def check(log, digest):
    lines = log.splitlines()
    start = [i for i, line in enumerate(lines) if line.startswith("started ")]
    if (len(start) != 1 or not re.fullmatch("[0-9a-f]{64}", digest)
            or not lines[start[0]].endswith(" " + digest)):
        raise ValueError("missing, repeated or unexpected build")
    if lines.count("PASS") != 1 or lines[-1] != "PASS" or "Traceback" in log:
        raise ValueError("no clean completion")
    previous, rounds, restarts = 0.0, 0, 0
    for line in lines[start[0]+1:-1]:
        step = STEP.fullmatch(line)
        if not step:
            if "rounds" in line or "restarts" in line:
                raise ValueError("invalid sample")
            continue  # Engine readiness and transient reconnect messages.
        elapsed, index, kills = step.groups()
        rounds += 1
        restarts += int((rounds-1) % 12 == 0)
        if int(index) != rounds or int(kills) != restarts or float(elapsed) < previous:
            raise ValueError("inconsistent sequence")
        previous = float(elapsed)
    if previous < 86400 or restarts < 24:
        raise ValueError("expected at least one full day and 24 engine restarts")
    return f"{digest} {previous:.2f}s {rounds} rounds {restarts} restarts"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("sha256", help="expected digest of the frozen executable")
    args = parser.parse_args()
    try:
        print(check(args.log.read_text(), args.sha256))
    except ValueError as exc:
        parser.error(str(exc))
