"""Private, synthetic Codex credentials for the offline clients."""
import base64
import json


def login(root, epoch=4102444800, account="first"):
    owner = root/"owner-codex"
    owner.mkdir(exist_ok=True)
    payload = base64.urlsafe_b64encode(json.dumps(dict(exp=epoch)).encode()).decode().rstrip("=")
    tokens = dict(access_token=f"fixture.{payload}.fixture", refresh_token="owner-only", account_id=account)
    (owner/"auth.json").write_text(json.dumps(dict(auth_mode="chatgpt", tokens=tokens, other_sessions=["private"])))
    (owner/"config.toml").write_text("# private")
    (owner/"AGENTS.md").write_text("private")
    return str(owner)
