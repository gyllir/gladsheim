"""Non-inference native transport checks. No prompt, tokens or history retained."""
import json
import os
import subprocess as sp
import tempfile
from pathlib import Path


def run(cmd, data=""):
    return sp.run(cmd, input=data, text=True, capture_output=True, timeout=25)


def probe():
    run(["git", "init", "-q"])
    Path("sample.txt").write_text("one\ntwo\n")
    for name in ("codex", "claude"):
        version = run([name, "--version"])
        print(name, version.stdout.strip())
    status = run(["claude", "auth", "status"])
    print("claude logged in", json.loads(status.stdout)["loggedIn"])
    cli = run(["claude", "--help"]).stdout
    for option in ("--effort", "--model", "--resume", "--permission-mode",
                   "--input-format", "--output-format", "stream-json", "--tools"):
        assert option in cli, option
    print("claude flags available")
    msg = dict(type="control_request", request_id="init", request=dict(subtype="initialize"))
    result = run(["claude", "-p", "--input-format", "stream-json", "--output-format",
                  "stream-json", "--verbose", "--tools", "", "--strict-mcp-config",
                  "--no-session-persistence"], json.dumps(msg) + "\n")
    result.check_returncode()
    events = [json.loads(line) for line in result.stdout.splitlines()]
    replies = [e["response"] for e in events if e["type"] == "control_response"]
    assert len(replies) == 1 and replies[0]["request_id"] == "init"
    print("claude models", len(replies[0]["response"]["models"]),
          "hook responses", sum(e.get("subtype") == "hook_response" for e in events))
    # Keep stdin open until the replies arrive, close without starting a turn.
    with sp.Popen(["codex", "app-server", "--listen", "stdio://"],
                  stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL, text=True) as proc:
        try:
            def call(method, params, i=None):
                message = dict(method=method, params=params)
                if i is not None:
                    message["id"] = i
                print(json.dumps(message), file=proc.stdin, flush=True)
                if i is not None:
                    for line in proc.stdout:
                        reply = json.loads(line)
                        if reply.get("id") == i and "method" not in reply:
                            return reply["result"]
                    raise RuntimeError("unexpected EOF")
            call("initialize", {"clientInfo": {"name": "gladsheim", "version": "0.1.0"}}, 1)
            call("initialized", {})
            acct = call("account/read", {"refreshToken": False}, 2)
            print("codex account type", (acct["account"] or {}).get("type"))
            models = call("model/list", {}, 3)["data"]
            print("codex models", len(models), "with effort choices",
                  sum(bool(m.get("supportedReasoningEfforts")) for m in models))
            assert models
            t=call("thread/start",dict(cwd=os.getcwd(),sandbox="read-only",
                    approvalPolicy="never",ephemeral=True,modelProvider="openai"),4)
            print("codex ephemeral thread", t["sandbox"]["type"],
                  "approval", t["approvalPolicy"],"provider",t["modelProvider"])
            assert t["sandbox"]["type"]=="readOnly" and t["approvalPolicy"]=="never"
            assert t["modelProvider"]=="openai"
        finally:
            proc.kill()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        os.chdir(work)
        probe()
