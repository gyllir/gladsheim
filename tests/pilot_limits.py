"""Provider limits in isolated native processes. No accounts or external calls."""
import json
import os
import time
import unittest

import pilot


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
        self.assertEqual(b["limits"][0]["status"], "rejected")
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

    def test_at_capacity_can_finish(self):
        job = self.single("codex-window-full", "codex")["jobs"][0]
        self.assertEqual(job["answer"], "No findings.")
        self.assertEqual(job["limits"][0]["status"], "exhausted")


def load_tests(loader, tests, pattern):
    return unittest.TestSuite(Limits(n) for n in vars(Limits) if n.startswith("test_"))


if __name__ == "__main__":
    unittest.main()
