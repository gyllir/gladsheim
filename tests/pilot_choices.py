#!/usr/bin/env python3
"""Forseti's decision steps on the surfaces: terminal room (PTY) and a simulated
Mattermost wire, each against a real engine in a temporary home with stand-in clients.
Run alone: python3 tests/pilot_choices.py"""
import os
import sys
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pilot
from pilot import BIN, ROOT, wait_terminal

DECISION = ("DECISION: Do you accept a restart test before choosing?\nCRITERION: Loss on restart.\n"
            "OPTION: Test first | Settles mirroring, opens the choice of broker.\n"
            "OPTION: Choose now | Skips the test, opens the rollback plan.\n"
            "RECOMMEND: Test first | Nobody measured mirroring.\nBASIS: A | Names loss on restart.")


class Choices(pilot.Pilot):
    @unittest.skipUnless(os.name == "posix", "requires PTY")
    def test_room_steps(self):
        view = self.ok("new", "test discussion", "--budget", "5")
        i = view["id"]
        for job in view["jobs"]:
            self.ok("start", job["job"])
            self.ok("answer", job["job"], "evidence-" + job["seat"])
        self.ok("reveal", i)
        ui, step, master = self.open_room()
        # The steps sit below the seats in the existing Forseti list: no new key.
        step(b"Ask A", b"!")
        step((b"choose a moderator", b"Decide step by step"), b"\x1b[B\x1b[B\r")
        step(b"choose the moderator", b"\r")
        page = step(b"One step per turn. You decide.", b"Which queue do I pick?\r")
        self.assertNotIn(b"Act as Forseti", page)
        # The conversation names the step. The brief and its data stay out of it.
        page = step((b"decision step 1", b"Which queue do I pick?"))
        self.assertNotIn(b"trail", page)
        room = self.ok("show", i)
        asked = room["jobs"][-1]
        self.assertEqual((len(room["jobs"]), asked["seat"], asked["forseti"]), (3, "a", "step"))
        self.ok("start", asked["job"])
        self.ok("answer", asked["job"], DECISION)
        left = self.ok("show", i)["remaining"]
        # The reply is shown as labelled lines, and `!` now offers to answer it.
        page = step((b"Decide: Do you accept a restart test", b"1 \xc2\xb7 Test first", b"Recommended"), b"!")
        self.assertNotIn(b"CRITERION:", page)
        step(b"Answer the open decision step", b"\x1b[B\x1b[B\r")
        # Stopping sends nothing and spends nothing.
        step((b"Decision step", b"Answer with 1, 2, ok, stop"), b"stop\r")
        step(b"Stopped by the owner")
        room = self.ok("show", i)
        self.assertEqual((len(room["jobs"]), room["remaining"]), (3, left))
        self.assertFalse(self.ok("forseti", i)["open"])
        self.reject("forseti", i, "--answer", "ok")
        # Start again before answering with a number.
        os.write(master, b"!")
        step(b"Decide step by step", b"\x1b[B\x1b[B\r")
        step(b"choose the moderator", b"\r")
        step(b"One step per turn. You decide.", b"Again?\r")
        step(b"Again?")
        asked = self.ok("show", i)["jobs"][-1]
        self.ok("start", asked["job"])
        self.ok("answer", asked["job"], DECISION)
        # The first step stays on screen: wait until the answer makes `!` available.
        step((b"Decide: Do you accept a restart test", b"[!] Forseti"), b"!")
        step(b"Answer the open decision step", b"\x1b[B\x1b[B\r")
        step(b"Your answer", b"2\r")
        step((b"decision step 2", b"Choose now"), b"q")
        step(b"Leave active thread?", b"k")
        self.assertEqual(wait_terminal(ui, master), 0)
        room = self.ok("show", i)
        self.assertEqual((len(room["jobs"]), room["phase"], room.get("decision")), (5, "open", None))
        self.assertIn('"answer":"Choose now"', room["jobs"][-1]["question"])
        # The command line reads the same step and previews an answer without sending.
        self.ok("start", room["jobs"][-1]["job"])
        self.ok("answer", room["jobs"][-1]["job"], "FACT: How long may recovery take?\nBLOCKS: The rollback plan.")
        read = self.ok("forseti", i)
        self.assertEqual((read["kind"], read["answers"], read["open"]), ("fact", ["unknown", "stop"], True))
        self.assertIn("Missing fact: How long may recovery take?", read["text"])
        # This room's budget is spent: an answer is handed back with what is settled.
        spent = self.ok("forseti", i, "--answer", "two hours")
        self.assertEqual((spent["move"], self.ok("show", i)["remaining"]), ("stop", 0))
        self.assertIn("No turns left in this room.", spent["text"])
        self.assertIn("Settled: How long may recovery take? → two hours", spent["text"])
        self.assertEqual(len(self.ok("show", i)["jobs"]), 5)

    @unittest.skipUnless(os.name == "posix", "requires PTY")
    def test_step_preview_shows_what_the_request_adds(self):
        view = self.ok("new", "test discussion", "--budget", "5")
        i = view["id"]
        for job in view["jobs"]:
            self.ok("start", job["job"])
            self.ok("answer", job["job"], "evidence-" + job["seat"])
        self.ok("reveal", i)
        # A tab before a token becomes a backslash and a letter in the request's data.
        token = "ghp_" + "Z9" * 18
        check = self.ok("check", i, view["jobs"][1]["job"], "a", "Is\t" + token + " valid?", "--material", "argument")
        job = check["jobs"][-1]["job"]
        self.ok("start", job)
        self.ok("answer", job, "Checked")
        ui, step, master = self.open_room()
        step(b"Ask A", b"!")
        step((b"choose a moderator", b"Decide step by step"), b"\x1b[B\x1b[B\r")
        step(b"choose the moderator", b"\r")
        step(b"One step per turn. You decide.", b"password=Tr7kq9Lm2xWv\x1b[17~")
        page = step(b"Decision context")
        page = page[page.rindex(b"what leaves this room"):]
        self.assertNotIn(token.encode(), page)
        self.assertNotIn(b"Tr7kq9Lm2xWv", page)
        # The check question in the history and in the data, and the typed password once.
        self.assertIn(b"possible secrets in 3 places", page)
        self.assertEqual(page.count(b"literal credential"), 1)
        os.write(master, b"\x1b")
        step(b"One step per turn. You decide.", b"\x15Is https://me:Pc8tPc8tPc8t@example.invalid up?\r")
        step(b"Pass turn")
        job = self.ok("show", i)["jobs"][-1]["job"]
        self.ok("start", job)
        self.ok("answer", job, "unusable")
        step(b"[!] Forseti", b"!")
        step((b"choose a moderator", b"Decide step by step"), b"\x1b[B\x1b[B\x1b[B\r")
        step(b"choose the moderator", b"\r")
        # Left empty, the request takes over the earlier question.
        step(b"One step per turn. You decide.", b"\x1b[17~")
        page = step(b"Decision context")
        page = page[page.rindex(b"Decision context"):]
        self.assertIn(b'"ask":"Is https://me:[removed]@', page)
        self.assertNotIn(token.encode(), page)
        self.assertNotIn(b"Pc8t", page)

    def test_channel_steps(self):
        from unittest.mock import patch
        sys.path.insert(0, str(ROOT / "integrations/mattermost"))
        self.addCleanup(sys.path.pop, 0)
        from check import Wire, Bridge
        from bridge import write_catalog
        self.env.update(GLADSHEIM_BIN=str(BIN), GLADSHEIM_ROOM_EXIT="detach")
        calls = self.launch_fixture_pair()
        wire = Wire()
        cfg = dict(projects={"demo": dict(path=str(self.repo), revision=self.sha)},
                   profiles=["claude:fixture:low", "codex:fixture:low"], conversation=True,
                   url="https://chat.invalid", channel=wire.channel)

        def send(text, root=""):
            wire.post(text, root)
            for _ in range(250):
                b.tick()
                if not b.one("SELECT count(*) FROM pending"):
                    return wire.out[-1][1]
                time.sleep(.04)
            self.fail("Round stalled")

        def started():
            return len(calls.read_text().splitlines())

        def room(root):
            return self.ok("show", b.one("SELECT room FROM rooms WHERE root=?", root))

        with patch.dict(os.environ, self.env):
            b = Bridge(wire, cfg, self.root / "bridge.db")
            self.addCleanup(b.db.close)
            write_catalog(self.home, b, cfg)
            root = wire.post("!glad chat Compare two queues")
            send("Which one survives a restart?", root)
            size, used = len(room(root)["jobs"]), started()
            # A mistaken entry asks nobody: no step is open, no moderator named, no such seat.
            for text, hint in [("step", "kein Entscheidungsschritt offen"), ("step 1", "kein Entscheidungsschritt offen"),
                               ("step start", "Wer soll moderieren"), ("step start Z Frage", "Wer soll moderieren")]:
                self.assertIn(hint, send("!glad " + text, root))
            self.assertEqual((len(room(root)["jobs"]), started()), (size, used))

            # Step 1 on B's own profile: readable German lines, no reply tags, no request data.
            reply = send("!glad step start B Which queue do I pick?", root)
            for line in ["**Entscheidung:** Do you accept a restart test before choosing?", "1. Test first:",
                         "Empfehlung: Test first.", "Grundlage (A):", "`!glad step ok`", "Nichts ist beschlossen"]:
                self.assertIn(line, reply)
            view = room(root)
            turn = view["jobs"][-1]
            self.assertEqual((len(view["jobs"]), turn["seat"], turn["forseti"], turn["native"]["provider"]),
                             (size + 1, "b", "step", "codex"))
            self.assertEqual(started(), used + 1)
            # Stopping costs nothing and starts nothing else.
            left = view["remaining"]
            self.assertIn("Abgebrochen. Nichts gesendet, nichts beschlossen.", send("!glad step stop", root))
            view = room(root)
            self.assertEqual((len(view["jobs"]), view["remaining"], view["phase"], started()),
                             (size + 1, left, "open", used + 1))
            self.assertIn("kein Entscheidungsschritt offen", send("!glad step ok", root))
            self.assertFalse(self.ok("forseti", view["id"])["open"])
            send("!glad step start B Which queue do I pick?", root)
            size += 1
            used += 1
            # The answer decides what comes next: option 2 leads to a missing fact.
            self.assertIn("1, 2", send("3", root))
            self.assertEqual(started(), used + 1)
            reply = send("2", root)
            self.assertIn("**Fehlender Beleg:** How long may recovery take?", reply)
            self.assertIn("`!glad step unknown`", reply)
            # Without the fact Forseti hands back. Nothing further can be answered.
            reply = send("!glad step unknown", root)
            self.assertIn("**Zurück an dich:** Run the restart test", reply)
            view = room(root)
            self.assertEqual((len(view["jobs"]), view.get("decision"), view["phase"]), (size + 3, None, "open"))
            self.assertIn("passt nicht zum offenen Schritt", send("!glad step ok", root))
            self.assertEqual((len(room(root)["jobs"]), started()), (size + 3, used + 3))
            # No raw brief, reply tag or request data ever reached the thread.
            thread = "\n".join(text for _, text in wire.out)
            for raw in ["Act as Forseti", "DECISION:", "OPTION:", "BASIS:", '"trail"', "RETURN:"]:
                self.assertNotIn(raw, thread)

            # The other answer in a second conversation: the recommendation leads elsewhere,
            # and an earlier decision alone is no evidence.
            other = wire.post("!glad chat Compare two queues")
            send("Which one survives a restart?", other)
            send("!glad step start A", other)
            reply = send("ja", other)
            self.assertIn("**Entscheidung:** Who runs the restart test?", reply)
            self.assertIn("Grundlage (D1):", reply)
            self.assertIn("Kein Beleg außer dem Moderator selbst", reply)
            self.assertEqual(room(other)["jobs"][-1]["native"]["provider"], "claude")
            self.assertEqual(self.ok("forseti", room(other)["id"], "--answer", "stop")["move"], "stop")
            self.assertIn("kein Entscheidungsschritt offen", send("!glad step ok", other))

            # An unusable reply stays readable and can be asked again on request only.
            odd = wire.post("!glad chat Compare two queues")
            send("Which one survives a restart?", odd)
            reply = send("!glad step start A unusable-case", odd)
            self.assertIn("**Nicht auswertbar:**", reply)
            self.assertIn("I would simply test first.", reply)
            count, used = len(room(odd)["jobs"]), started()
            self.assertIn("passt nicht zum offenen Schritt", send("!glad step 1", odd))
            self.assertEqual((len(room(odd)["jobs"]), started()), (count, used))
            send("!glad step again", odd)
            self.assertEqual((len(room(odd)["jobs"]), started()), (count + 1, used + 1))


def load_tests(loader, tests, pattern):
    # Only this file's tests: the inherited pilot suite runs from tests/pilot.py.
    names = [name for name in vars(Choices) if name.startswith("test_")]
    return unittest.TestSuite(Choices(name) for name in names)


if __name__ == "__main__":
    unittest.main()
