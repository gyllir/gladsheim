"""Integration probe with a throwaway Codex profile and synthetic tool request."""

import contextlib
import json
import os
import queue
import shlex
import subprocess as sp
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        self.send_error(404)

    def do_POST(self):
        if self.path != "/v1/responses":
            self.send_error(404)
            return
        self.rfile.read(int(self.headers["content-length"]))
        self.server.calls += 1
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        def send(kind, **data):
            self.wfile.write(
                (
                    "event: "
                    + kind
                    + "\ndata: "
                    + json.dumps(dict(type=kind, **data))
                    + "\n\n"
                ).encode()
            )

        rid = f"resp_{self.server.calls}"
        send("response.created", response={"id": rid})
        if self.server.calls == 1:
            item = {
                "type": "function_call",
                "name": "exec_command",
                "call_id": "call_test",
                "arguments": json.dumps({"cmd": "cat sample.txt"}),
            }
        else:
            item = {
                "type": "message",
                "id": "msg_test",
                "role": "assistant",
                "content": [{"type": "output_text", "text": "done"}],
            }
        send("response.output_item.done", item=item)
        send(
            "response.completed",
            response={"id": rid, "status": "completed", "output": [item]},
        )


def probe(work, port):
    profile = work / "profile"
    repo = work / "repo"
    profile.mkdir()
    repo.mkdir()
    (repo / "sample.txt").write_text("only test data")
    sp.run(["git", "init", "-q"], cwd=repo, check=True)
    env = {
        k: os.environ[k] for k in ("PATH", "USER", "LANG", "TMPDIR") if k in os.environ
    }
    env.update(HOME=str(work), CODEX_HOME=str(profile))
    marker = work / "seen"
    hook = work / "hook.py"
    hook.write_text("""import json,sys,pathlib
event=json.load(sys.stdin)
pathlib.Path(sys.argv[1]).write_text(event['hook_event_name'])
print('Synthetic rejection',file=sys.stderr)
sys.exit(2)
""")
    command = shlex.join([sys.executable, str(hook), str(marker)])
    (profile / "hooks.json").write_text(
        json.dumps(
            {
                "hooks": {
                    "PreToolUse": [
                        {
                            "matcher": "Bash",
                            "hooks": [{"type": "command", "command": command}],
                        }
                    ]
                }
            }
        )
    )
    config = f"""model="gpt-5.4"
model_provider="fixture"
[model_providers.fixture]
name="Fixture"
base_url="http://127.0.0.1:{port}/v1"
wire_api="responses"
[projects.{json.dumps(str(repo))}]
trust_level="trusted"
"""
    with contextlib.ExitStack() as processes:
        run_probe(profile, repo, config, command, env, marker, processes)


def run_probe(profile, repo, config, command, env, marker, processes):
    def start():
        (profile / "config.toml").write_text(config)
        p = sp.Popen(
            ["codex", "app-server", "--listen", "stdio://"],
            env=env,
            cwd=repo,
            stdin=sp.PIPE,
            stdout=sp.PIPE,
            stderr=sp.DEVNULL,
            text=True,
        )

        def close():
            if p.poll() is None:
                p.kill()
            p.wait(timeout=5)
            p.stdin.close()
            p.stdout.close()

        processes.callback(close)
        lines = queue.Queue()

        def read():
            for line in p.stdout:
                lines.put(json.loads(line))
            lines.put(None)

        threading.Thread(target=read, daemon=True).start()

        def rpc(n, method, **params):
            print(
                json.dumps({"id": n, "method": method, "params": params}),
                file=p.stdin,
                flush=True,
            )
            while True:
                v = lines.get(timeout=12)
                if v is None:
                    raise RuntimeError("exit")
                if v.get("id") == n:
                    if "error" in v:
                        raise RuntimeError(v["error"]["message"][:160])
                    return v["result"]

        rpc(1, "initialize", clientInfo={"name": "gladsheim", "version": "0.1.0"})
        print('{"method":"initialized","params":{}}', file=p.stdin, flush=True)
        hooks = rpc(2, "hooks/list", cwds=[str(repo)])["data"][0]["hooks"]
        (h,) = [x for x in hooks if x.get("command") == command]
        return p, rpc, h, lines

    p, rpc, h, lines = start()
    p.terminate()
    p.wait(timeout=5)
    if h["trustStatus"] != "untrusted":
        raise RuntimeError("fresh hook already trusted")
    config += f"\n[hooks.state.{json.dumps(h['key'])}]\ntrusted_hash={json.dumps(h['currentHash'])}\n"
    p, rpc, h, lines = start()
    try:
        if h["trustStatus"] != "trusted":
            raise RuntimeError("no trust")
        t = rpc(
            3,
            "thread/start",
            cwd=str(repo),
            sandbox="read-only",
            approvalPolicy="never",
            modelProvider="fixture",
            model="gpt-5.4",
            ephemeral=True,
        )
        sid = t["thread"]["id"]
        r = rpc(
            4,
            "turn/start",
            threadId=sid,
            input=[{"type": "text", "text": "Read sample.txt"}],
        )
        blocked = False
        while True:
            v = lines.get(timeout=15)
            if v is None:
                raise RuntimeError("exit")
            m = v.get("method")
            d = v.get("params", {})
            if d.get("threadId") != sid:
                continue
            if m == "hook/completed" and d.get("turnId") == r["turn"]["id"]:
                blocked |= (
                    d["run"]["status"] == "blocked"
                    and d["run"]["eventName"] == "preToolUse"
                )
            if m == "turn/completed" and d["turn"]["id"] == r["turn"]["id"]:
                if d["turn"]["status"] != "completed":
                    raise RuntimeError("expected completed turn")
                break
        if not blocked or marker.read_text() != "PreToolUse":
            raise RuntimeError("no matching hook denial")
        print("Codex reported a blocked PreToolUse inside a completed turn.")
    finally:
        p.terminate()
        p.wait(timeout=5)


if __name__ == "__main__":
    if os.name != "posix":
        raise SystemExit("POSIX fixture")
    with (
        tempfile.TemporaryDirectory() as d,
        ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server,
    ):
        server.calls = 0
        threading.Thread(target=server.serve_forever, daemon=True).start()
        probe(Path(d).resolve(), server.server_port)
