"""Continue from a decision over the simulated wire: the real local engine,
the offline stand-in clients and a temporary home. No network."""
from pathlib import Path
import contextlib
import importlib
import os
import shutil
import subprocess as sp
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
check = importlib.import_module("check")
from bridge import Blocked, engine

check.load("de")

Bridge = check.Bridge

PAIR = ["claude:fixture:low", "codex:fixture:low"]
ROOT = Path(__file__).resolve().parents[2]
os.environ.setdefault("GLADSHEIM_BIN", str(Path(os.getenv("CARGO_TARGET_DIR", ROOT/"target")).resolve()/"debug"/"gladsheim"))


class Test(unittest.TestCase):
    def continuation(self):
        import successor
        from bridge import signature
        wire = check.Wire()
        root = wire.post("Decision")
        room = dict(id="child", phase="open", jobs=[dict(job=s, seat=s, state="reserved") for s in "ab"])
        self.jobs = room["jobs"]
        def local(*args):
            if "--approve" in args:
                self.assertEqual(args[args.index("--approve")+1], "original")
                return dict(room=dict(room,launch=dict(pair=PAIR,source="home")), fresh=False)
            return dict(code="original",items=[])
        b = Bridge(wire, dict(profiles=PAIR,desktop=False), ":memory:", local)
        self.addCleanup(b.db.close)
        view = dict(phase="decided", record=dict(basis=dict(via="mattermost")),
                    participants=[dict(label="A"),dict(label="B")],mattermost=b.scope)
        def handle(text="yes"):
            msg = wire.post(text, root)
            wire.posts[msg]["create_at"] = check.now()+10
            successor.command(b, wire.get(msg), root, msg, "room", view, dict(pair=PAIR,turns=4,hours=1),
                              text, lambda body: b.send(root, "notice-"+msg, body), signature)
            return wire.out[-1][1]
        handle("Continue?")
        return b, wire, handle

    def test_lost_confirmation(self):
        b, wire, confirm = self.continuation()
        with patch.object(b, "call", side_effect=Blocked("Lost response")):
            reply = confirm()
        self.assertIn("!glad weiter ja", reply)
        self.assertEqual(b.one("SELECT code FROM continuations"), "original")
        # Meanwhile a answered and asked b something.
        self.jobs.append(dict(job="question", seat="b", state="reserved", asked_by="a"))
        confirm()
        self.assertEqual(b.one("SELECT jobs FROM pending"), '["a", "b"]')

    def test_an_outage_keeps_the_confirmation(self):
        for step in ("preview", "question"):
            with self.subTest(step=step):
                b, wire, confirm = self.continuation()
                original, broken = wire.get, Blocked("Mattermost HTTP 503")
                def get(key):
                    if key in wire.cards:
                        raise broken
                    return original(key)
                with (patch.object(wire, "get", side_effect=get) if step == "preview"
                      else patch.object(b, "checked", side_effect=broken)):
                    with contextlib.suppress(Blocked):
                        confirm()
                self.assertEqual(b.one("SELECT code FROM continuations"), "original")
                confirm()
                self.assertTrue(b.one("SELECT 1 FROM pending"))

    def test_follow_up_thread_failure(self):
        for method, status, again in (("permalink", 502, True), ("post_thread", 502, False), ("post_thread", 429, True)):
            with self.subTest(method=method, status=status):
                b, wire, confirm = self.continuation()
                with patch.object(wire, method, side_effect=Blocked(f"Mattermost HTTP {status}")):
                    self.assertIn("Folgegespräch", confirm())
                confirm()
                self.assertEqual(bool(b.one("SELECT 1 FROM pending")), again)

    def test_confirmation_requires_posted_preview(self):
        import successor
        from bridge import signature
        wire = check.Wire()
        root = wire.post("Decision")
        def local(*args):
            self.assertNotIn("--approve", args)
            return dict(code="private", items=[])
        b = Bridge(wire, dict(profiles=PAIR, desktop=False), ":memory:", local)
        self.addCleanup(b.db.close)
        view = dict(phase="decided", record=dict(basis=dict(via="mattermost")),
                    participants=[dict(label="A"), dict(label="B")], mattermost=b.scope)
        choice = dict(pair=PAIR, turns=4, hours=1)
        def handle(msg):
            p = wire.get(msg)
            successor.command(b, p, root, msg, "room", view, choice, p["message"],
                              lambda body: b.send(root, "notice-"+msg, body), signature)
        handle(wire.post("First?", root))
        replacement = wire.post("Replacement?", root)
        yes = wire.post("yes", root)
        handle(replacement)
        handle(yes)
        self.assertIn("nicht mehr gültig", wire.out[-1][1])
        msg = wire.post("Another?", root)
        handle(msg)
        card = wire.cards["notice-"+msg]
        card["message"] = "Changed"
        yes = wire.post("yes", root)
        wire.posts[yes]["create_at"] = card["create_at"] + 1
        handle(yes)
        self.assertIn("nicht mehr gültig", wire.out[-1][1])
        with patch.object(wire, "reply", side_effect=Blocked("No receipt")):
            self.assertRaises(Blocked, handle, wire.post("Lost?", root))
        self.assertFalse(b.one("SELECT count(*) FROM continuations"))

    def test_links_find_a_review_inside_a_thread(self):
        import successor
        from bridge import signature
        wire = check.Wire()
        root, child = wire.post("Topic"), wire.post("Follow-up")
        b = Bridge(wire, dict(profiles=PAIR, desktop=False), ":memory:",
                   lambda *args: dict(origin=dict(id="review"), successors=[]))
        self.addCleanup(b.db.close)
        b.bind(root, "topic", signature(wire.get(root)), False)
        b.bind(root, "review", "", True)
        b.bind(child, "child", signature(wire.get(child)), False)
        said = []
        successor.links(b, child, "child", {}, said.append)
        self.assertEqual(said, ["Ausgang (Beschluss): " + wire.permalink(root)])
        # `!glad back` leaves the review. Its first thread stays known.
        b.db.execute("INSERT INTO desktop_origins VALUES('review',?,'')", (root,))
        b.db.execute("DELETE FROM review_threads")
        successor.links(b, child, "child", {}, said.append)
        self.assertEqual(said[1:], said[:1])

    def test_continue_from_a_decision(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ("claude", "codex"):
                script = root/name
                shutil.copyfile(Path(__file__).resolve().parents[2]/"tests/fixtures/harness.py", script)
                script.chmod(0o700)
            with patch.dict(os.environ, GLADSHEIM_HOME=str(root/"home"), GLADSHEIM_WORK=tmp,
                            CODEX_HOME=check.login(root),CALL_LOG=str(root/"calls"), PATH=tmp+os.pathsep+os.environ["PATH"]):
                with sp.Popen([os.environ.get("GLADSHEIM_BIN", "gladsheim"), "engine", "--enable-native"], cwd=tmp) as proc:
                    try:
                        for _ in range(100):
                            try:
                                engine("list")
                                break
                            except Blocked:
                                time.sleep(.05)
                        self.flow(root/"state")
                    finally:
                        proc.terminate()

    def flow(self, db):
        wire = check.Wire()
        config = {"profiles": PAIR}
        b = Bridge(wire, config, db)

        def finish():
            for _ in range(140):
                b.tick()
                if not b.one("SELECT count(*) FROM pending"):
                    return
                time.sleep(.1)
            self.fail("Round stalled")

        def said(thread):
            return [text for target, text in wire.out if target == thread]

        def send(text, thread):
            wire.post(text, thread)
            b.tick()
            return said(thread)[-1]

        first = wire.post("!glad chat Which queue?")
        finish()
        room = b.one("SELECT room FROM rooms WHERE root=?", first)
        self.assertIn("nach einem Beschluss", send("!glad weiter Too early?", first))
        send("!glad decide Keep one queue | Restart test passed | Mirroring unmeasured", first)
        before = engine("show", room)
        self.assertEqual(before["phase"], "decided")
        self.assertIn("!glad weiter Frage", send("!glad help", first))
        self.assertIn("Keine verknüpften Gespräche", send("!glad weiter", first))

        # Preview: the decision is prefilled, recipients and limit are named, nothing starts.
        shown = send("!glad weiter Still one queue with mirroring?", first)
        for expected in ("Vorschau", "noch nichts gestartet", "Still one queue with mirroring?",
                         "Beschluss: Keep one queue", "Beleg: Restart test passed",
                         "Offener Einwand: Mirroring unmeasured", "claude:fixture:low", "codex:fixture:low",
                         "Antworten", "`!glad weiter ja`", "`!glad weiter nein`"):
            self.assertIn(expected, shown)
        code = b.one("SELECT code FROM continuations WHERE root=?", first)
        self.assertTrue(code)
        self.assertEqual(len(engine("list")), 1)

        # Cancel is effective: the withdrawn approval opens nothing later.
        self.assertIn("Abgebrochen", send("!glad weiter nein", first))
        self.assertIn("Keine offene Vorschau", send("!glad weiter ja", first))
        with self.assertRaises(Blocked):
            engine("continue", room, "Still one queue with mirroring?", "--recorded", "--approve", code)
        self.assertEqual(len(engine("list")), 1)

        # Approval cannot survive an edit or deletion of the change request.
        for change in (dict(message="!glad weiter Other?", edit_at=1), dict(delete_at=1)):
            send("!glad weiter Change of plan?", first)
            source = b.one("SELECT source FROM continuations WHERE root=?", first)
            wire.posts[source].update(change)
            self.assertIn("nicht mehr gültig", send("!glad weiter ja", first))
            self.assertEqual(len(engine("list")), 1)
            self.assertFalse(b.one("SELECT count(*) FROM continuations"))

        # Preview again, restart the bridge, then confirm.
        send("!glad weiter Still one queue with mirroring?", first)
        saved = b.db.execute("SELECT * FROM continuations WHERE root=?", (first,)).fetchone()
        code = saved[3]
        b.db.close()
        b = Bridge(wire, config, db)
        time.sleep(.002)
        linked = send("!glad weiter ja", first)
        rooms = engine("list")
        self.assertEqual(len(rooms), 2)
        new = next(r["id"] for r in rooms if r["id"] != room)
        child = b.one("SELECT root FROM rooms WHERE room=?", new)
        header = wire.posts[child]
        self.assertEqual(header["user_id"], wire.bot)
        self.assertFalse(header["root_id"])
        self.assertIn(wire.permalink(first), header["message"])
        self.assertIn("Still one queue with mirroring?", header["message"])
        self.assertIn("Folgegespräch eröffnet: " + wire.permalink(child), linked)
        self.assertIn("bleibt unverändert", linked)
        finish()
        self.assertTrue(any("Claude fixture" in text for text in said(child)))
        self.assertTrue(any("Codex fixture" in text for text in said(child)))
        self.assertEqual(engine("show", room), before)
        self.assertIn("läuft weiter", send("!glad weiter nein", first))
        view = engine("show", new)
        self.assertEqual(view["question"], "Still one queue with mirroring?")
        self.assertEqual(view.get("mattermost"), before.get("mattermost"), "same private channel as the decision")

        # The approval code never appears in the channel.
        for text in [text for _, text in wire.out] + [p["message"] for p in wire.posts.values()]:
            self.assertNotIn(code, text)

        # The same post delivered again, and a retry after a lost acknowledgement.
        answers = len(wire.out)
        confirmation = max(k for k, p in wire.posts.items() if p["message"] == "!glad weiter ja")
        b.incoming(wire.posts[confirmation])
        self.assertEqual(len(wire.out), answers)
        b.db.execute("INSERT INTO continuations VALUES(?,?,?,?,?,?,?,?)", saved)
        runs = len(Path(os.environ["CALL_LOG"]).read_text().splitlines())
        again = send("!glad weiter ja", first)
        self.assertIn("bereits eröffnet", again)
        self.assertIn(wire.permalink(child), again)
        time.sleep(.5)
        self.assertEqual(len(engine("list")), 2)
        self.assertEqual(len(Path(os.environ["CALL_LOG"]).read_text().splitlines()), runs)
        self.assertEqual(sum(1 for p in wire.posts.values() if p["user_id"] == wire.bot), 1)

        # The new thread is a normal conversation of this channel.
        wire.post("!glad next And with two regions?", child)
        finish()
        self.assertEqual(len(engine("show", new)["jobs"]), 4)
        self.assertEqual(sum("Claude fixture" in text for text in said(child)), 2, "each answer once")
        self.assertEqual(len(engine("list")), 2)

        # Both directions, also after a restart.
        b.db.close()
        b = Bridge(wire, config, db)
        self.assertIn("Ausgang (Beschluss): " + wire.permalink(first), send("!glad weiter", child))
        self.assertIn("Folgegespräch: " + wire.permalink(child), send("!glad weiter", first))
        self.assertIn("nach einem Beschluss", send("!glad weiter One more?", child))

        # A decision recorded at the desk is not shown or continued from the channel.
        second = wire.post("!glad chat Which region?")
        finish()
        local = b.one("SELECT room FROM rooms WHERE root=?", second)
        engine("decide", local, "--", "LOCAL_DECISION", "LOCAL_REASON")
        refusal = send("!glad weiter And now?", second)
        self.assertIn("am Rechner erfasst", refusal)
        self.assertNotIn("LOCAL_", "".join(text for _, text in wire.out))
        self.assertFalse(b.one("SELECT count(*) FROM continuations"))

        # The channel cannot pass engine switches through its text.
        send("!glad weiter --release-local --channel-origin x Frage", first)
        injected = said(first)[-1]
        self.assertIn("Frage\n--release-local --channel-origin x Frage", injected)
        send("!glad weiter nein", first)

        # A missing parent post: nothing opens, nothing starts.
        send("!glad weiter Once more?", first)
        wire.posts[first]["delete_at"] = 1
        wire.post("!glad weiter ja", first)
        b.tick()
        self.assertEqual(len(engine("list")), 3)
        b.db.close()


if __name__ == "__main__":
    unittest.main()
