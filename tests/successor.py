"""Continue from a decision in the terminal room and on the command line.
A temporary home, a real engine and the offline stand-in clients. No network."""
import json
import os
import sys
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pilot


@unittest.skipUnless(os.name == "posix", "requires PTY")
class FollowUp(unittest.TestCase):
    setUp = pilot.Pilot.setUp
    launch = pilot.Pilot.launch
    kill = pilot.Pilot.kill
    exec = pilot.Pilot.exec
    ok = pilot.Pilot.ok
    reject = pilot.Pilot.reject
    open_room = pilot.Pilot.open_room
    launch_fixture_pair = pilot.Pilot.launch_fixture_pair
    PAIR = ("--profile", "claude:fixture:low", "--profile", "codex:fixture:low")

    def settled(self, room):
        for _ in range(150):
            view = self.ok("show", room)
            if all(j["state"] == "done" for j in view["jobs"]):
                return view
            time.sleep(.1)
        self.fail("round stalled")

    def decided(self):
        self.launch_fixture_pair()
        room = self.ok("--send-id", "opening", *self.PAIR, "chat", "Which queue?",
                       "--member", "Ada", "--member", "Lin")["id"]
        self.settled(room)
        self.ok("decide", room, "--objection", "Mirroring unmeasured", "--follow-up", "Measure mirroring",
                "--", "Keep one queue", "Restart test passed")
        return room, self.ok("show", room)

    def test_room_previews_cancels_opens_and_links(self):
        room, before = self.decided()
        ui, step, master = self.open_room()
        step(b"Continue from decision", b"C")
        step(b"What changed?", b"The broker now mirrors. Still one queue?\r")
        page = step((b"[x] Decision", b"[x] Reason or evidence", b"[x] Remaining objection", b"Show preview"), b"\r")
        page = step((b"nothing is opened or started yet", b"Keep one queue", b"Restart test passed",
                     b"Mirroring unmeasured", b"Measure mirroring", b"Ada (claude:fixture:low)",
                     b"Lin (codex:fixture:low)", b"up to 20 answers", b"Esc cancel, nothing starts"), b"\x1b")
        self.assertNotIn(b"sha256", page)
        # Cancelled before the start: no room, no turn, the preview is withdrawn.
        step(b"Continue from decision")
        self.assertEqual(len(self.ok("list")), 1)
        self.assertEqual(self.ok("linked", room)["successors"], [])

        os.write(master, b"C")
        step(b"What changed?", b"The broker now mirrors. Still one queue?\r")
        # Leave the follow-up out, keep the rest.
        step(b"Show preview", b"\x1b[A")
        step(b"[x] Follow-up", b"\r")
        step(b"[ ] Follow-up", b"\x1b[B")
        step(b"[ ] Follow-up", b"\r")
        page = step((b"Keep one queue", b"Mirroring unmeasured", b"Enter open the room"), b"\r")
        self.assertNotIn(b"Measure mirroring", page)
        step(b"Follow-up room opened")
        rooms = self.ok("list")
        self.assertEqual(len(rooms), 2)
        new = next(r["id"] for r in rooms if r["id"] != room)
        view = self.settled(new)
        self.assertEqual(view["question"], "The broker now mirrors. Still one queue?")
        self.assertEqual([p["label"] for p in view["participants"]], ["Ada", "Lin"])
        self.assertTrue(all(j["native"]["state"] == "done" for j in view["jobs"]))
        self.assertEqual(self.ok("show", room), before)

        # From the new room back to the decision, and forward again.
        os.write(master, b"K")
        step((b"Decision this room continues from", b"Which queue?"), b"\r")
        step((b"Keep one queue", b"Linked rooms"), b"K")
        step((b"Follow-up room", b"Still one queue?"), b"\r")
        step(b"Still one queue?", b"q")
        step(b"Keep state and detach", b"k")
        self.assertEqual(pilot.wait_terminal(ui, master), 0)

        # After a restart both directions are still there.
        self.kill()
        self.launch("--enable-native")
        self.assertEqual(self.ok("linked", new)["origin"]["id"], room)
        self.assertEqual([s["id"] for s in self.ok("linked", room)["successors"]], [new])

    def test_command_line_preview_approve_repeat_and_cancel(self):
        room, before = self.decided()
        ask = ("continue", room, "And with two regions?", "--recorded")
        plain = pilot.sp.run([pilot.BIN, *ask], cwd=self.repo, env=self.env, text=True, capture_output=True, timeout=10)
        self.assertEqual(plain.returncode, 0, plain.stderr)
        for expected in ("Your question", "Keep one queue", "Mirroring unmeasured", "Recipients: A, B",
                         "Nothing was opened or started", "--approve"):
            self.assertIn(expected, plain.stdout)
        self.assertNotIn("{", plain.stdout)
        shown = self.ok(*ask)
        self.assertEqual(len(self.ok("list")), 1)
        # A newer preview replaced the printed one; a cancel ends the newest.
        code = plain.stdout.split("--approve ")[1].split()[0]
        self.reject(*ask, "--approve", code)
        self.ok("continue", room, "--cancel")
        self.reject(*ask, "--approve", shown["code"])
        self.reject("continue", room)
        self.reject("continue", room, "Next?", "--point", "9")
        self.assertEqual(len(self.ok("list")), 1)

        shown = self.ok("--send-id", "x", *self.PAIR, *ask)
        self.assertEqual(shown["profiles"], list(self.PAIR[1::2]))
        opened = self.ok("--send-id", "x", *self.PAIR, *ask, "--approve", shown["code"])
        self.assertTrue(opened["fresh"])
        new = opened["room"]["id"]
        self.settled(new)
        runs = len((self.root/"calls").read_text().splitlines())
        again = self.ok("--send-id", "y", *self.PAIR, *ask, "--approve", shown["code"])
        self.assertFalse(again["fresh"])
        self.assertEqual(again["room"]["id"], new)
        time.sleep(.5)
        self.assertEqual(len((self.root/"calls").read_text().splitlines()), runs, "nothing started twice")
        self.assertEqual(len(self.ok("list")), 2)
        self.assertEqual(self.ok("show", room), before)
        text = pilot.sp.run([pilot.BIN, "linked", new], cwd=self.repo, env=self.env, text=True,
                            capture_output=True, timeout=10).stdout
        self.assertIn("Continues from decision", text)
        self.assertIn("Which queue?", text)


if __name__ == "__main__":
    unittest.main()
