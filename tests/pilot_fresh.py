"""One-off reviewers on full rooms. Real terminal, engine and simulated channel."""
import json
import os
import sys
import time
import unittest
from unittest.mock import patch

import pilot

sys.path.insert(0, str(pilot.ROOT / "integrations/mattermost"))
from check import Bridge, Wire


@unittest.skipUnless(os.name == "posix", "uses PTY and stand-in clients")
class Fresh(pilot.Pilot):
    def setUp(self):
        super().setUp()
        self.calls = self.launch_fixture_pair()
        self.env.update(GLADSHEIM_ROOM_EXIT="detach", GLADSHEIM_BIN=str(pilot.BIN))

    def post(self, text, root=""):
        start = len(self.wire.out)
        key = self.wire.post(text, root)
        for _ in range(160):
            self.bridge.tick()
            if not self.bridge.one("SELECT count(*) FROM pending"):
                return key, "\n".join(body for _, body in self.wire.out[start:])
            time.sleep(.05)
        self.fail("pending after " + text)

    def channel(self, git=False):
        self.wire = Wire()
        config = dict(profiles=["claude:fixture:low", "codex:fixture:low"],
                      conversation=True, url="https://chat.invalid", channel=self.wire.channel)
        if git:
            config["projects"] = {"demo": dict(path=str(self.repo), revision=self.sha)}
        env = patch.dict(os.environ, self.env)
        env.start()
        self.addCleanup(env.stop)
        self.bridge = Bridge(self.wire, config, self.root / "wire.db")
        self.addCleanup(self.bridge.db.close)
        command = "!glad project demo" if git else "!glad chat"
        root, _ = self.post(command + " Held room fixture")
        if git:
            self.post("!glad reveal", root)
        room = self.bridge.one("SELECT room FROM rooms WHERE root=?", root)
        for seat in "ab":
            self.ok("seat", room, seat)
        view = self.ok("show", room)
        self.assertEqual(view["mattermost"], self.bridge.scope)
        return root, view

    def unchanged_seats(self, before, count):
        after = self.ok("show", before["id"])
        self.assertEqual([p["owner"] for p in before["participants"]],
                         [p["owner"] for p in after["participants"]])
        self.assertTrue(all(p["session"] for p in after["participants"]))
        self.assertEqual(before["remaining"] - after["remaining"], count)
        self.assertEqual(len(after["jobs"]), len(before["jobs"]) + count)
        return after["jobs"][-1]

    def test_withdraw_failed_check(self):
        root, view = self.channel()
        self.post("!glad quote A 1.1", root)
        _, out = self.post("!glad fresh expired-login-test", root)
        self.assertIn("!glad unrequest", out)
        self.assertIn("P1 bleibt offen", self.post("!glad unrequest", root)[1])
        self.assertIn("Prüfung zurückgezogen", self.post("!glad waiting", root)[1])
        self.assertEqual(self.unchanged_seats(view, 1)["omission"], "missing")
        self.assertEqual(len(self.calls.read_text().splitlines()), 3)

    def test_solo_independent(self):
        room = self.ok("chat", "Solo room", "--member", "Lead")["id"]
        turn = self.ok("turn", room, "a", "--seconds", "4")
        self.ok("reply", turn["job"], "selected-711\n\nother-842")
        view = self.ok("show", room)
        _, step, _ = self.open_room()
        step(b"Solo room", b"c")
        step(b"Independent check", b"]")
        step(b"Paragraph 1", b"i")
        step(b"Question for the new reviewer", b"Verify quote\t\x15claude:fixture:low\r\r")
        step(b"Checked just the selected paragraph.")
        self.unchanged_seats(view, 1)

    def test_channel_moderator_then_step_answered_in_room(self):
        root, view = self.channel()
        _, summary = self.post("!glad forseti fresh A summary-case", root)
        self.assertIn("Two queues remain.", summary)
        self.unchanged_seats(view, 1)
        _, question = self.post("!glad step start fresh B First step?", root)
        self.assertIn("Do you accept a restart test", question)
        self.assertIn("!glad step 1", question)
        self.unchanged_seats(view, 2)
        _, step, _ = self.open_room()
        step(b"Two queues remain.", b"!")
        step(b"Answer the open decision step", b"\x1b[B\r")
        step(b"Your answer", b"2\r")
        step(b"How long may recovery take?", b"q")
        self.unchanged_seats(view, 3)
        self.assertEqual(len(self.calls.read_text().splitlines()), 5)

    def test_tui_withdraw_failed_check(self):
        root, view = self.channel()
        self.post("!glad quote A 1.1", root)
        self.post("!glad fresh expired-login-test", root)
        _, step, _ = self.open_room()
        step(b"Withdraw request", b"k")
        step(b"Withdrawn")
        self.assertEqual(self.unchanged_seats(view, 1)["omission"], "missing")
        self.assertEqual(len(self.calls.read_text().splitlines()), 3)

    def test_tui_original_check(self):
        _, view = self.channel(git=True)
        (self.repo / "example").write_text("private change")
        _, step, _ = self.open_room()
        step(b"selected-711", b"c")
        step(b"Independent check", b"]")
        step((b"Paragraph 1", b"selected-711"), b"I")
        step((b"Question for the new reviewer", b"paragraph 1", b"Git " + self.sha[:11].encode(),
              b"one turn", b"Profile", b"fixture:low"), b"Verify quote at original\t\x15claude:fixture:low\r\r")
        step(b"Checked just the selected paragraph.")
        self.assertEqual(self.unchanged_seats(view, 1)["point"]["material"], "original")
        self.assertEqual((self.repo / "example").read_text(), "private change")

    def test_room_summary_and_check(self):
        members = [arg for letter in "abcde" for arg in ("--member", "Tester " + letter)]
        room = self.ok("chat", "Five seats", *members, "--order", "together")["id"]
        for seat in "abcde":
            turn = self.ok("turn", room, seat, "--seconds", "4")
            self.ok("reply", turn["job"], "selected-711\n\nother-842")
        view = self.ok("show", room)
        _, step, _ = self.open_room()
        step(b"Five seats", b"!")
        step(b"Independent moderator", b"\r")
        step(b"Focus", b"\x1b")
        step(b"Five seats", b"!")
        self.unchanged_seats(view, 0)
        step(b"Independent moderator", b"\r")
        step(b"Focus", b"summary-case\t\x15claude:fixture:low\r\r")
        page = step(b"Two queues remain.", b"c")
        self.assertNotIn(b"Owner focus (quoted)", page)
        step(b"Independent check", b"\x1b[D")
        step(b"selected-711", b"]")
        step(b"Paragraph 1", b"i")
        step(b"Question for the new reviewer", b"Verify quote\t\x15claude:fixture:low\r\r")
        step(b"Checked just the selected paragraph.")
        self.assertEqual(self.unchanged_seats(view, 2)["voice"]["kind"], "check")
        self.assertEqual(len(self.calls.read_text().splitlines()), 2)

    def test_room_question_answered_in_channel(self):
        root, view = self.channel()
        _, step, _ = self.open_room()
        step(b"Held room fixture", b"!")
        step(b"Decide step by step", b"\x1b[B\r")
        step(b"Question", b"First step?\t\x15claude:fixture:low\r\r")
        step(b"Do you accept a restart test", b"q")
        start = len(self.wire.out)
        self.bridge.tick()
        self.bridge.tick()
        replies = "\n".join(t for key, t in self.wire.out[start:] if key == root)
        self.assertIn("!glad step 1", replies)
        self.assertIn("First step?", replies)
        self.assertNotIn("Act as Forseti", replies)
        self.assertNotIn('"trail"', replies)
        self.assertEqual(replies.count("Do you accept a restart test"), 1)
        key, answer = self.post("!glad step 2", root)
        self.assertIn("How long may recovery take?", answer)
        self.bridge.incoming(self.wire.get(key))
        self.assertIn("Abgebrochen", self.post("!glad step stop", root)[1])
        self.unchanged_seats(view, 2)

    def test_original_at_bound_commit(self):
        root, view = self.channel(git=True)
        (self.repo / "example").write_text("private change")
        self.post("!glad quote A 1.1", root)
        _, preview = self.post("!glad original A", root)
        self.assertIn("Originalcode am Commit " + self.sha, preview)
        _, result = self.post("!glad fresh Verify quote at original", root)
        self.assertIn("Checked just the selected paragraph.", result)
        job = self.unchanged_seats(view, 1)
        self.assertEqual(job["point"]["material"], "original")
        self.assertEqual((self.repo / "example").read_text(), "private change")

    def test_cli_preview_no_fallback(self):
        _, view = self.channel()
        room = view["id"]
        cmd = ["voice", room, "--client", "claude:fixture:low"]
        task = ["moderation", "summary-case"]
        proof = self.ok(*cmd, *task)["voice"]
        self.assertIn("selected-711", proof["prompt"])
        guarded = ["--send-id", "one-turn", *cmd, "--guard", proof["guard"]]
        self.reject(*guarded, "moderation", "changed focus")
        self.unchanged_seats(view, 0)
        self.ok(*guarded, *task)
        self.ok("wait", room, "--seconds", "8")
        self.ok(*guarded, *task)
        self.reject("--send-id", "second-turn", *guarded[2:], *task)
        self.assertEqual(self.unchanged_seats(view, 1)["voice"]["kind"], "moderation")
        self.assertEqual(len(self.calls.read_text().splitlines()), 3)

    def test_quote_scope_expiry_and_duplicate(self):
        root, view = self.channel()
        for change in ("cancel", "delete", "expire", "edit"):
            key, out = self.post("!glad quote A 1.1", root)
            self.assertIn("!glad fresh", out)
            if change == "cancel":
                self.post("!glad cancel", root)
            elif change == "expire":
                pin = json.loads(self.bridge.one("SELECT pin FROM citations WHERE root=?", root))
                pin["expires"] = 1
                self.bridge.db.execute("UPDATE citations SET pin=? WHERE root=?", (json.dumps(pin), root))
            elif change == "edit":
                self.wire.posts[key]["message"] = "!glad quote A 1.2"
            else:
                self.wire.posts[key]["delete_at"] = 1
            self.post("!glad fresh Verify quote", root)
            self.unchanged_seats(view, 0)
        self.post("!glad quote A 1.1", root)
        key, out = self.post("!glad fresh Verify quote", root)
        self.assertIn("Checked just the selected paragraph.", out)
        self.bridge.incoming(self.wire.get(key))
        job = self.unchanged_seats(view, 1)
        self.assertEqual(job["point"]["source"], view["jobs"][0]["job"])
        self.assertEqual(len(self.calls.read_text().splitlines()), 3)


def load_tests(loader, tests, pattern):
    return unittest.TestSuite(Fresh(n) for n in vars(Fresh) if n.startswith("test_"))


if __name__ == "__main__":
    unittest.main()
