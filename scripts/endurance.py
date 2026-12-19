"""Exercise a frozen manual engine in a disposable home. No model or network."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tempfile
import time


def run(binary, hours, interval):
    with tempfile.TemporaryDirectory(prefix="glad-") as root:
        base = Path(root)
        exe = shutil.copy2(binary, base)
        env = dict(os.environ, GLADSHEIM_HOME=str(base/"home"), GLADSHEIM_WORK=root)
        def call(*args):
            data = sp.check_output([exe, "--json", *args], env=env, cwd=root, timeout=30)
            return json.loads(data)["data"]
        def boot():
            p = sp.Popen([exe,"engine"], cwd=root, env=env)
            for _ in range(100):
                try:
                    call("list")
                    return p
                except sp.CalledProcessError:
                    time.sleep(.1)
            p.kill()
            p.wait()
            raise RuntimeError("engine unavailable")
        start = time.monotonic()
        engine = boot()
        count = restarts = 0
        print("started",time.ctime(),hashlib.sha256(Path(exe).read_bytes()).hexdigest(),flush=True)
        try:
            while True:
                if count % 25 == 0:
                    room = call("chat","Synthetic history","--budget","100","--seconds","172800")
                    key = room["id"]
                else:
                    room = call("discuss",key,"Synthetic round "+str(count))
                for j in room["jobs"][-2:]:
                    call("start",j["job"])
                    call("answer",j["job"],j["job"]+" "+("example "*250))
                if count % 12 == 0:
                    engine.kill()
                    engine.wait(timeout=10)
                    engine = boot()
                    restarts += 1
                state = call("show",key)
                if state["remaining"] != 100-2*(count%25+1) or not state["jobs"][-1]["answer"].startswith(j["job"]):
                    raise RuntimeError("state mismatch")
                count += 1
                elapsed = time.monotonic()-start
                print(f"{elapsed:.2f}s {count} rounds {restarts} restarts",flush=True)
                if elapsed >= hours*3600:
                    break
                time.sleep(min(interval,hours*3600-elapsed))
            call("shutdown")
            if engine.wait(timeout=10):
                raise RuntimeError("shutdown failed")
            print("PASS",flush=True)
        finally:
            if engine.poll() is None:
                engine.terminate()
                engine.wait(timeout=10)


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    parser.add_argument("--hours",type=float,default=24)
    parser.add_argument("--interval",type=float,default=300)
    args=parser.parse_args()
    if not (0 < args.hours <= 33 and args.interval >= 1):
        parser.error("use 0 < hours <= 33 and interval >= 1")
    run(args.binary,args.hours,args.interval)
