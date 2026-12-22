"""Rehearse access rotation and receipt recovery with a temporary local HTTPS endpoint."""
import json
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import os
import secrets
import ssl
import subprocess as sp
import tempfile
import threading
import unittest
from unittest.mock import patch

from transport import Channel, Blocked
from texts import load

load("de")


class Recovery(unittest.TestCase):
    def test_rotate(self):
        bot, owner, channel, team, root, post = (s * 26 for s in "bocgrp")
        receipt = "answer-" + secrets.token_hex(8)
        text = "Keep the original reply."
        item = dict(id=post, user_id=bot, channel_id=channel, root_id=root, delete_at=0,
                    message=text, props=dict(gladsheim_receipt=receipt))
        members = [dict(user_id=owner), dict(user_id=bot)]
        routes = {
            "/users/me": dict(id=bot, delete_at=0),
            f"/channels/{channel}": dict(id=channel, team_id=team, type="P", delete_at=0),
            f"/channels/{channel}/members?per_page=200": members,
            f"/posts/{root}/thread": dict(posts={post: item}),
        }
        token = secrets.token_hex(32)
        requests = []

        class Endpoint(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_GET(self):
                requests.append(self.command)
                if self.headers.get("Authorization") != "Bearer " + token:
                    self.send_error(401)
                    return
                raw = json.dumps(routes[self.path.removeprefix("/api/v4")]).encode()
                self.send_response(200)
                self.send_header("Content-Length", str(len(raw)))
                self.end_headers()
                self.wfile.write(raw)

            def do_POST(self):
                requests.append(self.command)
                self.send_error(405)

        with tempfile.TemporaryDirectory() as d:
            cert, key, access = (Path(d) / n for n in ("cert.pem", "key.pem", "access"))
            sp.run(["openssl", "req", "-x509", "-nodes", "-newkey", "rsa:2048",
                    "-keyout", key, "-out", cert, "-days", "1", "-subj", "/CN=localhost",
                    "-addext", "subjectAltName=IP:127.0.0.1"], check=True, capture_output=True)
            ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ctx.load_cert_chain(cert, key)
            with HTTPServer(("127.0.0.1", 0), Endpoint) as server, patch.dict(
                    os.environ, SSL_CERT_FILE=str(cert)):
                server.socket = ctx.wrap_socket(server.socket, server_side=True)
                worker = threading.Thread(target=server.serve_forever, daemon=True)
                worker.start()
                cfg = dict(url=f"https://127.0.0.1:{server.server_port}", bot=bot, owner=owner,
                           channel=channel, team=team)
                try:
                    access.write_text(token)
                    old = Channel(cfg, access)
                    old.check()
                    token = secrets.token_hex(32)
                    fresh = Path(d) / "replacement"
                    fresh.write_text(token)
                    fresh.replace(access)
                    with self.assertRaisesRegex(Blocked, "401"):
                        old.check()
                    restored = Channel(cfg, access)
                    self.assertEqual(restored.recover(root, receipt, text), post)
                    with self.assertRaisesRegex(Blocked, "uncertain"):
                        restored.recover(root, receipt, "Stale backup")
                    item["edit_at"] = 1
                    with self.assertRaisesRegex(Blocked, "uncertain"):
                        restored.recover(root, receipt, text)
                    members.append(dict(user_id="z"*26))
                    with self.assertRaisesRegex(Blocked, "audience"):
                        restored.check()
                    self.assertEqual(set(requests), {"GET"})
                finally:
                    server.shutdown()
                    worker.join()


if __name__ == "__main__":
    unittest.main()
