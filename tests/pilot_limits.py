"""Provider limits in isolated native processes. No accounts or external calls."""
from contextlib import closing
import json
import os
import sqlite3
import subprocess
import sys
import time
from unittest.mock import patch
import unittest

import pilot

sys.path.insert(0, str(pilot.ROOT / "integrations/mattermost"))
from check import Bridge, Wire
from transport import Blocked


@unittest.skipUnless(os.name == "posix", "uses stand-in clients")
class Limits(pilot.Pilot):
    def setUp(self):
        super().setUp()
        self.calls = self.launch_fixture_pair()
        self.env.update(GLADSHEIM_ROOM_EXIT="detach", GLADSHEIM_BIN=str(pilot.BIN))

    def finished(self, room):
        for _ in range(160):
            view = self.ok("show", room)
            if all(j["state"] in ("done", "uncertain") or j.get("not_sent") for j in view["jobs"]):
                for secret in ("private-account", "private-provider-text", "private-balance",
                               "overageDisabledReason", "out_of_credits"):
                    self.assertNotIn(secret, json.dumps(view))
                return view
            time.sleep(.05)
        self.fail("jobs did not settle")

    def single(self, marker, provider="claude"):
        view = self.ok("chat", "clean-review-case " + marker, "--member", "Reviewer",
                       "--budget", "2")
        self.ok("run", view["jobs"][0]["job"], provider, "--model", "fixture", "--effort", "low")
        self.room = view["id"]
        final = self.finished(self.room)
        unsent = marker in ("expired-login-test", "claude-api-retry then-login")
        self.assertEqual(final["remaining"], 2 if unsent else 1)
        return final

    def future_reset(self, room):
        with closing(sqlite3.connect(self.home / "state.sqlite3")) as db, db:
            db.execute("UPDATE provider_limits SET resets_at=unixepoch()+120 WHERE review=?", (room,))

    def test_resume_at_reset(self):
        room = self.single("claude-window-block")["id"]
        self.future_reset(room)
        self.ok("resume", room, "--at-reset")
        armed = self.ok("show", room)["continuation"]
        self.assertEqual(armed["model"], "fixture")
        self.assertEqual(len(self.calls.read_text().splitlines()), 1)
        self.ok("resume", room, "--cancel")
        self.assertIsNone(self.ok("show", room).get("continuation"))

    def due(self, room):
        with closing(sqlite3.connect(self.home / "state.sqlite3")) as db, db:
            changed = db.execute("UPDATE continuations SET due=unixepoch()-1 WHERE review=?", (room,))
            self.assertEqual(changed.rowcount, 1)

    def test_reset_after_restart_continues_approved_round(self):
        view = self.ok("chat", "clean-review-case claude-window-block reset-round", "--budget", "3")
        room = view["id"]
        a, b = view["jobs"]
        self.ok("run-round", a["job"], b["job"], "claude:fixture:low", "codex:fixture:low")
        for _ in range(100):
            if self.ok("show", room)["jobs"][0]["state"] == "done":
                break
            time.sleep(.05)
        self.future_reset(room)
        armed = self.ok("resume", room, "--at-reset")["continuation"]
        self.assertEqual(armed["profile"], "claude:fixture:low")
        self.assertEqual(armed["seat"], "a")
        with closing(sqlite3.connect(self.home / "state.sqlite3")) as db, db:
            self.assertEqual(db.execute("SELECT due-resets_at FROM continuations JOIN provider_limits USING(review)").fetchone(), (60,))
        self.kill()
        (self.root / "reset").touch()
        self.due(room)
        self.launch("--enable-native")
        final = self.finished(room)
        old, other, new = final["jobs"]
        self.assertEqual((old["failure"], old["omission"]), ("usage_limit", "missing"))
        self.assertEqual((new["question"], new["seat"]), (old["question"], old["seat"]))
        self.assertEqual((new["answer"], other["answer"]), ("No findings.", "No findings."))
        self.assertEqual(final["remaining"], 0)
        self.assertNotIn("continuation", final)
        self.assertEqual(self.calls.read_text().splitlines(), [old["job"], new["job"], other["job"]])

    def test_reset_second_refusal(self):
        room = self.single("claude-window-block")["id"]
        self.future_reset(room)
        self.ok("resume", room, "--at-reset")
        self.due(room)
        for _ in range(100):
            if len(self.calls.read_text().splitlines()) == 2:
                break
            time.sleep(.05)
        view = self.finished(room)
        self.assertEqual([j["failure"] for j in view["jobs"]], ["usage_limit"] * 2)
        self.assertNotIn("continuation", view)
        self.assertEqual(view["remaining"], 0)

    def test_reset_failed_start(self):
        room = self.single("claude-window-block")["id"]
        self.future_reset(room)
        self.ok("resume", room, "--at-reset")
        self.kill()
        self.work.rename(self.root / "unavailable")
        self.due(room)
        self.launch("--enable-native")
        view = self.ok("show", room)
        self.assertIn("Could not start", view["continuation_reason"])
        self.assertNotIn("continuation", view)
        self.assertEqual(view["remaining"], 1)
        self.assertEqual(len(self.calls.read_text().splitlines()), 1)

    def test_pause_cancels_reset(self):
        room = self.single("claude-window-block")["id"]
        self.future_reset(room)
        self.ok("resume", room, "--at-reset")
        self.assertIn("paused", self.ok("pause", room)["continuation_reason"])
        self.ok("resume", room)
        self.assertNotIn("continuation", self.ok("show", room))

    def test_reset_in_terminal(self):
        room = self.single("claude-window-block")["id"]
        self.future_reset(room)
        ui, step, master = self.open_room()
        step(b"request refused", b"U")
        step((b"Scheduled", b"claude:fixture:low", b"one more turn"), b"U")
        step(b"Cancelled by owner", b"q")
        pilot.wait_terminal(ui, master)
        self.assertNotIn("continuation", self.ok("show", room))

    def test_assignment_reset_checks_budget(self):
        args = self.implementation("claude-window-block", budget=2)
        self.ok(*args, "approve", self.stamp)
        self.wait_work("held")
        self.future_reset(self.work_id)
        self.assertIn("budget", self.exec(*args, "resume", "--at-reset").stderr)
        self.assertNotIn("continuation", self.ok(*args, "status"))

    def test_assignment_refused_by_the_provider_is_held(self):
        args = self.implementation("codex-refusal", budget=3)
        self.ok(*args, "approve", self.stamp)
        message = self.wait_work("held")["message"]
        self.assertIn("without an answer: This content was flagged", message)
        self.assertNotIn("Ab7k", message)

    def test_assignment_permission_removed(self):
        args = self.implementation("claude-window-block", budget=3)
        self.ok(*args, "approve", self.stamp)
        self.wait_work("held")
        self.future_reset(self.work_id)
        self.ok(*args, "resume", "--at-reset")
        self.kill()
        self.policy.unlink()
        self.due(self.work_id)
        self.launch("--enable-native")
        view = self.ok("show", self.work_id)
        self.assertNotIn("continuation", view)
        self.assertIn("permission changed", view["continuation_reason"])
        self.assertEqual(self.wait_work("held")["started"], 2)

    def test_assignment_reset_with_a_masked_criterion(self):
        args = self.implementation("claude-window-block password=hunter2secret", budget=3)
        self.ok(*args, "approve", self.stamp)
        self.wait_work("held")
        self.assertNotIn("hunter2secret", json.dumps(self.ok(*args, "status")["plan"]))
        self.future_reset(self.work_id)
        self.assertEqual(self.ok(*args, "resume", "--at-reset")["continuation"]["step"], 2)

    def test_quarantine_keeps_checkout_until_reset(self):
        args = self.implementation("claude-window-block", budget=3)
        self.ok(*args, "approve", self.stamp)
        checkout = self.wait_work("held")["checkout"]
        self.future_reset(self.work_id)
        self.ok(*args, "resume", "--at-reset")
        self.kill()
        job = next(c["job"] for c in self.ok("rescue", "list")["checkouts"] if c["path"] == checkout)
        move = self.quarantine_args(job)
        self.assertIn("unfinished assignment", self.exec(*move).stderr)

    def test_assignment_login_refused_by_provider(self):
        args = self.implementation("expired-login-test")
        self.ok(*args, "approve", self.stamp)
        message = self.wait_work("held")["message"]
        self.assertIn("No prompt was sent", message)
        self.assertIn("claude auth login", message)

    def test_assignment_reset(self):
        args = self.implementation("claude-window-block", budget=3)
        self.ok(*args, "approve", self.stamp)
        self.wait_work("held")
        self.future_reset(self.work_id)
        info = self.ok(*args, "resume", "--at-reset")["continuation"]
        self.assertEqual((info["step"], info["profile"]), (2, "claude:fixture:low"))
        self.assertEqual(self.ok("show", self.work_id)["continuation"], info)
        (self.root / "reset").touch()
        self.due(self.work_id)
        for _ in range(100):
            if self.ok(*args, "status")["state"] != "held":
                break
            time.sleep(.05)
        self.assertEqual(self.wait_work("complete")["started"], 3)
        self.assertNotIn("continuation", self.ok(*args, "status"))

    def test_assignment_reset_after_half_an_edit(self):
        args = self.implementation("codex-window-block", budget=3)
        self.ok(*args, "approve", self.stamp)
        self.assertEqual(self.wait_work("held")["started"], 1)
        self.future_reset(self.work_id)
        self.ok(*args, "resume", "--at-reset")
        (self.root / "reset").touch()
        self.due(self.work_id)
        for _ in range(100):
            if self.ok(*args, "status")["state"] != "held":
                break
            time.sleep(.05)
        self.assertEqual(self.wait_work("complete")["started"], 3)
        self.assertEqual([f["path"] for f in self.ok(*args, "status")["diff"]["files"]], ["example"])

    def test_reset_requires_native_and_known_time(self):
        room = self.single("claude-window-week")["id"]
        self.assertIn("No reset time", self.exec("resume", room, "--at-reset").stderr)
        self.future_reset(room)
        self.ok("resume", room, "--at-reset")
        self.kill()
        self.due(room)
        self.launch()
        self.assertEqual(len(self.ok("show", room)["jobs"]), 1)
        self.ok("resume", room, "--cancel")
        self.assertIn("Native execution disabled", self.exec("resume", room, "--at-reset").stderr)
        self.assertEqual(len(self.calls.read_text().splitlines()), 1)

    def test_restore_clears_reset(self):
        room = self.single("claude-window-block")["id"]
        self.future_reset(room)
        self.ok("resume", room, "--at-reset")
        self.kill()
        archive = self.ok("backup", self.root)
        home = self.ok("restore-home", archive["directory"], archive["sha256"], self.root)["home"]
        self.env["GLADSHEIM_HOME"] = home
        self.launch("--enable-native")
        self.assertNotIn("continuation", self.ok("show", room))
        self.assertEqual(len(self.calls.read_text().splitlines()), 1)

    def test_claude_api_retries_keep_the_turn_running(self):
        job = self.single("claude-api-retry")["jobs"][0]
        self.assertEqual(job["state"], "done")
        self.assertEqual(job["answer"], "No findings.")
        self.assertEqual(len(self.calls.read_text().splitlines()), 1)

    def test_notice_keeps_answer_and_survives_restart(self):
        first = self.single("claude-window-warn")
        self.kill()
        self.launch("--enable-native")
        job = self.ok("show", first["id"])["jobs"][0]
        self.assertEqual(job["answer"], "No findings.")
        self.assertEqual(job["limits"], [dict(provider="claude", window="five_hour",
                         status="warning", resets_at=1797772200, reset_utc="2026-12-20 13:10 UTC")])
        self.assertEqual(len(self.calls.read_text().splitlines()), 1)

    def test_no_invented_resets_or_text_matching(self):
        for marker, provider, kind in (("claude-window-week", "claude", "seven_day"),
                                       ("codex-unknown-limit", "codex", "usage")):
            job = self.single(marker, provider)["jobs"][0]
            self.assertEqual((job["state"], job["omission"]), ("done", "missing"))
            self.assertEqual(job["limits"], [dict(provider=provider, window=kind,
                             status="rejected", resets_at=None, reset_utc=None)])
        for marker in ("rate_limit five_hour 100% limit reached", "expired-login-test"):
            job = self.single(marker)["jobs"][0]
            self.assertNotIn("limits", job)
            if marker == "expired-login-test":
                self.assertEqual(job["state"], "ready")
                self.assertTrue(job["login_required"])
                self.assertEqual(job["not_sent"], dict(provider="claude", host=os.uname().nodename))
        self.assertEqual(len(self.calls.read_text().splitlines()), 4)

    def test_a_series_ends_when_the_client_cannot_start(self):
        self.single("hello")
        cmd = ["rounds", self.room, "--ask", "expired-login-test",
               "--participant", "claude:fixture:low"]
        result = self.exec(*cmd, "--approve", self.ok(*cmd)["approve"])
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Not sent · claude", result.stderr)
        self.assertEqual(len(self.ok("show", self.room)["jobs"]), 2)

    def test_login_expires_during_the_work(self):
        # The model already read files: the prompt was sent and the turn stays booked.
        job = self.single("login-expires-midway")["jobs"][0]
        self.assertEqual((job["state"], job["omission"]), ("done", "missing"))
        self.assertTrue(job["login_required"])
        self.assertNotIn("not_sent", job)
        self.assertNotIn("sensitive provider text", json.dumps(job))
        self.assertEqual(len(self.calls.read_text().splitlines()), 1)

        result = self.exec("wait", self.room, "--seconds", "5")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("No answer received", result.stderr)

    def test_retry_notice_is_no_work_of_the_model(self):
        job = self.single("claude-api-retry then-login")["jobs"][0]
        self.assertEqual(job["state"], "ready")
        self.assertEqual(job["not_sent"]["provider"], "claude")

    def test_concurrent_windows_and_refusal(self):
        room = self.ok("new", "clean-review-case claude-window-warn codex-window-block")["id"]
        budget = self.ok("show", room)["remaining"]
        self.ok("pair", room, "--a", "claude:fixture:low", "--b", "codex:fixture:low")
        final = self.finished(room)
        a, b = final["jobs"]
        self.assertEqual((a["state"], b["state"], b["omission"]), ("done", "done", "missing"))
        self.assertEqual(final["remaining"], budget - 2)
        self.assertFalse(final["paused"])
        self.assertEqual(a["limits"][0]["status"], "warning")
        self.assertEqual(b["limits"][0]["window"], "seven_day")
        self.assertEqual(b["limits"][0]["status"], "exhausted")
        self.assertEqual(b["limits"][1]["status"], "rejected")
        self.assertIsNone(b["limits"][1]["resets_at"])
        self.assertEqual(len(self.calls.read_text().splitlines()), 2)

    def test_provider_failure_on_review_step(self):
        args = self.implementation("claude-window-block")
        self.ok(*args, "approve", self.stamp)
        result = self.wait_work("held", "uncertain")
        self.assertEqual(result["started"], 2)
        order = self.ok(*args, "status")
        self.assertEqual(len(order["limits"]), 1)
        notice = order["limits"][0]
        self.assertEqual((notice["provider"], notice["window"], notice["status"]),
                         ("claude", "five_hour", "rejected"))
        self.assertIn("review", notice["role"])
        self.assertNotIn("private-provider-text", json.dumps(order))
        self.assertFalse(any("limits" in j for j in self.ok("show", self.work_id)["jobs"]))

    def test_notice_write_failure_does_not_discard_answer(self):
        with closing(sqlite3.connect(self.home / "state.sqlite3")) as db, db:
            db.execute("CREATE TRIGGER reject_notice BEFORE INSERT ON provider_limits "
                       "BEGIN SELECT RAISE(FAIL, 'no notice'); END")
        for marker, provider in (("claude-window-warn", "claude"), ("codex-window-full", "codex")):
            job = self.single(marker, provider)["jobs"][0]
            self.assertEqual(job["answer"], "No findings.")
            self.assertNotIn("limits", job)
        job = self.single("claude-window-block")["jobs"][0]
        self.assertEqual((job["state"], job["omission"], job["failure"]), ("done", "missing", "usage_limit"))
        self.assertEqual(len(self.calls.read_text().splitlines()), 3)

    def test_provider_notice(self):
        for kind in ("failed", "error-event", "normal-end", "error-item"):
            room = self.single("codex-refusal " + kind, "codex")
            job = room["jobs"][0]
            self.assertEqual((job["state"], job["omission"]), ("done", "missing"))
            self.assertFalse(room["paused"])
            self.assertIsNone(job.get("answer"))
            self.assertNotIn("Ab7k"*9, str(room))
            self.assertIn("[removed]", job["provider_message"])
            self.assertLessEqual(len(job["provider_message"]), 400)
            output = self.exec("wait",room["id"],"--seconds","1")
            self.assertIn("Provider: This content was flagged",output.stderr)
        self.assertEqual(len(self.calls.read_text().splitlines()), 4)
        counts, = self.ok("tally")["rows"]
        self.assertEqual((counts["turns"], counts["unanswered"]), (0, 4))
        ui, step, master = self.open_room()
        step((b"No answer received", b"Provider: This content was flagged"), b"q")
        pilot.wait_terminal(ui, master)
        self.kill()
        archive = self.ok("backup", self.root)
        home = self.ok("restore-home", archive["directory"], archive["sha256"], self.root)["home"]
        self.env["GLADSHEIM_HOME"] = home
        self.launch()
        restored = self.ok("show", room["id"])["jobs"][0]
        self.assertEqual(restored["provider_message"], job["provider_message"])
        self.assertIsNone(restored.get("answer"))

    def test_answer_that_quotes_a_provider_notice(self):
        job = self.single("codex-refusal explained", "codex")["jobs"][0]
        self.assertIn("This notice comes from the provider.", job["answer"])
        self.assertNotIn("provider_message", job)

    def test_client_failed_before_send(self):
        room = self.ok("chat", "clean-review-case", "--member", "Reviewer", "--budget", "2")
        job = room["jobs"][0]["job"]
        mode = self.root / "sandbox-mode"
        mode.write_text("wrong-profile")
        self.ok("run", job, "codex", "--model", "fixture", "--effort", "low")
        final = self.finished(room["id"])
        turn = final["jobs"][0]
        self.assertEqual((turn["state"], final["remaining"], final["paused"]), ("ready", 2, False))
        self.assertEqual(turn["failure"], "sandbox")
        self.assertEqual(turn["not_sent"], dict(provider="codex", host=os.uname().nodename))
        self.assertFalse(self.calls.exists())
        mode.unlink()
        self.ok("run", job, "codex", "--model", "fixture", "--effort", "low")
        self.assertEqual(self.finished(room["id"])["jobs"][0]["answer"], "No findings.")
        self.assertEqual(self.calls.read_text().splitlines(), [job])

    def test_refused_at_start(self):
        room = self.ok("chat", "clean-review-case reject-at-start", "--budget", "3")
        a, b = room["jobs"]
        self.ok("run-round", a["job"], b["job"], "codex:fixture:low", "claude:fixture:low")
        final = self.finished(room["id"])
        self.assertEqual(final["remaining"], 1)
        self.assertEqual(final["jobs"][0]["provider_message"], "Request refused")
        self.assertEqual(final["jobs"][1]["answer"], "No findings.")
        self.assertEqual(len(self.calls.read_text().splitlines()), 2)

    def test_other_seat_continues(self):
        room = self.ok("chat", "clean-review-case codex-refusal", "--budget", "3")
        a,b = room["jobs"]
        self.ok("run-round", a["job"], b["job"], "codex:fixture:low", "claude:fixture:low")
        final = self.finished(room["id"])
        self.assertEqual(final["remaining"], 1)
        self.assertEqual(final["jobs"][0]["omission"], "missing")
        self.assertEqual(final["jobs"][1]["answer"], "No findings.")
        self.assertEqual(len(self.calls.read_text().splitlines()), 2)

    def test_wait_and_terminal(self):
        warned = self.single("claude-window-warn")
        room = warned["id"]
        self.assertEqual(self.ok("wait", room, "--seconds", "1")["limits"][0]["seat"], "a")
        p = subprocess.run([pilot.BIN, "wait", room, "--seconds", "1"],
                           capture_output=True, text=True, env=self.env, timeout=5)
        self.assertEqual(p.returncode, 0)
        self.assertIn("Claude · 5-hour limit · warning", p.stderr)
        ui, step, master = self.open_room()
        step((b"5-hour limit", b"warning", b"No findings."), b"q")
        pilot.wait_terminal(ui, master)
        refused = self.single("claude-window-block")
        p = self.exec("wait", refused["id"], "--seconds", "1")
        self.assertNotEqual(p.returncode, 0)
        self.assertEqual(json.loads(p.stdout)["limits"][0]["status"], "rejected")
        self.assertIn("5-hour limit · request refused", p.stderr)
        ui, step, master = self.open_room()
        data = step((b"5-hour limit", b"request refused", b"13:10 UTC", b"No automatic retry"), b"q")
        self.assertNotIn(b"No verified reply", data)
        pilot.wait_terminal(ui, master)
        self.assertEqual(len(self.calls.read_text().splitlines()), 2)

    def test_private_thread_outcomes(self):
        wire = Wire()
        config = dict(profiles=["codex:fixture:low", "claude:fixture:low"],
                      conversation=True, url="https://chat.invalid", channel=wire.channel)
        with patch.dict(os.environ, self.env):
            bridge = Bridge(wire, config, self.root / "wire.db")
            self.addCleanup(bridge.db.close)

            def post(text, root=""):
                start = len(wire.out)
                key = wire.post(text, root)
                for _ in range(160):
                    bridge.tick()
                    if not bridge.one("SELECT count(*) FROM pending"):
                        break
                    time.sleep(.05)
                self.assertFalse(bridge.one("SELECT count(*) FROM pending"))
                return key, "\n".join(b for _, b in wire.out[start:])

            root, body = post("!glad chat clean-review-case codex-refusal")
            self.assertIn("Anbieter: This content was flagged", body)
            self.assertIn("No findings.", body)
            self.assertIn("Anbieter: This content was flagged", post("!glad status", root)[1])
            self.assertNotIn("Ab7k"*9, str(wire.out))
            # A notice whose delivery stays uncertain does not hold back the other answer.
            reply = wire.reply
            def refuse(root, body, key):
                if key.startswith("missing-"):
                    raise Blocked("Mattermost HTTP 429")
                return reply(root, body, key)
            with patch.object(wire, "reply", refuse):
                _, body = post("!glad chat clean-review-case codex-refusal")
            self.assertIn("No findings.", body)
            self.assertNotIn("This content was flagged", body)
            root, body = post("!glad solo approval")
            self.assertIn("!glad pass A",body)
            self.assertIn("Keine Antwort erhalten",post("!glad pass A",root)[1])
            room = bridge.one("SELECT room FROM active_threads WHERE root=?",root)
            self.assertEqual(self.ok("show",room)["jobs"][0]["omission"],"missing")
            root, body = post("!glad chat clean-review-case expired-login-test")
            self.assertIn("claude", body)
            self.assertIn(os.uname().nodename, body)
            self.assertIn("anmelden",body)
            self.assertNotIn("sensitive provider text", str(wire.out))

    def test_private_thread_limits(self):
        wire = Wire()
        config = dict(profiles=["claude:fixture:low", "codex:fixture:low"],
                      conversation=True, url="https://chat.invalid", channel=wire.channel)
        with patch.dict(os.environ, self.env):
            bridge = Bridge(wire, config, self.root / "wire.db")
            self.addCleanup(bridge.db.close)

            def post(text, root=""):
                start = len(wire.out)
                key = wire.post(text, root)
                for _ in range(160):
                    bridge.tick()
                    if not bridge.one("SELECT count(*) FROM pending WHERE stage!='asked'"):
                        break
                    time.sleep(.05)
                self.assertFalse(bridge.one("SELECT count(*) FROM pending WHERE stage!='asked'"))
                return key, "\n".join(b for _, b in wire.out[start:])

            root, body = post("!glad chat clean-review-case claude-window-warn")
            self.assertIn("Claude · 5-Stunden-Limit · Vorwarnung", body)
            self.assertIn("No findings.", body)
            self.assertNotIn("abgelehnt", body)
            self.assertIn("13:10 UTC", post("!glad status", root)[1])
            root, body = post("!glad chat clean-review-case claude-window-week")
            self.assertIn("Claude · Wochenlimit · Anfrage abgelehnt", body)
            self.assertIn("Reset unbekannt", body)
            self.assertIn("Kein automatischer Neustart", body)
            self.assertIn("Wochenlimit", post("!glad status", root)[1])
            self.assertNotIn("private-", str(wire.out))
            self.assertEqual(len(self.calls.read_text().splitlines()), 3)
            with patch.object(wire, "progress", side_effect=OSError):
                root, fallback = post("!glad chat clean-review-case claude-window-overage")
                self.assertIn("Wochenlimit inkl. Zusatznutzung", post("!glad status", root)[1])
                _, blind = post("!glad review clean-review-case claude-window-warn")
                self.assertIn("Claude · 5-Stunden-Limit · Vorwarnung", blind)
                self.assertIn("!glad reveal", blind)
                self.assertNotIn("No findings.", blind)
            self.assertIn("5-Stunden-Limit · ausgeschöpft", fallback)
            self.assertIn("Wochenlimit inkl. Zusatznutzung · Vorwarnung", fallback)
            self.assertNotIn("abgelehnt", fallback)
            self.assertIn("No findings.", fallback)

    def test_thread_gets_the_answers_after_a_reset(self):
        wire = Wire()
        config = dict(profiles=["claude:fixture:low", "codex:fixture:low"],
                      conversation=True, url="https://chat.invalid", channel=wire.channel)
        with patch.dict(os.environ, self.env):
            bridge = Bridge(wire, config, self.root / "wire.db")
            self.addCleanup(bridge.db.close)

            def ticks(done):
                for _ in range(200):
                    bridge.tick()
                    if done():
                        return
                    time.sleep(.05)
                self.fail(wire.out[-1])

            idle = lambda: not bridge.one("SELECT count(*) FROM pending WHERE stage!='asked'")
            root = wire.post("!glad chat clean-review-case opening")
            ticks(idle)
            room = bridge.one("SELECT room FROM active_threads WHERE root=?", root)

            def limited(question):
                (self.root / "reset").unlink(missing_ok=True)
                wire.post(question, root)
                ticks(lambda: idle() and self.ok("show", room).get("current_limits"))
                self.future_reset(room)

            def answers(count):
                before = str(wire.out).count("No findings.")
                (self.root / "reset").touch()
                self.due(room)
                ticks(lambda: str(wire.out).count("No findings.") == before + count)
                self.assertFalse(bridge.one("SELECT count(*) FROM pending"))

            limited("!glad a clean-review-case claude-window-block")
            wire.post("!glad resume at reset", root)
            ticks(lambda: self.ok("show", room).get("continuation"))
            answers(1)
            wire.post("!glad order round-robin", root)
            bridge.tick()
            limited("!glad next clean-review-case codex-window-block reset-round")
            self.assertEqual(self.ok("show", room)["jobs"][-1]["seat"], "a")
            self.ok("resume", room, "--at-reset")
            answers(2)

            limited("!glad a clean-review-case claude-window-block again")
            self.ok("resume", room, "--at-reset")
            self.kill()
            self.work.rename(self.root / "unavailable")
            self.due(room)
            self.launch("--enable-native")
            ticks(lambda: "konnte nicht starten" in str(wire.out))
            self.assertTrue(idle())

    def test_a_blind_review_is_complete_after_a_reset(self):
        wire = Wire()
        config = dict(profiles=["claude:fixture:low", "codex:fixture:low"], conversation=True,
                      url="https://chat.invalid", channel=wire.channel)
        with patch.dict(os.environ, self.env):
            bridge = Bridge(wire, config, self.root / "wire.db")
            self.addCleanup(bridge.db.close)

            def ticks(done):
                for _ in range(200):
                    bridge.tick()
                    if done():
                        return
                    time.sleep(.05)
                self.fail(wire.out[-1])

            root = wire.post("!glad review clean-review-case claude-window-block")
            ticks(lambda: bridge.one("SELECT 1 FROM pending WHERE stage='asked'"))
            room = bridge.one("SELECT room FROM active_threads WHERE root=?", root)
            self.future_reset(room)
            wire.post("!glad resume at reset", root)
            ticks(lambda: self.ok("show", room).get("continuation"))
            self.assertNotIn("Bewertung abgeschlossen", str(wire.out))
            (self.root / "reset").touch()
            self.due(room)
            ticks(lambda: not bridge.one("SELECT 1 FROM pending"))
            self.assertEqual(str(wire.out).count("Bewertung abgeschlossen"), 1)
            self.assertNotIn("No findings.", str(wire.out))
            wire.post("!glad reveal", root)
            ticks(lambda: str(wire.out).count("No findings.") == 2)

    def test_overage_keeps_success_and_separate_weekly_warning(self):
        job = self.single("claude-window-overage")["jobs"][0]
        self.assertEqual(job["answer"], "No findings.")
        self.assertEqual([(n["window"], n["status"], n["resets_at"]) for n in job["limits"]],
                         [("five_hour", "exhausted", 1797772200),
                          ("seven_day_overage_included", "warning", 1798246800)])
        self.assertEqual(len(self.calls.read_text().splitlines()), 1)

    def test_exhausted_writer_and_warned_reviewer_can_finish(self):
        args = self.implementation("codex-window-full claude-window-warn")
        self.ok(*args, "approve", self.stamp)
        result = self.wait_work("complete")
        self.assertEqual(result["started"], 2)
        order = self.ok(*args, "status")
        self.assertEqual(sorted((n["provider"], n["status"]) for n in order["limits"]),
                         [("claude", "warning"), ("codex", "exhausted")])

    def test_custom_windows_have_no_invented_duration(self):
        view = self.single("codex-custom-windows", "codex")
        self.assertEqual([n["window"] for n in view["current_limits"]],
                         ["other_primary", "other_secondary"])
        p = subprocess.run([pilot.BIN, "wait", view["id"], "--seconds", "1"],
                           capture_output=True, text=True, env=self.env, timeout=5)
        self.assertEqual(p.returncode, 0)
        self.assertIn("primary limit", p.stderr)
        self.assertIn("secondary limit", p.stderr)
        self.assertNotIn("weekly", p.stderr)
        self.assertNotIn("5-hour", p.stderr)

    def test_mentions_keep_the_warning_until_the_next_owner_round(self):
        view = self.ok("chat", "clean-review-case", "--order", "together", "--budget", "8")
        room = view["id"]
        a, b = view["jobs"]
        self.ok("reply", a["job"], "@B? claude-window-warn")
        self.ok("reply", b["job"], "No findings.")
        third = self.ok("show", room)["jobs"][-1]
        self.assertEqual(third["asked_by"], "a")
        self.ok("run", third["job"], "claude", "--model", "fixture", "--effort", "low")
        final = self.finished(room)
        self.assertEqual(final["current_limits"][0]["job"], third["job"])
        self.ok("discuss", room, "new question", "--order", "together")
        newer = self.ok("show", room)
        self.assertNotIn("current_limits", newer)
        self.assertEqual(newer["jobs"][2]["limits"][0]["status"], "warning")

    def test_at_capacity_can_finish(self):
        job = self.single("codex-window-full", "codex")["jobs"][0]
        self.assertEqual(job["answer"], "No findings.")
        self.assertEqual(job["limits"][0]["status"], "exhausted")


def load_tests(loader, tests, pattern):
    return unittest.TestSuite(Limits(n) for n in vars(Limits) if n.startswith("test_"))


if __name__ == "__main__":
    unittest.main()
