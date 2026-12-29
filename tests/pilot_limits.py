"""Provider limits in isolated native processes. No accounts or external calls."""
import json
import os
import subprocess
import sys
import time
from unittest.mock import patch
import unittest

import pilot

sys.path.insert(0, str(pilot.ROOT / "integrations/mattermost"))
from check import Bridge, Wire


@unittest.skipUnless(os.name == "posix", "uses stand-in clients")
class Limits(pilot.Pilot):
    def setUp(self):
        super().setUp()
        self.calls = self.launch_fixture_pair()
        self.env.update(GLADSHEIM_ROOM_EXIT="detach", GLADSHEIM_BIN=str(pilot.BIN))

    def finished(self, room):
        for _ in range(160):
            view = self.ok("show", room)
            if all(j["state"] in ("done", "uncertain") for j in view["jobs"]):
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
        final = self.finished(view["id"])
        self.assertEqual(final["remaining"], 1)
        return final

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
            self.assertEqual(job["state"], "uncertain")
            self.assertEqual(job["limits"], [dict(provider=provider, window=kind,
                             status="rejected", resets_at=None, reset_utc=None)])
        for marker in ("rate_limit five_hour 100% limit reached", "expired-login-test"):
            job = self.single(marker)["jobs"][0]
            self.assertNotIn("limits", job)
        self.assertEqual(len(self.calls.read_text().splitlines()), 4)

    def test_concurrent_windows_and_refusal(self):
        room = self.ok("new", "clean-review-case claude-window-warn codex-window-block")["id"]
        self.ok("pair", room, "--a", "claude:fixture:low", "--b", "codex:fixture:low")
        a, b = self.finished(room)["jobs"]
        self.assertEqual((a["state"], b["state"]), ("done", "uncertain"))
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
        from contextlib import closing
        import sqlite3
        with closing(sqlite3.connect(self.home / "state.sqlite3")) as db, db:
            db.execute("CREATE TRIGGER reject_notice BEFORE INSERT ON provider_limits "
                       "BEGIN SELECT RAISE(FAIL, 'no notice'); END")
        for marker, provider in (("claude-window-warn", "claude"), ("codex-window-full", "codex")):
            job = self.single(marker, provider)["jobs"][0]
            self.assertEqual(job["answer"], "No findings.")
            self.assertNotIn("limits", job)
        self.assertEqual(self.single("claude-window-block")["jobs"][0]["state"], "uncertain")
        self.assertEqual(len(self.calls.read_text().splitlines()), 3)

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
                    if not bridge.one("SELECT count(*) FROM pending"):
                        break
                    time.sleep(.05)
                self.assertFalse(bridge.one("SELECT count(*) FROM pending"))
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
