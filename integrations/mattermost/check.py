"""Use the real local engine and simulated providers. No network."""
import contextlib
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch
import json
import itertools
import os
import re
import shutil
import subprocess as sp
import time
import sys

sys.path.insert(0,str(Path(__file__).resolve().parents[2]/"tests"))
from fixtures.login import login
sys.path.pop(0)

from bridge import Blocked, PreparationFailed, engine, now
import bridge as bridge_module
from transport import Channel, InvalidPost, Uncertain, identifier
from texts import load

load("de")


def approve(body):
    return re.search(r"!glad start [a-f0-9]{10}", body)[0]


class Wire:
    bot="b"*26
    owner = "o"*26
    channel = "c"*26

    def __init__(self):
        self.posts = {}
        self.out = []
        self.positions = {}
        self.updates = []
        self.allowed = True
        self.votes = {}
        self.cards = {}
        self.deleted = []

    def post(self, text, root=""):
        key = str(len(self.posts)+1).zfill(26)
        self.posts[key] = dict(id=key, channel_id=self.channel, root_id=root, message=text,
                               user_id=self.owner, create_at=now())
        return key

    def permalink(self,root):
        return "https://chat.invalid/pilot/pl/"+identifier(root)

    def published(self,root):
        return {key for key,item in self.cards.items() if item["root_id"]==root and not item.get("delete_at")}

    def approval(self, key):
        return self.votes.get(key)

    def get(self, key):
        if key in self.cards:
            return self.cards[key]
        if key not in self.posts or self.posts[key].get("delete_at"):
            raise InvalidPost("Post unavailable")
        return self.posts[key]

    def recover(self, root, key, text):
        if key not in self.positions or self.out[self.positions[key]] != (root,text):
            raise Uncertain("Unknown receipt")
        return key

    def recent(self, since):
        return list(self.posts.values())

    def check(self, readers=None):
        if not self.allowed or (hasattr(self, "members") and self.members() != (
                self.readers if readers is None else readers)):
            raise Blocked()

    def start_thread(self, body, key):
        self.check()
        return self.post_thread(body, key)

    def post_thread(self, body, key):
        post=self.post(body)
        self.posts[post].update(user_id=self.bot,props={"gladsheim_receipt":key})
        return post

    def check_reply(self, root, readers=None):
        self.check(readers)

    def reply(self, root, body, key):
        self.cards[key]=dict(id=key,root_id=root,user_id=self.bot,channel_id=self.channel,message=body,create_at=now(),props=dict(gladsheim_receipt=key))
        self.positions[key] = len(self.out)
        self.out.append((root, body))
        return key


    progress_post = Channel.progress_post

    def api(self, path, body=None, *, method=None):
        if method=="PUT":
            post=self.get(path.split("/")[2])
            post.update(body,edit_at=now())
            self.updates.append((post["message"],set()))
            return post
        if path == "/users/"+self.owner:
            return dict(username="owner")
        assert method == "DELETE"
        key = path.removeprefix("/posts/")
        self.cards[key]["delete_at"] = now()
        self.deleted.append(key)

    def progress(self, root, msg, receipt, body, active, *, live=False):
        self.check()
        assert receipt == "notice-"+msg
        self.cards[receipt]["message"] = body
        self.out[self.positions[receipt]] = (root, body)
        self.updates.append((body, active))


class Ledger:
    """Stand-in for the engine's approval ledger in tests with a mocked engine.
    The engine's own rules are tested in core/src/approvals.rs and by the subprocess tests."""
    codes = {}  # survives a bridge restart, like the engine's database

    def grant(self, scope, binding, ttl=600, replace=False):
        if replace:
            self.withdraw(scope)
        code = "%010x" % (len(self.codes) + 0xa0000000)
        self.codes[code] = [scope, binding, time.time()+ttl, "open"]
        return code

    def redeem(self, code, scope, binding):
        entry = self.codes.get(code)
        if not entry or entry[:2] != [scope, binding] or entry[3] != "open" or entry[2] < time.time():
            raise Blocked("approval refused")
        entry[3] = "used"

    def check(self, code, scope, binding):
        entry = self.codes.get(code)
        if not entry or entry[:2] != [scope, binding] or entry[3] != "open" or entry[2] < time.time():
            raise Blocked("approval refused")

    def withdraw(self, scope):
        for entry in self.codes.values():
            if entry[0] == scope and entry[3] == "open":
                entry[3] = "withdrawn"


def public_head(slug):
    raise AssertionError("no public lookup expected")


def proposal(call, pair, args):
    """Stand-in for `gladsheim offer` over a test's own sources."""
    end = args.index("--")
    opts, request = args[2:end], args[end+1]
    value = lambda key: opts[opts.index(key)+1] if key in opts else None
    spec, scope = json.loads(value("--source")), value("--scope")
    facts = dict(config=bridge_module.digest(spec), request=bridge_module.digest(request),
                 choice=dict(pair=pair, source="home", turns=12, hours=24))
    template = value("--template") if args[1] == "preview" else json.loads(value("--pin"))["choice"].get("template", {}).get("name")
    if template:
        facts["choice"]["template"] = call("offer-template", template)
        criteria = value("--criteria") if args[1] == "preview" else json.loads(value("--pin"))["choice"].get("criteria")
        if criteria:
            facts["choice"]["criteria"] = criteria
    snapshot = "github_snapshot" in spec
    if args[1] == "preview":
        pin = dict(facts, valid=600, renewable=86400, revision=public_head(spec["github"])
                   if "--live" in opts and "github" in spec else spec["revision"])
        if snapshot:
            plan = call("github-snapshot", spec["github_snapshot"])
            pin.update(acquire=plan["approval"], download=plan["download"], host=plan["host"])
        else:
            call("offer-commit", pin["revision"])
            if value("--base"):
                pin["base"] = call("offer-commit", value("--base"))["revision"]
        if "--test" in opts:
            pin["test"]=call("project-test",pin["revision"])
        old = json.loads(value("--before") or "null")
        if old:
            pin["changed"] = [k for k in ("revision", "base", "request", "choice", "test") if old.get(k) != pin.get(k)]
        return dict(pin, code=Ledger().grant(scope, json.dumps(facts, sort_keys=True), replace=True))
    pin = json.loads(value("--pin"))
    if any(pin[k] != v for k, v in facts.items()):
        return dict(refused="changed")
    if not snapshot:
        call("offer-commit", pin["revision"])
    if "--selected" not in opts:
        try:
            Ledger().redeem(pin["code"], scope, json.dumps(facts, sort_keys=True))
        except Blocked:
            return dict(refused="approval")
    if snapshot and "--hold" not in opts:
        call("github-snapshot", spec["github_snapshot"], "--approve", pin["acquire"])
    return dict(revision=pin["revision"])


HELD = {}  # waiting questions per mocked engine; they survive a bridge restart


def mocked(call, pair):
    """What the engine adds around a test's own rooms and turns. Deliberately simple:
    the rules are tested in core/src and by the subprocess tests."""
    def dress(view, room=False):
        if not isinstance(view, dict) or not room and "jobs" not in view:
            return view
        view = {"phase": "open", "jobs": [], "remaining": 10, **view}
        jobs = view["jobs"]
        busy = any(j.get("state") != "done" for j in jobs)
        state = ("closed" if view["phase"] not in ("blind", "open") else "paused" if view.get("paused")
                 else view["phase"] if view["phase"] == "blind" else "ok")
        ask = "busy" if state == "ok" and busy else state
        return {"participants": [dict(seat=s, label=s.upper()) for s in "ab"], "next_order": "together",
                "launch": dict(pair=pair, source="home", turns=12, hours=24),
                "can": dict(ask=ask, ask_one=ask, queue=state, record=ask, continue_=state,
                            reveal="revealed" if state == "ok" else "busy" if busy else "ok" if state == "blind" else state,
                            interrupt="paused" if view.get("paused") else "ok" if busy else "idle", edit="closed" if state == "closed" else "ok",
                            unrequest="none"), **view}

    def answer(*args, **options):
        waiting = HELD.setdefault(call, {})
        if args[0] == "intent":
            return engine(*args)
        if args[0] == "defaults":
            return dict(pair=pair[:len(args[2])], source="home", turns=12, hours=24)
        if args[0] == "offer":
            return proposal(call, pair, args)
        if args[0] == "cite":
            return dict(refused="none", dropped=0)
        if args[0] == "queue":
            room = args[2]
            if args[1] == "put":
                new = room not in waiting
                waiting.setdefault(room, args[args.index("--origin")+1])
                return dict(queued=new, reason="taken")
            if room not in waiting:
                return None
            can = dress(call("show", room))["can"]["ask"]
            if can == "busy":
                return dict(waiting=True)
            origin = waiting[room] if args[1] == "peek" else waiting.pop(room)
            return dict(origin=origin, ready=can == "ok")
        if args[0] == "round":
            view = dress(call("show", args[1]))
            jobs = [j for j in view["jobs"] if j["job"] in args[2:]]
            if len(jobs) != len(args[2:]):
                error = Blocked("other round")
                error.detail = "These turns are not a round of this room"
                raise error
            finished = all(j["state"] == "done" for j in jobs)
            closed = view["phase"] not in ("blind", "open") and not (
                finished and view["phase"] in ("decided", "superseded"))
            failed = closed or any(j["state"] == "uncertain" or j.get("not_sent") for j in jobs)
            state = "failed" if failed else "finished" if finished else "running"
            return dict(view, round=dict(state=state, reason=view.get("reason", "incomplete"),waiting=view.get("waiting")))
        options.pop("on_slow", None)
        reply = dress(call(*args, **options), args[0] == "show")
        return reply
    answer.mocked = True
    return answer


def configured(pair, reach):
    """The real engine, with this pair as the home's defaults."""
    def call(*args, **options):
        home = Path(os.environ.get("GLADSHEIM_HOME", ""))
        if os.environ.get("GLADSHEIM_HOME") and home.is_dir() and not (home/"config.toml").exists():
            (home/"config.toml").write_text(
                f'[limits]\nturns = 12\nhours = 24\n[profiles]\na = "{pair[0]}"\nb = "{pair[1]}"\n')
        return reach(*args, **options)
    return call


class Bridge(bridge_module.Bridge):
    def __init__(self, channel, config, state, call=engine):
        pair = config.get("profiles") or ["claude:fixture:low", "codex:fixture:low"]
        super().__init__(channel, dict(config, shared_defaults=True), state,
                         configured(pair, call) if call is engine or getattr(call, "real", False)
                         else mocked(call, pair))


def setUpModule():
    real = bridge_module.Approvals
    module_patch = patch.object(bridge_module, "Approvals",
                                lambda call: Ledger() if getattr(call,"mocked",False) else real(call))
    module_patch.start()
    unittest.addModuleCleanup(module_patch.stop)


GERMAN = re.compile(r"[äöüß]|\b(?:bitte|keine?|nicht|antworten?|frage|beschluss|auftrag|freigabe|"
                    r"vorschau|hier|oder|und|nur|mit|der|die|das|noch|jetzt|weiter|mehr|teil|punkte|"
                    r"wechsel|lesbar|neu|vergleich|reihum|gleichzeitig|umgezogen|schritt)\b", re.I)


class Language(unittest.TestCase):
    def setUp(self):
        load("en")
        self.addCleanup(load, "de")

    def sources(self):
        import ast
        for path in Path(__file__).parent.glob("*.py"):
            if not path.name.startswith("check"):
                yield path.name, ast.parse(path.read_text(), filename=str(path))

    def test_catalog(self):
        import ast
        import string
        catalog = json.loads(Path(__file__).with_name("de.json").read_text(encoding="utf-8"))
        used = set()
        def fields(text):
            return sorted(name for _, name, _, _ in string.Formatter().parse(text) if name is not None)
        for file, tree in self.sources():
            for node in ast.walk(tree):
                if not isinstance(node, ast.Call) or not isinstance(node.func, ast.Name) or node.func.id != "t":
                    continue
                where = (file, node.lineno)
                self.assertIsInstance(node.args[0], ast.Constant, where)
                key = node.args[0].value
                self.assertIsInstance(key, str, where)
                self.assertIn(key, catalog, where)
                self.assertEqual(fields(key), fields(catalog[key]), key)
                self.assertEqual(set(fields(key)), {kw.arg for kw in node.keywords}, where)
                used.add(key)
        self.assertEqual(used, set(catalog))

    def test_source_language(self):
        import ast
        for file, tree in self.sources():
            for node in ast.walk(tree):
                if not isinstance(node, ast.Constant) or not isinstance(node.value, str):
                    continue
                text = node.value
                if text in {*bridge_module.ALIASES, "rot-grün", "jetzt", "teil", "lesbar", "frage"}:
                    continue
                for pair in ("now|jetzt", "partial|teil", "question|frage"):
                    text = text.replace(pair, "")
                self.assertNotRegex(text, GERMAN, (file, node.lineno))

    def test_startup(self):
        import texts
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/"room.json"
            with patch("sys.argv", ["bridge", str(path), "state", "access"]), \
                    patch("bridge.Channel", side_effect=Blocked) as connect:
                for value in ("DE", "d", "deu", "../de", "éé", "zz", 1, None):
                    path.write_text(json.dumps(dict(language=value)))
                    with self.assertRaisesRegex(SystemExit, "language"):
                        bridge_module.main()
                connect.assert_not_called()
                for config, expected in [({"language":"de"}, "Frage"), ({}, "Question")]:
                    path.write_text(json.dumps(config))
                    self.assertRaises(Blocked, bridge_module.main)
                    self.assertEqual(texts.t("Question"), expected)
            (Path(tmp)/"xy.json").write_text('{"Question": "Q"}')
            with patch.object(texts, "__file__", str(Path(tmp)/"texts.py")):
                load("xy")
                self.assertEqual(texts.t("Question"), "Q")
                self.assertEqual(texts.t("Hi {name}", name="{x}"), "Hi {x}")
        load("de")
        self.assertEqual(texts.t("Step {steps}", steps="{name}"), "Schritt {name}")

    def test_claude_retry_step(self):
        step = dict(steps=2, last="Provider overloaded, attempt 2 of 10")
        self.assertIn(step["last"], bridge_module.addressing.step_text(step, False))
        load("de")
        self.assertIn("Anbieter überlastet, Versuch 2 von 10", bridge_module.addressing.step_text(step, False))
        self.assertEqual(bridge_module.addressing.step_text(step, True), "Schritt 2")

    def test_scope_and_lost_receipt(self):
        wire = Wire()
        with tempfile.TemporaryDirectory() as tmp:
            db = Path(tmp)/"state"
            root = wire.post("Question")
            b = Bridge(wire, dict(desktop=False), db, Mock())
            scope = b.scope
            b.bind(root, "room", bridge_module.signature(wire.get(root)), False)
            b.send(root, "key", bridge_module.tool_warning())
            b.db.execute("UPDATE outbox SET receipt=NULL WHERE id='key'")
            b.db.close()
            for language in ("de", "en"):
                load(language)
                b = Bridge(wire, dict(language=language, desktop=False), db, Mock())
                self.assertEqual(b.scope, scope)
                self.assertEqual(b.one("SELECT room FROM active_threads WHERE root=?", root), "room")
                if language == "de":
                    self.assertRaises(Blocked, b.send, root, "key", bridge_module.tool_warning())
                else:
                    self.assertEqual(b.send(root, "key", bridge_module.tool_warning()), "key")
                b.db.close()
            self.assertEqual(len(wire.out), 1)

    def test_new_part_boundaries_cannot_bypass_a_lost_receipt(self):
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", Mock())
        self.addCleanup(b.db.close)
        load("de")
        def deliver(text):
            for key, part in b.parts("answer", text, head=bridge_module.tool_warning(), limit=140):
                b.send("root", key, part)
        deliver("x"*160)
        b.db.execute("UPDATE outbox SET receipt=NULL WHERE id=?", (next(reversed(wire.positions)),))
        load("en")
        before = list(wire.out)
        for size in (160, 50):
            self.assertRaises(Blocked, deliver, "x"*size)
            self.assertEqual(wire.out, before)

    def test_dates_and_reports(self):
        stamp = time.mktime((2027,1,15,21,9,0,0,0,-1))
        info = dict(checkpoint=2, deadline=stamp, step="Test did not finish", phase="open",
                    paused=True, remaining=5, revision="abc")
        self.assertIn("2027-01-15 21:09 "+time.strftime("%Z",time.localtime(stamp)), Bridge.checkpoint(info))
        self.assertIn("1 turn left", Bridge.checkpoint(dict(info, remaining=1)))
        for day in ("15.01.2027", "2027-01-15"):
            self.assertEqual(bridge_module.iso_day(day), "2027-01-15")
        report = "# Decision record\n    {code} at home\nRevisit 2027-01-15\n"
        self.assertEqual(bridge_module.german_record(report), report)
        self.assertEqual(bridge_module.assignment.reason("Correction or turn limit reached"), "Correction or turn limit reached")
        addressing = bridge_module.addressing
        coverage = "Checked: {input}\nNot checked: nothing"
        self.assertEqual(addressing.coverage_text(dict(coverage_text=coverage)), coverage)
        table = "Owner note: {note}\n"
        self.assertEqual(addressing.criterion_table(table), table)
        self.assertEqual(bridge_module.place_note("earlier rejected as P1: {why}"), "earlier rejected as P1: {why}")
        scan = dict(count=1, committed=False, places=[dict(file="task", line=3, kind="private key")])
        self.assertIn("task:3 private key", addressing.secret_notice(dict(secrets=scan)))
        summary = "Test could not run: {error}"
        self.assertEqual(Bridge.test_status(dict(summary=summary)), summary)
        load("de")
        self.assertIn("15.01.2027 21:09 ", Bridge.checkpoint(info))
        self.assertIn("1 Antwort übrig", Bridge.checkpoint(dict(info, remaining=1)))
        self.assertIn("Beschlussprotokoll", bridge_module.german_record(report))
        self.assertEqual(bridge_module.german_record("Owner addition · Turn 1 · A · taken in"),
                         "Ergänzung · Antwort 1 · A · aufgenommen")
        self.assertEqual(bridge_module.german_record("P1 · last check without an answer · argument only"),
                         "P1 · letzte Prüfung ohne Antwort · nur das Argument")

    def test_partial_confirmation(self):
        wire = Wire()
        root = wire.post("Review")
        view = dict(id="room", phase="blind", can=dict(partial=True),
                    jobs=[dict(job="one",state="done"), dict(job="two",state="ready")])
        def local(*args):
            if args[0] == "reveal-partial":
                view["phase"] = "open"
                view["jobs"][1].update(state="done", omission="missing")
            return view
        b = Bridge(wire, dict(desktop=False), ":memory:", local)
        self.addCleanup(b.db.close)
        b.bind(root, "room", bridge_module.signature(wire.get(root)), False)
        def send(command):
            b.incoming(wire.get(wire.post(command, root)))
            return wire.out[-1][1]
        preview = "!glad reveal partial"
        confirm = re.search(r"!glad reveal partial now \w+", send(preview))[0]
        send(confirm+"x")
        self.assertEqual(view["phase"], "blind")
        send(re.search(r"!glad reveal partial now \w+", send(preview))[0])
        self.assertEqual(view["phase"], "open")
        self.assertNotRegex(str(wire.out), GERMAN)

    def test_printed_confirmations(self):
        for command in ("!glad ask P1 P2 | Why?", "!glad change-group Team", "!glad recheck P1 fresh B criterion Test"):
            wire = Wire()
            root = wire.post("Question")
            starts = []
            def local(*args):
                if args[0] == "show":
                    return dict(id="room", jobs=[dict(job="one",state="done",seat="a",answer="Proof")],
                                points=[dict(number=n,source="one") for n in (1,2)])
                if args[0] == "check":
                    return dict(approve="1234567890", points=[dict(number=n,question="Why?",excerpt="Line") for n in (1,2)])
                if args[0] == "recheck":
                    self.assertIn("--independent", args)
                    self.assertIn("--criterion=Test", args)
                    return dict(approve="1234567890", independent=True, turns=1, previous={}, proposed={},
                                changed=[], remaining=3, previous_version=1, previous_status="open")
                if "change-group" in args and "--approve" not in args:
                    group = dict(name="Team", size=1, roles={}, profiles={"a":"claude:fixture:low"})
                    return dict(group=group, turns=4, hours=2, question="Why?", history="History", code="1234567890")
                starts.append(args)
                return dict(id="new", jobs=[dict(job="two",seat="a",state="ready")],
                            launch=dict(pair=["claude:fixture:low"],source="Team"))
            b = Bridge(wire, dict(desktop=False), ":memory:", local)
            self.addCleanup(b.db.close)
            b.bind(root, "room", bridge_module.signature(wire.get(root)), False)
            b.db.execute("INSERT INTO outbox VALUES('answer-one-0','receipt')")
            b.incoming(wire.get(wire.post(command, root)))
            confirm = re.search(r"now \w{10}", wire.out[-1][1])[0]
            if "ask" not in command:
                self.assertIn(command+" "+confirm, wire.out[-1][1])
            self.assertFalse(starts)
            b.incoming(wire.get(wire.post(command+" "+confirm, root)))
            self.assertEqual(len(starts), 1)
            self.assertIn("1234567890", starts[0])
            self.assertNotRegex(str(wire.out), GERMAN)

    def test_review_and_decision(self):
        wire = Wire()
        jobs = [dict(job=s, seat=s, state="done", answer="Result {"+s+"}", shared=True) for s in "ab"]
        view = dict(id="room", jobs=jobs, phase="blind", points=[], remaining=8)
        report = "# Decision record\n    Keep {code}"
        calls = []
        def local(*args, **kwargs):
            calls.append(args)
            if args[0] == "source":
                return dict(sources=[])
            if args[0] == "board":
                return dict(waiting=[dict(id="room",kind="decision",question="Next?",due=True)],
                            running=[],finished=[],more=0)
            if args[0] == "offer-commit":
                return dict(revision=args[-1])
            if args[0] == "reveal":
                view["phase"] = "open"
            if args[0] == "decide":
                view["phase"] = "decided"
            if "continue" in args:
                return dict(code="private", items=[])
            if args[0] == "why":
                return report
            if args[0] in ("export","reading-copy"):
                return dict(text=report)
            if args[0] == "compare":
                return "Question changed"
            if args[0] == "progress":
                return dict(checkpoint=1,deadline=now()//1000,step="done",phase="open",
                            paused=False,remaining=8,revision="abc")
            return view
        cfg = dict(desktop=False, projects={"demo":dict(path=str(Path.cwd()), revision="a"*40)})
        b = Bridge(wire, cfg, ":memory:", local)
        self.addCleanup(b.db.close)
        def send(command, thread=""):
            key = wire.post("!glad "+command,thread)
            b.tick()
            return key
        send("help")
        self.assertIn("Start again", wire.out[-1][1])
        send("help all")
        for command in ("extend 24h","change-group NAME","reveal partial","continue Question","points","catch-up"):
            self.assertIn("!glad "+command, wire.out[-1][1])
        send("exprot")
        self.assertIn("Unknown command", wire.out[-1][1])
        root = send("source demo Check {code}")
        body = wire.out[-1][1]
        self.assertIn("Git review", body)
        self.assertIn("Check {code}", body)
        send(approve(body)[6:], root)
        self.assertNotIn("Result {a}", str(wire.out))
        send("reveal", root)
        for seat in "ab":
            self.assertIn("Result {"+seat+"}", str(wire.out))
        for command in ("extend 24h","mehr 20","order reihum","points","punkte","catch-up","neu","compare","vergleich"):
            send(command, root)
        for action in ("extend","order","catch-up","compare"):
            self.assertEqual(sum(call[0]==action for call in calls), 1 if action=="order" else 2)
        send("decide Keep until 2030-01-15 | Tests", root)
        self.assertIn("--revisit=2030-01-15", next(call for call in calls if call[0]=="decide"))
        self.assertIn("Saved.", wire.out[-1][1])
        for command in ("export", "export reader", "export lesbar"):
            send(command, root)
            self.assertEqual(wire.out[-1][1], report)
        view.update(mattermost=b.scope, record=dict(basis=dict(via="mattermost")))
        for command in ("continue","weiter"):
            send(command, root)
            self.assertIn("!glad continue Question", wire.out[-1][1])
        send("continue Why?", root)
        self.assertIn("!glad continue yes", wire.out[-1][1])
        send("continue no", root)
        self.assertIn("Cancelled", wire.out[-1][1])
        send("continue yes", root)
        self.assertIn("No open preview", wire.out[-1][1])
        send("board")
        board = b.one("SELECT post FROM board")
        self.assertIn("due · Check decision", wire.get(board)["message"])
        send("board")
        self.assertIn("moved", wire.get(board)["message"])
        self.assertNotRegex(str(wire.out)+str(wire.updates)+wire.get(board)["message"], GERMAN)

    def test_assignment(self):
        wire = Wire()
        root = wire.post("Review")
        plan = dict(ticket="t", transport="native", task="Fix {code}", tests="test", scope="src",
                    criteria="passes", writer="codex:fixture:low", reviewer="claude:fixture:low",
                    choices={}, reference="", base="a"*40, budget=4, minutes=30, fixes=1)
        order = dict(plan=plan, state="draft", stamp="original", missing=[])
        calls = []
        def local(*args):
            calls.append(args)
            if args[0] == "show":
                return dict(id="room",jobs=[])
            if args[2] == "approve":
                order["state"] = "queued"
            if args[2] == "accept":
                order["state"] = "accepted"
            return order
        b = Bridge(wire, dict(desktop=False, projects={"demo":dict(path=str(Path.cwd()), revision="a"*40)}), ":memory:", local)
        self.addCleanup(b.db.close)
        b.bind(root, "room", bridge_module.signature(wire.get(root)), False)
        def approve_card(command, expected):
            msg = wire.post(command,root)
            b.incoming(wire.get(msg))
            card = "work-"+msg
            self.assertIn(expected, wire.get(card)["message"])
            wire.votes[card] = now()
            bridge_module.assignment.reactions(b,bridge_module.signature)
        approve_card("!glad fix red-green Fix {code}", "Draft for real model calls")
        self.assertEqual(order["state"], "queued")
        order.update(state="complete",result=dict(reviewed="b"*40,history=[
            dict(role="writer",tests="passed: test"),dict(role="reviewer",verdict="pass",finding="OK")]),
            diff=dict(text="+fix",lines=1,files=[dict(path="example",added=1,removed=0)]))
        approve_card("!glad work accept", "Accept local revision?")
        self.assertIn(("work","room","accept","b"*40,"original"), calls)
        self.assertIn("Local revision accepted",wire.out[-1][1])
        self.assertNotRegex(str(wire.out),GERMAN)


class Test(unittest.TestCase):
    def test_work_control_case(self):
        order = dict(plan=dict(ticket="t"), stamp="s", state="cancelled")
        work = Mock(return_value=order)
        wire, b, root = self.linked(lambda *args: work(*args), projects={"app":dict(path=str(Path.cwd()), revision="a"*40)})
        b.db.execute("INSERT INTO work_threads VALUES('room',?,'t')", (root,))
        for word, action in (("Stop", "cancel"), ("Pause", "pause"), ("RESUME", "resume")):
            b.incoming(wire.get(wire.post("!glad work "+word, root)))
            self.assertEqual(work.call_args.args[2], action)

    def test_voice_checkout(self):
        for kind in ("moderation", "step"):
            job = dict(job="turn", voice=dict(kind=kind, checkout=True))
            self.assertIn("b"*12, Bridge.turn_material(dict(revision="b"*40, inputs={}), job))

    def test_reports_from_the_engine_are_masked(self):
        for command in ("compare", "show"):
            with patch("bridge.subprocess.run", return_value=sp.CompletedProcess([], 0, b'{"v":1,"data":{}}', b"")) as run:
                with contextlib.suppress(Blocked, KeyError, TypeError):
                    engine(command, "room")
            self.assertIn("--channel-report", run.call_args.args[0])

    def test_seat_after_long_answer(self):
        jobs = [dict(job=s, seat=s, state="reserved", native=dict(state="started")) for s in "ab"]
        view = dict(id="room", jobs=jobs, participants=[dict(seat=s) for s in "ab"])
        wire, b, root = self.linked(lambda *args: view)
        b.track(wire.get(root), root, jobs, "publish")
        jobs[0].update(state="done", answer="x"*4100)
        b.tick()
        self.assertIn("Teil 2 von 2", str(wire.out))
        view["participants"][0].update(session=True, listening=True)
        jobs[1].update(state="done", answer="Second answer")
        b.tick()
        self.assertIn("Second answer", str(wire.out)[-300:])
        self.assertEqual(str(wire.out).count("Teil 2 von 2"), 1)
        self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_closing_keeps_selection(self):
        spec = dict(path=str(Path.cwd()), revision="a"*40)
        view = dict(id="room", jobs=[], material=dict(purpose="chat"))
        wire, b, root = self.linked(lambda *args: view, projects={"app":spec})
        wire.acknowledge = Mock()
        card = wire.post("!glad repos")
        b.incoming(wire.get(card))
        wire.votes["notice-"+card] = now()
        bridge_module.projects.reactions(b, bridge_module.signature)
        self.assertEqual(bridge_module.projects.channel_selection(b), card)
        with patch.object(b, "start_review") as start:
            thanks = wire.post("Thanks")
            b.incoming(wire.get(thanks))
            start.assert_not_called()
            wire.acknowledge.assert_called_once_with(thanks)
            self.assertEqual(bridge_module.projects.channel_selection(b), card)
            b.incoming(wire.get(wire.post("!glad next Thanks")))
            start.assert_called_once()

    def test_closing_keeps_selection_after_a_question(self):
        view = dict(id="room", jobs=[], material=dict(purpose="chat"), awaiting_answer=True)
        wire, b, root = self.linked(lambda *args: view, projects={"app": dict(path=str(Path.cwd()), revision="a"*40)})
        wire.acknowledge = Mock()
        card = wire.post("!glad repos")
        b.incoming(wire.get(card))
        wire.votes["notice-"+card] = now()
        bridge_module.projects.reactions(b, bridge_module.signature)
        with patch.object(b, "start_review") as start:
            thanks = wire.post("Thanks")
            b.incoming(wire.get(thanks))
            start.assert_not_called()
        wire.acknowledge.assert_called_once_with(thanks)
        self.assertEqual(bridge_module.projects.channel_selection(b), card)

    def test_closing_names_work_in_another_thread(self):
        wire, b, root = self.linked(lambda *args: dict(state="complete") if args[0] == "work" else dict(id="room", jobs=[]))
        wire.acknowledge = Mock()
        other = wire.post("Assignment")
        b.db.execute("INSERT INTO work_threads VALUES('room',?,'t')", (other,))
        b.incoming(wire.get(wire.post("Thanks", root)))
        wire.acknowledge.assert_not_called()
        self.assertIn("nichts freigegeben oder abgenommen", wire.out[-1][1])
        self.assertIn(wire.permalink(other), wire.out[-1][1])

    def test_cancel_keeps_answers(self):
        for command in ("interrupt", "stop"):
            with self.subTest(command=command):
                jobs = [dict(job="a", seat="a", state="done", answer="Already finished"),
                        dict(job="b", seat="b", state="reserved")]
                view = dict(id="room", jobs=jobs)
                def call(*args):
                    if args[0] == command:
                        jobs[1].update(state="uncertain")
                        if command == "stop":
                            view["phase"] = "stopped"
                    return view
                wire, b, root = self.linked(call)
                b.track(wire.get(root), root, jobs, "publish")
                wire.post("!glad "+command, root)
                b.tick()
                self.assertEqual(str(wire.out).count("Already finished"), 1)
                self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_private_additions(self):
        jobs = [dict(seat=s, shared=shared, additions=[dict(seq=n, state="too late", text=text)])
                for n, (s, shared, text) in enumerate([("a", False, "private text"), ("b", True, "public text")])]
        body = bridge_module.additions(jobs)
        self.assertIn("public text", body)
        self.assertNotIn("private text", body)

    def test_correction_cleanup_failure(self):
        jobs = [dict(job="old", seat="a", state="done", answer="First")]
        def local(*args):
            if args[:2] == ("correction","discard"):
                raise Blocked()
            if args[:2] == ("correction","show"):
                return dict(origin=draft+":"+bridge_module.signature(wire.get(draft)), text="Fix")
            if "discuss" in args:
                jobs.extend(dict(job=s, seat=s, state="done", answer="Updated "+s) for s in "ab")
            return dict(id="room", jobs=jobs)
        wire, b, root = self.linked(local)
        draft = wire.post("!glad correct Fix", root)
        b.handled(draft)
        wire.post("!glad next", root)
        b.tick()
        self.assertIn("Updated b", str(wire.out))

    def test_assignment_links(self):
        entry = dict(id="room", kind="assignment", status="draft", age=1, question="Task")
        def call(*args):
            if args[0] == "board":
                return dict(waiting=[entry], running=[], finished=[], more=0)
            if args[0] == "due-rooms":
                return []
            if args[0] == "work":
                return dict(state="draft", plan=dict(ticket="t"))
            return dict(items=[entry])
        wire, b, root = self.linked(call)
        work = wire.post("!glad work Task")
        b.db.execute("INSERT INTO links VALUES(?,?,?)", (work, root, bridge_module.signature(wire.get(work))))
        b.db.execute("INSERT INTO work_threads VALUES('room',?,'t')", (work,))
        for text in (b.board_text(), b.pending_threads(1)):
            self.assertIn(wire.permalink(work), text)
        wire.posts[work]["edit_at"] = now()
        for text in (b.board_text(), b.pending_threads(1)):
            self.assertNotIn(wire.permalink(work), text)
            self.assertIn(wire.permalink(root), text)

    def test_recheck_timeout(self):
        def local(*args):
            if "--approve" in args:
                raise sp.TimeoutExpired("gladsheim", 40)
            return dict(approve="0123456789ab", reviewer="a", turns=1)
        wire, b, root = self.linked(local)
        text = "P1 criterion Test now 0123456789"
        msg = wire.post("!glad recheck "+text, root)
        notes = []
        b.recheck(wire.get(msg), root, msg, "room", ["a","b"], text, False, notes.append)
        self.assertIn("!glad status", notes[0])

    def test_recheck_commit_needs_the_current_source_list(self):
        import sources
        for state in ("listed", "removed", "unknown"):
            with self.subTest(state=state):
                listed = [dict(name="app", path=str(Path.cwd()), revision="a"*40)]
                calls = []
                def call(*args, **_):
                    if args[0] == "source":
                        if listed is None:
                            raise Blocked("Check local engine and turn state")
                        return dict(sources=listed)
                    if args[0] == "show":
                        return dict(id="room", jobs=[], launch=dict(project=dict(name="app")))
                    calls.append(args)
                    return dict(approve="0123456789ab", reviewer="a", turns=1, remaining=3, previous={}, proposed={},
                                changed=[], previous_version=1, previous_status="open")
                wire, b, root = self.linked(call)
                sources.refresh(b)
                listed = dict(listed=listed, removed=[], unknown=None)[state]
                replies = []
                b.recheck({}, root, "", "room", ["a", "b"], "P1 B commit 1a2b3c4", False, replies.append)
                self.assertEqual(any(str(Path.cwd()) in args for args in calls), state == "listed", replies)

    def test_fresh_repeat_question(self):
        pin = dict(question="[removed]", repeat_question=True, profile="profile", source="job",
                   paragraph=1, material="original")
        view = dict(jobs=[dict(point=dict(question="Original question"))])
        with patch("addressing.request", return_value=pin), patch("fresh.send") as send:
            bridge_module.fresh.command(Mock(), {}, "root", view, {}, "fresh", "", Mock(), Mock())
            self.assertEqual(send.call_args.args[6][-1], "Original question")

    def test_deleted_channel_topic(self):
        def local(*args):
            if args[:2] == ("show","room"):
                error = Blocked()
                error.detail = "This room was deleted."
                raise error
            return dict(id="new", jobs=[dict(job=s, seat=s, state="reserved") for s in "ab"])
        wire, b, root = self.linked(local, projects={"app":dict(path=str(Path.cwd()), revision="a"*40)})
        wire.post("!glad repos")
        b.tick()
        self.assertTrue(b.one("SELECT 1 FROM proposals"))
        wire.post("New question")
        b.tick()
        self.assertTrue(b.one("SELECT 1 FROM pending") or "!glad chat" in wire.out[-1][1])

    def test_snapshot_timeout(self):
        b = Mock(projects={"app":{}})
        bridge_module.projects.take(b, "root", dict(name="app", acquire="code", download=True), "Question")
        self.assertEqual(b.call.call_args.kwargs.get("timeout",40), 100)

    def test_changed_topic(self):
        for change in (dict(edit_at=now()), dict(delete_at=now())):
            calls = []
            def local(*args):
                calls.append(args)
                return dict(id="room", jobs=[dict(job="a", seat="a", state="reserved")])
            wire, b, root = self.linked(local)
            wire.posts[root].update(change)
            wire.post("New question")
            b.tick()
            self.assertIn("!glad chat", str(wire.out))
            self.assertFalse(any("discuss" in args for args in calls))
            wire.post("!glad stop", "" if "delete_at" in change else root)
            b.tick()
            self.assertIn(("stop", "room"), calls)

    def test_direct_project_pin(self):
        spec = dict(path=str(Path.cwd()), revision="a"*40)
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: None)
        self.addCleanup(b.db.close)
        with patch("sources.run", return_value=(dict(sources=[dict(spec,name="app")]),None)):
            bridge_module.sources.refresh(b)
        for data in (None, dict(sources=[dict(spec,name="app",revision="b"*40)])):
            with self.subTest(data=data), patch("sources.run", return_value=(data,None)), patch.object(b,"open_room",side_effect=Blocked()) as start:
                b.incoming(wire.get(wire.post("!glad project app Review")))
                start.assert_not_called()
                self.assertIn("!glad repos", wire.out[-1][1])

    def material_card(self, command):
        wire = Wire()
        wire.files = Mock(return_value=([dict(label="notes.txt",text="notes")],[]))
        spec = dict(path=str(Path.cwd()), revision="a"*40)
        def local(*args, **kwargs):
            if args[0] == "choose-lineup":
                return dict(name="Team", question="Question", pair=["a","b"], swaps=[], version="1")
            if args[0] == "source":
                return dict(sources=[])
            self.fail(args)
        b = Bridge(wire, dict(desktop=False, projects={"app":spec}), ":memory:", local)
        self.addCleanup(b.db.close)
        root = wire.post(command)
        wire.posts[root]["file_ids"] = ["x"*26]
        original = b.call
        def call(*args, **kwargs):
            if args[:2] == ("offer","material"):
                binding = args[args.index("--binding")+1]+"-abc"
                return dict(code=b.approvals.grant("mm:"+root,binding),valid=600,digest="abc",shown_request="Question")
            return original(*args, **kwargs)
        b.call = call
        b.incoming(wire.get(root))
        return wire, b, root

    def test_approved_material_keeps_one_status_post(self):
        import projects
        wire, b, root = self.material_card("!glad chat Question")
        card = "notice-"+root
        wire.votes[card] = now()
        jobs = [dict(job=s, seat=s, state="reserved") for s in "ab"]
        view = dict(id="new", phase="open", jobs=jobs, remaining=10, next_order="together",
            participants=[dict(seat=s, label=s) for s in "ab"], launch=dict(pair=["a","b"], source="home", turns=12, hours=24))
        with patch.object(b, "open_room", return_value=view):
            projects.reactions(b, bridge_module.signature)
        self.assertEqual(b.one("SELECT id FROM pending"), root)
        self.assertEqual(len(wire.out), 1)
        self.assertIn("startet", wire.get(card)["message"])

    def test_start_warning_survives_a_failed_card_edit(self):
        import projects
        wire, b, root = self.material_card("!glad chat Question")
        wire.votes["notice-"+root] = now()
        view = dict(id="new", phase="open", jobs=[dict(job="turn", seat="a", state="uncertain")],
                    notice="Start uncertain", can=dict(unrequest="no"))
        original = b.call
        b.call = lambda *args, **kwargs: view if args[0] == "show" else original(*args, **kwargs)
        with patch.object(b, "open_room", return_value=view), \
             patch.object(wire, "progress", side_effect=Blocked("Mattermost HTTP 502")):
            projects.reactions(b, bridge_module.signature)
            projects.reactions(b, bridge_module.signature)
        self.assertEqual(sum("Start unklar" in text for _, text in wire.out), 1)

    def test_edited_question_withholds_the_results_of_its_review(self):
        """From the approval through every way to publish a review, its question must stay as approved."""
        import projects
        for approval in ("reply", "check mark", "check mark after refresh"):
            for way in ("open", "reveal", "reveal at the terminal", "reveal partial"):
                for change in (None, "edit", "delete"):
                    with self.subTest(approval=approval, way=way, change=change):
                        people = [dict(seat=s, label=s.upper()) for s in "ab"]
                        jobs = [dict(job="turn"+s, seat=s, state="reserved") for s in "ab"]
                        view = dict(id="new", jobs=jobs, participants=people, phase="open" if way == "open" else "blind",
                                    project_test=dict(running=True, command=["cargo","test"], minutes=3))
                        reveals = []
                        def local(*args):
                            if args[0] == "project-test":
                                return dict(test=["cargo","test"], test_minutes=3, stamp="stamp")
                            if args[0] in ("reveal", "reveal-partial"):
                                reveals.append(args[0])
                                if args[0] == "reveal-partial":
                                    jobs[1].update(state="done", omission="missing")
                                view["phase"] = "open"
                                view.pop("can", None)
                            if args[0] == "--send-id" or "new" in args[1:2]:
                                return view
                            return dict(id="room", jobs=[])
                        wire, b, root = self.linked(local, projects=dict(demo=dict(path=str(Path.cwd()), revision="a"*40)))
                        def send(text):
                            key = wire.post(text, root)
                            b.incoming(wire.get(key))
                            return key
                        source = send("!glad source demo --test Check startup")
                        if approval == "reply":
                            send(approve(wire.out[-1][1]))
                        else:
                            card = send("!glad refresh") if approval == "check mark after refresh" else source
                            wire.votes["notice-"+card] = now()
                            projects.reactions(b, bridge_module.signature)
                        self.assertTrue(b.one("SELECT 1 FROM pending"))
                        if change:
                            wire.posts[source].update({"edit_at" if change == "edit" else "delete_at": now()}, message="Something else")
                        view["project_test"] = dict(command=["cargo","test"], passed=False, output="Private output", summary="failed")
                        for job in jobs[:1] if way == "reveal partial" else jobs:
                            job.update(state="done", answer="Finding "+job["seat"])
                        if way == "reveal partial":
                            jobs[1]["state"] = "ready"
                            view["can"] = dict(partial=True)
                        elif way == "reveal at the terminal":
                            view["phase"] = "open"
                        for _ in range(3):
                            b.tick()
                        if way != "open":
                            self.assertNotIn("Finding", str(wire.out))
                        if way == "reveal partial":
                            send("!glad reveal partial")
                            code = re.search(r"!glad reveal teil jetzt \w+", wire.out[-1][1])
                            if code:
                                send(code[0])
                        elif way != "open":
                            send("!glad reveal")
                        if way != "open" and change:
                            self.assertFalse(reveals)
                            self.assertIn("bearbeitet oder gelöscht", wire.out[-1][1])
                            # The refused reveal left the round open. It ends with the last answer.
                            jobs[1].update(state="done", answer="Finding b")
                        for _ in range(3):
                            b.tick()
                        self.assertEqual("Private output" in str(wire.out), not change)
                        self.assertEqual("Finding a" in str(wire.out), not change)
                        self.assertIsNone(b.one("SELECT 1 FROM pending"))

    def test_edit_after_reveal_withholds_unposted_answers(self):
        view = dict(id="room", phase="blind", jobs=[dict(job="turn"+s, seat=s, state="done", answer="Finding "+s) for s in "ab"])
        def local(*args):
            if args[0] == "reveal":
                view["phase"] = "open"
            return view
        wire, b, root = self.linked(local)
        source = wire.post("!glad source demo Check", root)
        b.db.execute("INSERT INTO questions(id,room,root,post,stamp) VALUES('approval','room',?,?,?)",
                     (root, source, bridge_module.signature(wire.get(source))))
        b.incoming(wire.get(wire.post("!glad reveal", root)))
        wire.posts[source].update(message="Something else", edit_at=now())
        b.handled(source)
        b.tick()
        self.assertNotIn("Finding", str(wire.out))
        self.assertIsNone(b.one("SELECT 1 FROM pending"))

    def test_group_project_removed(self):
        wire, b, root = self.material_card("!glad group-review app Team | Question")
        b.projects.clear()
        b.room_projects.clear()
        with patch.object(b, "open_room", side_effect=Blocked()) as start:
            b.incoming(wire.get(wire.post(approve(wire.out[-1][1]), root)))
            start.assert_not_called()
            self.assertIn("!glad repos", wire.out[-1][1])

    def test_material_preparation(self):
        for command in ("!glad chat", "!glad issue https://github.com/org/tool/issues/5"):
            with self.subTest(command=command):
                wire, b, root = self.material_card(command+" Question")
                error = PreparationFailed(dict(host="host1", directory="/test", kind="space"))
                first = approve(wire.out[-1][1])
                with patch.object(b,"open_room",side_effect=error):
                    b.incoming(wire.get(wire.post(first, root)))
                self.assertIn(error.describe(), wire.out[-1][1])
                self.assertIn("!glad retry", wire.out[-1][1])
                b.incoming(wire.get(wire.post("!glad retry", root)))
                second = approve(wire.out[-1][1])
                self.assertNotEqual(first, second)
                with patch.object(b,"open_room",return_value=dict(id="new")), patch.object(b,"started") as started:
                    b.incoming(wire.get(wire.post(second, root)))
                    started.assert_called_once()

    def test_review_check_failure(self):
        wire = Wire()
        spec = dict(path=str(Path.cwd()), revision="a"*40)
        b = Bridge(wire, dict(desktop=False, projects={"app":spec}), ":memory:", lambda *args: spec)
        self.addCleanup(b.db.close)
        root = wire.post("!glad source app Question")
        b.incoming(wire.get(root))
        first = approve(wire.out[-1][1])
        wire.votes["notice-"+root] = now()
        start = b.start_review
        def fail(*args):
            checked = b.checked
            def unavailable(*a):
                b.checked = checked
                raise Blocked("Mattermost HTTP 502")
            b.checked = unavailable
            start(*args)
        with patch.object(b,"start_review",fail), patch.object(b,"open_room") as opened:
            bridge_module.projects.reactions(b,bridge_module.signature)
            opened.assert_not_called()
        self.assertIn("!glad refresh", wire.out[-1][1])
        b.incoming(wire.get(wire.post("!glad refresh",root)))
        self.assertNotEqual(first, approve(wire.out[-1][1]))

    def test_slow_checkout(self):
        for command in ("forseti fresh A --checkout Focus", "recheck P1 commit abcdef1"):
            with self.subTest(command=command):
                jobs = [dict(job="first", seat="a", state="done", answer="First")]
                view = dict(id="room", jobs=jobs, launch=dict(project=dict(name="app"), pair=["claude:x:low","b"]))
                code = "0123456789"
                def local(*args):
                    if "voice" in args:
                        return dict(voice=dict(profile="claude:x:low", after="first", revision="a"*40, guard=code))
                    if args[0] == "recheck":
                        return dict(approve=code, reviewer="a", turns=1)
                    return view
                wire, b, root = self.linked(local, projects={"app":dict(path=str(Path.cwd()), revision="a"*40)})
                call = b.call
                def slow(*args, **options):
                    if args[0] != "--send-id":
                        return call(*args, **options)
                    jobs.append(dict(job="next", seat="a", state="reserved"))
                    with patch("subprocess.Popen") as launch:
                        process = launch.return_value.__enter__.return_value
                        process.returncode = 0
                        process.communicate.side_effect = [
                            sp.TimeoutExpired("gladsheim",40), (json.dumps(dict(v=1,data=call("show","room"))).encode(), b"")]
                        return engine(*args, **options)
                b.call = slow
                msg = wire.post("!glad "+command+" now "+code, root)
                b.incoming(wire.get(msg))
                self.assertIn("länger", wire.out[0][1])
                self.assertEqual(json.loads(b.one("SELECT jobs FROM pending")), ["next"])

    def test_code_mentions(self):
        from addressing import safe
        for code in ("`@user ![x]`", "``a ` @user``", "```rust\n@user ![x]\n```", "~~~\n@user\n~~~"):
            self.assertEqual(safe("@all\n"+code+"\n@here ![x]"),
                             "@\u200ball\n"+code+"\n@\u200bhere ! [x]")
        self.assertEqual(safe("`unclosed @all"), "`unclosed @\u200ball")

    def test_assignment_card_retry(self):
        import assignment
        from bridge import signature
        wire = Wire()
        root = wire.post("Task")
        call = Mock(return_value=dict(state="rehearsed"))
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: call(*args))
        self.addCleanup(b.db.close)
        post = wire.get(root)
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)", (root, "room", signature(post)))
        assignment.card(b, "room", root, post, signature, "Draft", "stamp")
        card = "work-"+root
        wire.votes[card] = now()
        with patch.object(wire, "approval", side_effect=Blocked("Mattermost HTTP 502")):
            assignment.reactions(b, signature)
        self.assertEqual(b.one("SELECT card FROM work_cards"), card)
        self.assertEqual(len(wire.out), 1)
        assignment.reactions(b, signature)
        assignment.reactions(b, signature)
        call.assert_called_once_with("work", "room", "approve", "stamp")
        msg = wire.post("New task", root)
        assignment.card(b, "room", root, wire.get(msg), signature, "Draft", "next")
        with patch.object(wire, "approval", side_effect=Blocked("Mattermost HTTP 403")):
            assignment.reactions(b, signature)
        self.assertIn("Freigabe nicht bestätigt", wire.out[-1][1])
        self.assertFalse(b.one("SELECT 1 FROM work_cards"))
        self.assertEqual(call.call_count, 1)

    def test_an_approval_in_a_paused_room_names_the_pause(self):
        import assignment
        error = Blocked("Check local engine and turn state")
        error.detail = "Room paused. Resume the room to continue."
        def call(*args):
            if args[0] == "work":
                raise error
            return dict(id="room", jobs=[])
        wire, b, root = self.linked(call)
        assignment.card(b, "room", root, wire.get(root), bridge_module.signature, "Card", "stamp")
        wire.votes["work-"+root] = now()
        assignment.reactions(b, bridge_module.signature)
        self.assertIn("Raum pausiert", wire.out[-1][1])
        self.assertIn("!glad resume", wire.out[-1][1])

    def test_assignment_card_reports_a_lost_reply(self):
        import assignment
        from bridge import signature
        for binding, action in (("stamp", "approve"), ("accept:"+"b"*40+":mandate", "accept")):
            with self.subTest(action=action):
                call = Mock(side_effect=sp.TimeoutExpired(["gladsheim"], 40))
                wire, b, root = self.linked(lambda *args: call(*args))
                assignment.card(b, "room", root, wire.get(root), signature, "Card", binding)
                wire.votes["work-"+root] = now()
                assignment.reactions(b, signature)
                assignment.reactions(b, signature)
                self.assertEqual([args.args[2] for args in call.call_args_list], [action])
                self.assertIn("nicht bestätigt", wire.out[-1][1])

    def test_a_check_mark_before_the_receipt_counts(self):
        import assignment
        from bridge import signature
        call = Mock(return_value=dict(state="rehearsed"))
        wire, b, root = self.linked(lambda *args: call(*args))
        assignment.card(b, "room", root, wire.get(root), signature, "Draft", "stamp")
        card = "work-"+root
        # Mattermost stored the post two seconds before its reply reached the bridge.
        wire.cards[card]["create_at"] -= 2000
        wire.votes[card] = wire.cards[card]["create_at"] - 1
        assignment.reactions(b, signature)
        call.assert_not_called()
        self.assertIn("nicht bestätigt", wire.out[-1][1])
        msg = wire.post("Again", root)
        assignment.card(b, "room", root, wire.get(msg), signature, "Draft", "next")
        card = "work-"+msg
        wire.cards[card]["create_at"] -= 2000
        wire.votes[card] = wire.cards[card]["create_at"] + 500
        assignment.reactions(b, signature)
        call.assert_called_once_with("work", "room", "approve", "next")

    def test_dropped_assignment_leaves_no_card(self):
        import assignment
        from bridge import signature
        for command, state in (("drop", "draft"), ("work stop", "complete")):
            with self.subTest(command=command):
                order = dict(state=state, stamp="s", plan=dict(ticket="t"))
                def local(*args):
                    if args[2] == "cancel":
                        order["state"] = "cancelled"
                    return order
                wire, b, root = self.linked(local)
                b.db.execute("INSERT INTO work_threads VALUES('room',?,'t')", (root,))
                assignment.card(b, "room", root, wire.get(root), signature, "Card", "s")
                b.incoming(wire.get(wire.post("!glad "+command, root)))
                b.db.execute("UPDATE work_cards SET created=0")
                assignment.reactions(b, signature)
                self.assertNotIn("abgelaufen", str(wire.out))

    def test_source_card_retry(self):
        import sources
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: None)
        self.addCleanup(b.db.close)
        root = wire.post("!glad repo remove app")
        for status in (502, 403):
            with self.subTest(status=status), patch("sources.start") as start:
                post = wire.reply(root, "Preview", str(status))
                sources.remember(b, post, root, ["remove", "app"])
                wire.votes[post] = now()
                method = "get" if status == 502 else "approval"
                with patch.object(wire, method, side_effect=Blocked(f"Mattermost HTTP {status}")):
                    sources.reactions(b)
                start.assert_not_called()
                sources.reactions(b)
                sources.reactions(b)
                if status == 502:
                    start.assert_called_once_with(b, post, root, ["remove", "app"])
                else:
                    start.assert_not_called()
                    self.assertIn("Nichts geändert", wire.out[-1][1])

    def test_uncertain_card_notice_does_not_stop_the_bridge(self):
        import assignment
        import sources
        from bridge import signature
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: dict(state="rehearsed"))
        self.addCleanup(b.db.close)
        root = wire.post("Task")
        post = wire.get(root)
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)", (root, "room", signature(post)))
        assignment.card(b, "room", root, post, signature, "Draft", "stamp")
        source = wire.reply(root, "Preview", "source")
        sources.remember(b, source, root, ["remove", "app"])
        b.db.execute("UPDATE work_cards SET created=0")
        b.db.execute("UPDATE source_previews SET created=0")
        # Nothing was posted yet: both cards stay for the next try.
        with patch.object(wire, "check_reply", side_effect=Blocked("Mattermost HTTP 502"), create=True):
            sources.reactions(b)
            assignment.reactions(b, signature)
        self.assertTrue(b.one("SELECT 1 FROM work_cards"))
        self.assertFalse(b.one("SELECT consumed FROM source_previews"))
        # The post itself failed: nobody knows whether it arrived. Never post twice, never stop here.
        with patch.object(wire, "reply", side_effect=Blocked("Mattermost HTTP 502")) as reply, \
                patch.object(wire, "recover", side_effect=Blocked("Delivery uncertain"), create=True):
            for _ in range(2):
                sources.reactions(b)
                assignment.reactions(b, signature)
            self.assertEqual(reply.call_count, 2)
        self.assertFalse(b.one("SELECT 1 FROM work_cards"))
        self.assertTrue(b.one("SELECT consumed FROM source_previews"))

    def test_a_cut_through_inline_code_keeps_mentions_harmless(self):
        from addressing import safe
        b = Bridge(Wire(), dict(desktop=False), ":memory:", Mock())
        self.addCleanup(b.db.close)
        text = "`" + "word " * 60 + "@here ![x](y) " + "word " * 60 + "`"
        self.assertEqual(safe(text), text)
        parts = [body for _, body in b.parts("cut", safe(text), limit=400)]
        self.assertGreater(len(parts), 1)
        self.assertNotIn("@here", "".join(parts))
        self.assertNotIn("![", "".join(parts))
        self.assertEqual(safe(safe("@all ![x]")), safe("@all ![x]"))
        # Only the name in front stays live, however long the post.
        for size in (1, 60):
            parts = [body for _, body in b.parts(f"call-{size}", "@here " * size, limit=200, first="@owner ")]
            self.assertEqual("".join(parts).count("@owner "), 1)
            self.assertNotIn("@here", "".join(parts[1:]))

    def test_an_approved_source_starts_without_its_notice(self):
        import sources
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: None)
        self.addCleanup(b.db.close)
        root = wire.post("!glad repo remove app")
        post = wire.reply(root, "Preview", "preview")
        sources.remember(b, post, root, ["remove", "app"])
        wire.votes[post] = now()
        with patch("sources.start") as start, \
                patch.object(wire, "check_reply", side_effect=json.JSONDecodeError("cut off", "", 0)):
            sources.reactions(b)
        start.assert_called_once_with(b, post, root, ["remove", "app"])

    def test_reply_checks_before_outbox(self):
        wire = Wire()
        root = wire.post("Question")
        channel = Channel.__new__(Channel)
        channel.channel, channel.owner, channel.bot = wire.channel, wire.owner, wire.bot
        channel.check = Mock(side_effect=[TimeoutError(), None, None])
        channel.get = Mock(side_effect=[OSError(), wire.get(root)])
        b = Bridge(channel, dict(desktop=False), ":memory:", Mock())
        self.addCleanup(b.db.close)
        def post(path, body):
            self.assertEqual(path, "/posts")
            self.assertTrue(b.one("SELECT 1 FROM outbox WHERE id='answer' AND receipt IS NULL"))
            return dict(body, user_id=wire.bot, id="a"*26)
        channel.api = Mock(side_effect=post)
        for error in (TimeoutError, OSError):
            self.assertRaises(error, b.send, root, "answer", "Done")
            self.assertFalse(b.one("SELECT count(*) FROM outbox"))
        for _ in range(2):
            self.assertEqual(b.send(root, "answer", "Done"), "a"*26)
        channel.api.assert_called_once()

    def test_answer_retries_after_failed_check(self):
        wire = Wire()
        view = dict(id="room", jobs=[dict(job="first", seat="a", state="done", answer="Only once")])
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: view)
        self.addCleanup(b.db.close)
        root = wire.post("!glad chat Question")
        with patch.object(wire, "check_reply", side_effect=[None, TimeoutError()]):
            b.tick()
        self.assertTrue(b.one("SELECT 1 FROM pending"))
        self.assertEqual(b.publication_status(root, "room", view), "")
        b.tick()
        b.tick()
        self.assertFalse(b.one("SELECT 1 FROM pending"))
        self.assertEqual(str(wire.out).count("Only once"), 1)

    def test_uncertain_answer_releases_the_round(self):
        wire = Wire()
        jobs = [dict(job=s, seat=s, state="done", answer=f"Answer of {s}") for s in "ab"]
        test = dict(command=["cargo", "test"], passed=True, output="ok", summary="")
        for lost in ("a", "test"):
            with self.subTest(lost=lost):
                wire = Wire()
                view = dict(id="room", jobs=jobs, **(dict(project_test=test) if lost == "test" else {}))
                b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: view)
                self.addCleanup(b.db.close)
                root = wire.post("!glad chat Question")
                key = "test-room" if lost == "test" else f"{root}-a-0"
                attempts = []
                def lose(target, body, receipt):
                    attempts.append(receipt)
                    if receipt == key:
                        raise Blocked("Mattermost HTTP 502")
                    return Wire.reply(wire, target, body, receipt)
                with patch.object(wire, "reply", side_effect=lose):
                    b.tick()
                    self.assertTrue(b.one("SELECT 1 FROM pending"))
                    with patch.object(wire, "recover", side_effect=TimeoutError):
                        b.tick()
                    self.assertTrue(b.one("SELECT 1 FROM pending"))
                    for _ in range(3):
                        b.tick()
                self.assertFalse(b.one("SELECT 1 FROM pending"))
                self.assertEqual(attempts.count(key), 1)
                texts = [body for _, body in wire.out]
                self.assertEqual(sum("Answer of b" in body for body in texts), 1)
                self.assertEqual(sum("Zustellung unklar" in body for body in texts), 1)
                self.assertIsNone(b.one("SELECT completed FROM room_status"))

    def test_lost_receipt_of_an_answer_with_a_limit(self):
        wire = Wire()
        job = dict(job="a", seat="a", state="done", answer="END",
                   limits=[dict(provider="claude", status="warning", window="five_hour")])
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: dict(id="room", jobs=[job]))
        self.addCleanup(b.db.close)
        wire.post("!glad chat Question")
        def lose(target, body, key):
            Wire.reply(wire, target, body, key)
            if key.endswith("-a-0"):
                raise Blocked("Mattermost HTTP 502")
            return key
        with patch.object(wire, "reply", side_effect=lose), patch.object(wire, "recover", wraps=wire.recover) as search:
            b.tick()
            # An outage says nothing about the post. Searching for the older text has to wait.
            search.assert_not_called()
            for _ in range(2):
                b.tick()
        self.assertFalse(b.one("SELECT 1 FROM pending"))
        self.assertEqual(str(wire.out).count("END"), 1)
        self.assertNotIn("Zustellung unklar", str(wire.out))
        self.assertEqual(len(set(wire.out)), len(wire.out))

    def test_changed_approval_releases_the_project_test(self):
        from bridge import signature
        for stage, phase, change in (("test", "blind", "edit_at"), ("blind", "blind", "delete_at"),
                                     ("blind", "stopped", "edit_at")):
            with self.subTest(stage=stage, phase=phase):
                wire = Wire()
                test = dict(command=["cargo", "test"], running=True)
                jobs = [dict(job="turn", seat="a", state="reserved")]
                view = dict(id="room", phase="blind", jobs=jobs, project_test=test)
                b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: view)
                self.addCleanup(b.db.close)
                root = wire.post("Room")
                b.bind(root, "room", signature(wire.get(root)), False)
                msg = wire.post("!glad start 0123456789", root)
                b.handled(msg)
                b.track(wire.get(msg), root, jobs, stage)
                wire.posts[msg][change] = 1
                b.tick()
                self.assertTrue(b.one("SELECT 1 FROM pending"))
                view["project_test"] = dict(command=["cargo", "test"], passed=True, output="ok", summary="")
                view["phase"] = phase
                if stage == "blind" and phase == "blind":
                    b.tick()
                    self.assertTrue(b.one("SELECT 1 FROM pending"))
                    jobs[0]["state"] = "done"
                b.tick()
                self.assertFalse(b.one("SELECT 1 FROM pending"))
                self.assertEqual(len(wire.out), 1)
                self.assertIn("nach dem Senden geändert", wire.out[0][1])

    def test_failed_round_keeps_finished_answers(self):
        wire = Wire()
        first, second, third = jobs = [dict(job=s, seat=s, state="reserved", native=dict(state="started")) for s in "abc"]
        view = dict(id="room", jobs=jobs, deadline=time.time()+60)
        b = Bridge(wire, dict(desktop=False, profiles=["claude:x:low"]*3), ":memory:", lambda *args: view)
        self.addCleanup(b.db.close)
        root = wire.post("!glad chat Question")
        b.tick()
        b.db.execute("UPDATE pending SET jobs=?", (json.dumps(["a", "b", "c"]),))
        first.update(state="done", answer="Answer of a")
        second.update(state="uncertain", failure="timeout")
        b.tick()
        self.assertEqual(str(wire.out).count("Answer of a"), 1)
        # The third participant is still at work.
        self.assertTrue(b.one("SELECT 1 FROM pending"))
        self.assertIn("arbeitet", wire.updates[-1][0])
        self.assertNotIn("nicht mehr reagiert", str(wire.out))
        third.update(state="done", answer="Answer of c")
        b.tick()
        b.tick()
        self.assertFalse(b.one("SELECT 1 FROM pending"))
        for text in ("Answer of a", "Answer of c", "nicht mehr reagiert"):
            self.assertEqual(str(wire.out).count(text), 1, text)

    def test_closed_room_keeps_finished_answers(self):
        for phase in ("decided", "stopped"):
            for stage in ("publish", "blind"):
                with self.subTest(phase=phase, stage=stage):
                    wire = Wire()
                    view = dict(id="room", phase="open" if stage == "publish" else "blind",
                                jobs=[dict(job="a", seat="a", state="reserved")])
                    b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: view)
                    self.addCleanup(b.db.close)
                    wire.post("!glad chat Question")
                    b.tick()
                    self.assertEqual(b.one("SELECT stage FROM pending"), stage)
                    view["phase"] = phase
                    # The engine keeps the answers of a stopped room to itself.
                    view["jobs"][0].update(state="done", **(dict(answer="Finished") if phase == "decided" else {}))
                    b.tick()
                    self.assertFalse(b.one("SELECT 1 FROM pending"))
                    published = phase == "decided" and stage == "publish"
                    self.assertEqual("Finished" in str(wire.out), published)
                    self.assertEqual("unvollständig" in str(wire.out), phase == "stopped")
                    self.assertNotIn("glad reveal", wire.out[-1][1])

    def test_queued_follow_up_survives_a_failed_check(self):
        wire = Wire()
        starts = []
        view = dict(id="room", jobs=[dict(job="first", seat="a", state="reserved")])
        def local(*args):
            if args[0] == "--send-id":
                starts.append(args[1])
                if len(starts) == 2:
                    return dict(view, jobs=[*view["jobs"], *(dict(job="next"+s, seat=s, state="reserved") for s in "ab")])
            return None if args[0] == "correction" else view
        b = Bridge(wire, dict(desktop=False, conversation=True), ":memory:", local)
        self.addCleanup(b.db.close)
        root = wire.post("!glad chat Question")
        b.tick()
        msg = wire.post("And then?", root)
        wire.posts[msg]["create_at"] = b.since+1
        b.tick()
        self.assertIn("nach dieser Runde", wire.out[-1][1])
        view["jobs"][0].update(state="done", answer="Done")
        original = wire.get
        def outage(key):
            if key == msg:
                raise Blocked("Mattermost HTTP 502")
            return original(key)
        for _ in range(2):
            with patch.object(wire, "get", side_effect=outage):
                b.tick()
        self.assertEqual(len(starts), 1)
        b.tick()
        b.tick()
        self.assertEqual(starts, ["mm-"+root, "mm-"+msg])

    def test_a_queued_follow_up_survives_the_switch_to_commands(self):
        sent = []
        view = dict(id="room", jobs=[dict(job="first", seat="a", state="reserved")])
        def local(*args):
            if args[0] == "--send-id":
                sent.append(args[-1])
                return dict(view, jobs=[*view["jobs"], *(dict(job="next"+s, seat=s, state="reserved") for s in "ab")])
            return None if args[0] == "correction" else view
        wire, b, root = self.linked(local)
        wire.post("And then?", root)
        b.tick()
        self.assertIn("nach dieser Runde", wire.out[-1][1])
        b.conversation = False
        view["jobs"][0].update(state="done", answer="Done")
        b.tick()
        self.assertEqual(sent, ["And then?"])

    def test_waiting_question_stays_with_its_round(self):
        for change in ("round", "running", "correction", "older", "stale", None):
            with self.subTest(change=change):
                sent, place = [], {}
                view = dict(id="room", jobs=[dict(job="first", seat="a", state="reserved")])
                saved = [dict(origin="", text="Older")] if change in ("older", "stale") else []
                def local(*args):
                    if args[0] == "queue":
                        if args[1] == "put":
                            place.update(origin=args[-1], job=view["jobs"][-1]["job"])
                            return dict(queued=True)
                        if not place:
                            return None
                        ready = not place.get("dropped") and place["job"] == view["jobs"][-1]["job"]
                        if ready and view["jobs"][-1]["state"] != "done":
                            return dict(waiting=True)
                        turn = dict(origin=place["origin"], ready=ready)
                        if args[1] == "take":
                            place.clear()
                        return turn
                    if args[0] == "correction" and change == "stale":
                        raise Blocked("The correction belongs to an earlier answer")
                    if args[0] == "--send-id":
                        sent.append(args)
                        return dict(view, jobs=[dict(job="new"+s, seat=s, state="reserved") for s in "ab"])
                    return (saved[0] if saved else None) if args[0] == "correction" else view
                wire, b, root = self.linked(local)
                reach = b.call
                b.call = lambda *args, **options: (local if args[0] == "queue" else reach)(*args, **options)
                msg = wire.post("And then?", root)
                b.tick()
                view["jobs"][0].update(state="done", answer="Done")
                original = wire.get
                def outage(key):
                    if key == msg:
                        # Meanwhile the owner goes on at the terminal.
                        if change in ("round", "running"):
                            state = "reserved" if change == "running" else "done"
                            view["jobs"].append(dict(job="desktop", seat="a", state=state, answer="Other"))
                        elif change == "correction":
                            saved.append(dict(origin="", text="Correct"))
                            if place:
                                place["dropped"] = True
                        raise Blocked("Mattermost HTTP 502")
                    return original(key)
                with patch.object(wire, "get", side_effect=outage):
                    b.tick()
                if change == "correction":
                    saved.clear()
                b.tick()
                self.assertEqual(len(sent), 0 if change in ("round", "running", "correction") else 1)
                self.assertFalse(place)

    def linked(self, call, **cfg):
        wire = Wire()
        b = Bridge(wire, dict(desktop=False, conversation=True, **cfg), ":memory:", call)
        self.addCleanup(b.db.close)
        root = wire.post("Room")
        b.handled(root)
        b.bind(root, "room", bridge_module.signature(wire.get(root)), False)
        b.since = 0
        return wire, b, root

    def test_an_answer_counts_as_published_once_every_part_arrived(self):
        import addressing
        wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[]))
        job = dict(job="one", seat="a", state="done", answer="Long answer")
        b.db.execute("INSERT INTO outbox VALUES('parts-msg-one-0','post')")
        # An older bridge kept neither the parts nor a record of the last one.
        self.assertTrue(addressing.published(b, job))
        self.assertFalse(addressing.published(b, dict(job, delivery_status="held")))
        b.db.execute("INSERT INTO drafts VALUES('msg-one','msg','[]')")
        self.assertFalse(addressing.published(b, job))
        b.db.execute("INSERT INTO outbox VALUES('parts-msg-one-4000',NULL)")
        b.db.execute("DELETE FROM drafts")
        self.assertFalse(addressing.published(b, job))
        b.db.execute("UPDATE outbox SET receipt='last'")
        b.db.execute("INSERT INTO drafts VALUES('msg-one','msg','[]')")
        b.db.execute("INSERT INTO outbox VALUES('complete-msg-one','last')")
        self.assertTrue(addressing.published(b, job))

    def test_status_keeps_private_failures_out(self):
        jobs = [dict(job=s, seat=s, state="done", omission="missing", shared=s == "b",
                     provider_message="secret of "+s) for s in "ab"]
        info = dict(checkpoint="c", remaining=3, deadline=now()//1000+120, step="pass", phase="open", paused=False, revision="r")
        notices = [dict(job=s, seat=s, provider="claude", window="seven_day", status="rejected", reset_utc="reset of "+s) for s in "ab"]
        for seat in "ab":
            armed = dict(job=seat, seat=seat, profile="profile of "+seat, local="10:00", utc="09:00")
            wire, b, root = self.linked(lambda *args: info if args[0] == "progress" else None if args[0] == "correction" else
                                        dict(id="room", jobs=jobs, current_limits=notices, continuation=armed))
            wire.post("!glad status", root)
            b.tick()
            for private in ("secret of ", "reset of "):
                self.assertIn(private+"b", wire.out[-1][1])
                self.assertNotIn(private+"a", wire.out[-1][1])
            self.assertEqual("profile of" in wire.out[-1][1], seat == "b")

    def limited(self):
        """A round in order whose first participant hit a usage limit. The second one waits."""
        jobs = [dict(job="one", seat="a", state="done", omission="missing", failure="usage_limit", question="Why?",
                     not_sent=dict(provider="claude", host="test")), dict(job="two", seat="b", state="ready", question="Why?")]
        view = dict(id="room", jobs=jobs, deadline=time.time()+60)
        wire, b, root = self.linked(lambda *args: view if args[1] == "room" else dict(id=args[1], jobs=[]))
        question = wire.post("Why?", root)
        b.handled(question)
        b.track(wire.get(question), root, jobs, "publish")
        b.tick()
        b.tick()
        self.assertEqual(str(wire.out).count("Kein automatischer Neustart"), 1)
        self.assertIsNone(b.busy("room", view))
        return wire, b, root, question, view

    def repeat(self, view, **new):
        view["jobs"][0].update(repeated=True, repeated_by="three")
        view["jobs"].append(dict(job="three", seat="a", question="Why?", **new))

    def test_a_repeated_question_answers_in_its_thread(self):
        """The engine asks once more after a usage limit. The answers belong to the original message."""
        for changed in (False, True):
            with self.subTest(changed=changed):
                wire, b, root, question, view = self.limited()
                if changed:
                    wire.posts[question]["edit_at"] = now()
                self.repeat(view, state="done", answer="Late answer")
                b.tick()
                view["jobs"][1].update(state="done", answer="Waiting answer")
                for _ in range(3):
                    b.tick()
                for answer in ("Late answer", "Waiting answer"):
                    self.assertEqual(str(wire.out).count(answer), int(not changed))
                self.assertFalse(b.one("SELECT 1 FROM pending"))
                self.assertEqual(str(wire.out).count("Kein automatischer Neustart"), 1)

    def test_an_answer_after_two_repeats_arrives_in_a_decided_room(self):
        wire, b, root, question, view = self.limited()
        # Another participant asked the same in between. That answer belongs to no repeat.
        view["jobs"].append(dict(job="other", seat="a", question="Why?", state="done", answer="Other answer"))
        self.repeat(view, state="done", omission="missing", failure="usage_limit", repeated=True, repeated_by="four")
        view["jobs"].append(dict(job="four", seat="a", question="Why?", state="done", answer="Late answer"))
        view["phase"] = "decided"
        for _ in range(3):
            b.tick()
        self.assertEqual((str(wire.out).count("Late answer"), str(wire.out).count("Other answer")), (1, 0), wire.out)
        self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_a_git_conversation_gets_the_repeat_of_its_opening(self):
        wire, b, root, question, view = self.limited()
        view["material"] = dict(purpose="review", opening="ordered")
        b.tick()
        self.repeat(view, state="done", answer="Late answer")
        for _ in range(3):
            b.tick()
        self.assertEqual(str(wire.out).count("Late answer"), 1)

    def test_a_repeated_question_that_cannot_start_or_fails_again_is_told_once(self):
        for new, reason, told in ((dict(state="ready"), "Could not start: checkout", "Fortsetzung abgesagt"),
                                  (dict(state="done", omission="missing", not_sent=dict(provider="claude", host="here")),
                                   None, "claude auf here")):
            with self.subTest(told=told):
                wire, b, root, question, view = self.limited()
                self.repeat(view, **new)
                view["continuation_reason"] = reason
                for _ in range(3):
                    b.tick()
                self.assertEqual(str(wire.out).count(told), 1, wire.out)
                self.assertIsNone(b.busy("room", view))

    def test_a_repeated_question_gives_way_to_another_room(self):
        wire, b, root, question, view = self.limited()
        wire.post("!glad back", root)
        b.tick()
        self.assertIn("Kein übergeordnetes Gespräch", wire.out[-1][1])
        b.db.execute("INSERT INTO review_threads VALUES(?,'review')", (root,))
        b.tick()
        self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_a_repeated_question_ends_with_its_room(self):
        wire, b, root, question, view = self.limited()
        view["phase"] = "decided"
        b.tick()
        self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_an_expired_room_waits_only_for_a_planned_repeat(self):
        wire, b, root, question, view = self.limited()
        view.update(deadline=time.time()-1, continuation=dict(job="one"))
        b.tick()
        self.assertTrue(b.one("SELECT 1 FROM pending"))
        del view["continuation"]
        view["jobs"].append(dict(job="last", seat="b", state="waiting", question="Why?"))
        b.db.execute("UPDATE pending SET jobs=?", (json.dumps(["one", "two", "last"]),))
        b.tick()
        b.tick()
        self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_a_repeat_that_finished_meanwhile_is_posted(self):
        for ended in (dict(deadline=time.time()-1), dict(phase="decided")):
            with self.subTest(ended=ended):
                wire, b, root, question, view = self.limited()
                self.repeat(view, state="done", answer="Late answer")
                view.update(ended)
                for _ in range(3):
                    b.tick()
                self.assertEqual(str(wire.out).count("Late answer"), 1)
                self.assertFalse(b.one("SELECT 1 FROM pending"))

    def blind(self, *jobs):
        """A review whose opinions stay hidden until the reveal."""
        jobs = [dict(job=s+"1", seat=s, question="Check", **job) for s, job in zip("ab", jobs)]
        view = dict(id="room", jobs=jobs, phase="blind", deadline=time.time()+60,
                    material=dict(purpose="review", opening="independent"))
        def call(*args):
            if args[0] == "reveal":
                view["phase"] = "open"
            return view
        wire, b, root = self.linked(call)
        b.track(wire.get(root), root, jobs, "blind")
        b.send(root, "notice-"+root, "Started")
        b.tick()
        return wire, b, root, view

    def test_a_blind_review_waits_for_the_repeat_after_a_limit(self):
        for ending in ("answer", "revealed", "expired"):
            with self.subTest(ending=ending):
                wire, b, root, view = self.blind(
                    dict(state="done", omission="missing", failure="usage_limit", not_sent=dict(provider="claude", host="test")),
                    dict(state="done", answer="Opinion of B"))
                b.tick()
                self.assertEqual(str(wire.out).count("Kein automatischer Neustart"), 1)
                self.assertIsNone(b.busy("room", view))
                if ending == "expired":
                    view["deadline"] = 1
                else:
                    if ending == "revealed":
                        view["phase"] = "open"
                    view["jobs"][0]["repeated"] = True
                    view["jobs"].append(dict(job="a2", seat="a", question="Check", repeat=True, state="reserved"))
                    b.tick()
                    self.assertNotIn("abgeschlossen", str(wire.out))
                    view["jobs"][-1].update(state="done", answer="Opinion of A")
                for _ in range(3):
                    b.tick()
                self.assertEqual(str(wire.out).count("Bewertung abgeschlossen"), int(ending == "answer"))
                self.assertNotIn("Opinion of", str(wire.out))
                self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_a_reveal_completes_the_status_of_its_review(self):
        wire, b, root, view = self.blind(dict(state="done", answer="Opinion of A"), dict(state="done", omission="missing", failure="empty"))
        self.assertIn("!glad reveal", wire.cards["notice-"+root]["message"])
        wire.post("!glad reveal", root)
        b.tick()
        b.tick()
        self.assertIn("Opinion of A", str(wire.out))
        self.assertNotIn("!glad reveal", wire.cards["notice-"+root]["message"])

    def test_a_reveal_completes_the_status_after_a_repeat(self):
        wire, b, root, view = self.blind(
            dict(state="done", omission="missing", failure="usage_limit", not_sent=dict(provider="claude", host="test")),
            dict(state="done", omission="missing", failure="empty"))
        b.tick()
        view["jobs"][0].update(repeated=True, not_sent=None)
        view["jobs"].append(dict(job="a2", seat="a", question="Check", repeat=True, state="done", answer="Opinion of A"))
        for _ in range(3):
            b.tick()
        self.assertIn("!glad reveal", wire.cards["notice-"+root]["message"])
        wire.post("!glad reveal", root)
        b.tick()
        b.tick()
        self.assertIn("Opinion of A", str(wire.out))
        self.assertNotIn("!glad reveal", wire.cards["notice-"+root]["message"])

    def test_a_review_without_answers_says_so(self):
        wire, b, root, view = self.blind(*[dict(state="done", omission="missing", failure="empty")]*2)
        self.assertIn("ohne Antwort beendet", str(wire.out))
        self.assertNotIn("abgeschlossen", str(wire.out))
        self.assertNotIn("Meinungen aufdecken", wire.cards["notice-"+root]["message"])

    def test_an_answer_cut_off_by_an_edit_takes_no_quote(self):
        import addressing
        job = dict(job="one", seat="a", state="done", answer="Long answer. "*3000)
        wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[job]))
        question = wire.post("Why?", root)
        b.handled(question)
        b.track(wire.get(question), root, [job], "publish")
        def reply(*args):
            receipt = Wire.reply(wire, *args)
            if args[2].startswith("parts-"):
                wire.posts[question]["edit_at"] = now()
            return receipt
        with patch.object(wire, "reply", side_effect=reply):
            b.tick()
        b.tick()
        self.assertEqual(b.one("SELECT count(*) FROM outbox WHERE id LIKE 'parts-%'"), 1)
        self.assertFalse(b.one("SELECT 1 FROM pending"))
        self.assertFalse(addressing.published(b, job))

    def test_a_running_session_still_answers_after_a_failure(self):
        jobs = [dict(job="a", seat="a", state="uncertain"), dict(job="b", seat="b", state="ready")]
        view = dict(id="room", jobs=jobs, deadline=time.time()+60,
                    participants=[dict(seat="a", label="A"), dict(seat="b", label="B", session=True, listening=True)])
        wire, b, root = self.linked(lambda *args: view)
        b.track(wire.get(root), root, jobs, "publish")
        b.tick()
        jobs[1].update(state="done", answer="From the session")
        b.tick()
        self.assertIn("From the session", str(wire.out))

    def test_a_failed_start_keeps_the_answers_of_the_others(self):
        jobs = [dict(job="a", seat="a", state="reserved"), dict(job="b", seat="b", state="ready")]
        first = dict(job="first", seat="a", state="done", answer="First")
        view = dict(id="room", jobs=[first], deadline=time.time()+60, can=dict(ask="ok", ask_one="ok", queue="ok",
                    record="ok", continue_="ok", reveal="revealed", interrupt="ok", edit="ok", unrequest="no"))
        def call(*args):
            if args[0] == "--send-id":
                view["jobs"] = [first, *jobs]
                return dict(view, notice="Saved. Check turns before retrying. No client")
            return None if args[0] == "correction" else view
        wire, b, root = self.linked(call)
        wire.post("!glad next And then?", root)
        b.tick()
        jobs[0].update(state="done", answer="Answer of a")
        jobs[1].update(state="uncertain")
        b.tick()
        b.tick()
        self.assertEqual(str(wire.out).count("Answer of a"), 1)
        self.assertEqual(sum("Start unklar" in text for _, text in wire.out), 1)

    def test_an_unsent_one_off_request_is_no_uncertain_delivery(self):
        first = dict(job="first", seat="a", state="done", answer="First")
        voice = dict(job="v", seat="a", state="ready", voice=dict(kind="moderate", profile="claude:fixture:low"), login_required=True,
                     not_sent=dict(provider="claude", host="fixture"))
        view = dict(id="room", jobs=[first, voice], deadline=time.time()+60)
        view["reason"] = "not_sent"
        wire, b, root = self.linked(lambda *args: None if args[0] == "correction" else view)
        post = wire.post("Please moderate", root)
        b.handled(post)
        b.track(wire.get(post), root, [voice], "next")
        b.tick()
        text = str(wire.out)
        self.assertIn("Nicht gesendet", text)
        self.assertIn("!glad unrequest", text)
        self.assertNotIn("unklar", text)
        view["can"] = dict.fromkeys(("ask", "ask_one", "queue", "record", "continue_", "reveal", "interrupt", "edit", "unrequest"), "ok")
        b.checkpoint = lambda data: ""
        wire.post("!glad status", root)
        b.tick()
        text = wire.out[-1][1]
        self.assertIn("Nicht gesendet", text)
        self.assertIn("!glad unrequest", text)
        self.assertNotIn("unklar", text)

    def test_context_names_the_session_and_the_order(self):
        jobs = [dict(job=s, seat=s, state="done", answer="x", discussion=dict(summary="Together")) for s in "ab"]
        view = dict(id="room", jobs=jobs, material=dict(purpose="chat", opening="ordered", project_revision="a"*40),
                    participants=[dict(seat="a", label="A", session=True, listening=True), dict(seat="b", label="B")])
        wire, b, root = self.linked(lambda *args: view)
        detail, _ = b.context("room", detailed=True)
        self.assertIn(bridge_module.t("Session"), detail)
        self.assertNotIn("claude:fixture:low", detail)
        self.assertIn("gleichzeitig geantwortet", detail)
        for job in jobs:
            job["discussion"]["summary"] = "Round robin"
        self.assertNotIn("gleichzeitig geantwortet", b.context("room", detailed=True)[0])

    def test_a_correction_stays_when_its_thread_is_unknown(self):
        calls = []
        def call(*args):
            calls.append(args[:2])
            if args[:2] == ("correction", "show"):
                raise Blocked("Check local engine and turn state")
            return dict(id="room", jobs=[])
        wire, b, root = self.linked(call)
        wire.post("!glad discard", root)
        b.tick()
        self.assertNotIn(("correction", "discard"), calls)
        self.assertIn(("correction", "show"), calls)

    def test_an_old_stop_does_not_close_a_refreshed_room(self):
        for refreshed in (False, True):
            with self.subTest(refreshed=refreshed):
                calls = []
                def call(*args):
                    calls.append(args[0])
                    return dict(id="room", jobs=[dict(job="a", seat="a", state="done")])
                wire, b, root = self.linked(call)
                stop = wire.post("!glad stop", root)
                wire.posts[root].update(message="Edited", edit_at=now())
                if refreshed:
                    b.db.execute("INSERT INTO edits VALUES(?,?,?)", (root, root, now()+1000))
                b.incoming(wire.get(stop))
                self.assertEqual("stop" in calls, not refreshed)

    def test_an_engine_timeout_is_reported_in_the_thread(self):
        def call(*args):
            if args[0] == "tally":
                raise sp.TimeoutExpired("gladsheim", 40)
            return dict(id="room", jobs=[])
        wire, b, root = self.linked(call)
        wire.post("!glad tally", root)
        b.tick()
        b.tick()
        self.assertIn("Nicht bestätigt", str(wire.out))

    def test_a_question_about_a_quote_goes_to_its_participant(self):
        import addressing
        pin = dict(room="room", source="one", seat="a", paragraph=1, after="one", material="argument", question="")
        for question in ("Does https://github.com/acme/demo contradict that claim?", "Why?"):
            with self.subTest(question=question):
                sent = []
                def call(*args):
                    if args[0] == "--send-id":
                        sent.append(args)
                    return dict(id="room", jobs=[dict(job="one", seat="a", state="done", answer="x")]
                                + [dict(job="two", seat="a", state="reserved")]*len(sent))
                wire, b, root = self.linked(call, projects={"app": dict(path=str(Path.cwd()), revision="a"*40, github="acme/demo")})
                # An earlier request for a project without access must not answer for the quote.
                b.db.execute("INSERT INTO proposals VALUES(?,?)", (root, json.dumps(dict(origin=root, unavailable=True))))
                with patch.object(b, "quoted", return_value="active"), patch.object(addressing, "request", return_value=pin):
                    wire.post(question, root)
                    b.tick()
                self.assertEqual([args[-1] for args in sent], [question], wire.out)
                self.assertIn("check", sent[0])

    def test_answers_that_arrive_with_an_interrupt_or_stop_are_posted(self):
        for command, lost in (("interrupt", False), ("stop", False), ("terminal", False), ("interrupt", True), ("stop", True)):
            with self.subTest(command=command, lost=lost):
                jobs = [dict(job="a", seat="a", state="reserved"), dict(job="b", seat="b", state="reserved")]
                view = dict(id="room", jobs=jobs)
                def call(*args):
                    if args[0] == command:
                        jobs[0].update(state="done", answer="Just finished")
                        jobs[1].update(state="uncertain")
                        if command == "stop":
                            view["phase"] = "stopped"
                    return json.loads(json.dumps(view))
                wire, b, root = self.linked(call)
                b.track(wire.get(root), root, jobs, "publish")
                if command == "terminal":
                    jobs[0].update(state="done", answer="Just finished")
                    view["phase"] = "stopped"
                else:
                    wire.post("!glad "+command, root)
                if lost:
                    with patch.object(b, "deliver", side_effect=Blocked("Audience unknown")):
                        b.tick()
                b.tick()
                self.assertEqual(str(wire.out).count("Just finished"), 1)
                self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_a_message_edited_after_sending_is_named_once(self):
        jobs = [dict(job="a", seat="a", state="reserved")]
        wire, b, root = self.linked(lambda *args: dict(id="room", phase="open", jobs=jobs))
        question = wire.post("Why?", root)
        b.handled(question)
        b.track(wire.get(question), root, jobs, "publish")
        wire.posts[question].update(message="Why not?", edit_at=now())
        jobs[0].update(state="done", answer="Because")
        for _ in range(3):
            b.tick()
        self.assertNotIn("Because", str(wire.out))
        self.assertEqual(str(wire.out).count("gladsheim-room show room"), 1)

    def test_a_deleted_opening_post_is_named_in_the_log(self):
        jobs = [dict(job="a", seat="a", state="done", answer="Because")]
        wire, b, root = self.linked(lambda *args: dict(id="room", phase="open", jobs=jobs))
        b.track(wire.get(root), root, jobs, "publish")
        wire.posts[root].update(delete_at=now())
        wire.check_reply = lambda root, readers=None: wire.get(root)
        log = io.StringIO()
        with contextlib.redirect_stderr(log):
            b.tick()
        self.assertIn("changed or deleted", log.getvalue())
        self.assertFalse(wire.out)

    def test_a_second_bridge_on_the_same_state_does_not_start(self):
        with tempfile.TemporaryDirectory() as home:
            config = Path(home, "room.json")
            config.write_text('{"language":"de"}')
            state = Path(home, "bridge.db")
            import fcntl
            with open(f"{state}.lock", "w") as held:
                fcntl.flock(held, fcntl.LOCK_EX)
                with patch.object(bridge_module, "Channel"), patch.object(sys, "argv", ["bridge.py", str(config), str(state), "x"]):
                    self.assertRaisesRegex(SystemExit, "Another bridge", bridge_module.main)
            self.assertFalse(state.exists())

    def test_pass_after_the_room_stopped(self):
        calls = []
        def call(*args):
            calls.append(args)
            return dict(id="room", phase="stopped", jobs=[dict(job="a", seat="a", state="uncertain")])
        wire, b, root = self.linked(call)
        wire.post("!glad pass A", root)
        b.tick()
        self.assertIn(("pass", "a"), calls)
        self.assertNotIn("!glad resume", wire.out[-1][1])

    def test_a_round_cut_off_by_the_engine_shows_the_way_out(self):
        jobs = [dict(job="one", seat="a", state="uncertain"), dict(job="two", seat="b", state="ready"),
                dict(job="three", seat="c", state="waiting")]
        view = dict(id="room", phase="open", paused=True, jobs=jobs, checkpoint="c", remaining=3, step="next",
                    deadline=now()//1000+120, revision="r")
        def call(*args):
            if args[0] in ("pass", "resume") and jobs[0]["state"] == "uncertain":
                raise Blocked("client may still run")
            if args[0] == "correction":
                return None
            return json.loads(json.dumps(view))
        wire, b, root = self.linked(call)
        def said(text):
            before = len(wire.out)
            wire.post(text, root)
            b.tick()
            return " ".join(str(x) for x in wire.out[before:])
        self.assertIn("gladsheim-room recover one --ended", said("!glad pass A"))
        self.assertIn("!glad pass A", said("!glad resume"))
        jobs[0]["state"] = "done"
        view["paused"] = False
        self.assertIn("gestartet: B, C", said("!glad status"))
        view["paused"] = True
        self.assertNotIn("Noch nicht gestartet", said("!glad status"))
        view["paused"] = False
        jobs[0]["state"] = "reserved"
        self.assertNotIn("Noch nicht gestartet", said("!glad status"))
        for job in jobs:
            job["state"] = "done"
        self.assertNotIn("Noch nicht gestartet", said("!glad status"))

    def test_an_old_limit_does_not_hide_a_held_assignment(self):
        calls = []
        def call(*args):
            calls.append(args)
            if args == ("work", "room", "status"):
                return dict(state="held", result=dict(limit_job="w"))
            if args[0] == "work":
                return dict(continuation=dict(job="w", step=2, profile="claude:x:low", local="10:00", utc="09:00"))
            return dict(id="room", phase="decided", jobs=[dict(job="a", seat="a", state="done")], current_limits=[dict(status="rejected")])
        wire, b, root = self.linked(call)
        wire.post("!glad resume at reset", root)
        b.tick()
        self.assertIn(("work", "room", "resume", "--at-reset"), calls)
        self.assertNotIn(("resume", "room", "--at-reset"), calls)

    def test_inbox_and_board_keep_a_room_whose_opening_thread_moved_on(self):
        def call(*args):
            if args[0] == "due-rooms":
                return []
            if args[0] == "board":
                boards.append(args[1:])
                return dict(waiting=[], running=[], finished=[], more=0)
            return dict(items=[dict(kind="reveal", room="Room "+args[1], age=1)])
        boards = []
        wire, b, root = self.linked(call)
        for text in ("Follow-up", "Later follow-up"):
            alias = wire.post(text)
            b.db.execute("INSERT INTO links VALUES(?,?,?)", (alias, root, bridge_module.signature(wire.get(alias))))
        self.assertEqual(b.pending_threads(1).count("Room room"), 1)
        b.db.execute("INSERT INTO review_threads VALUES(?,'other')", (root,))
        text = b.pending_threads(1)
        self.assertEqual((text.count("Room room"), text.count("Room other")), (1, 1))
        self.assertIn(wire.permalink(alias), text)
        b.board_text()
        self.assertEqual(sorted(boards[-1][-2:]), ["other", "room"])

    def test_checkpoint_steps_are_readable(self):
        info = dict(checkpoint="c", remaining=3, deadline=now()//1000, phase="open", paused=False, revision="r")
        for step, shown in (("decision", "beschlossen"), ("extend +20 turns +0 hours", "verlängert (+20 Antworten, +0 h)"),
                            ("interrupt", "Runde unterbrochen"), ("P2 confirmed", "P2 bestätigt"),
                            ("claimed", "Antwort läuft"), ("role advice", "offen")):
            with self.subTest(step=step):
                line = Bridge.checkpoint(dict(info, step=step)).splitlines()[0]
                self.assertIn(shown, line)
                self.assertNotIn(step, line)

    def test_commands_in_a_deleted_room_say_so(self):
        def call(*args):
            error = Blocked("Check local engine and turn state")
            error.detail = "This room was deleted."
            raise error
        for text in ("!glad stop", "ok"):
            with self.subTest(text=text):
                wire, b, root = self.linked(call)
                wire.post(text, root)
                b.tick()
                self.assertIn("gelöscht", wire.out[-1][1])

    def test_export_ignores_the_audience_of_a_refused_turn(self):
        for private in (False, True):
            with self.subTest(private=private):
                jobs = [dict(job="a1", seat="a", state="done", omission="missing", shared=False, repeated=True),
                        dict(job="a2", seat="a", state="done", answer="Late", shared=not private, repeat=True)]
                wire, b, root = self.linked(lambda *args: dict(text="Record", secrets=None) if args[0] == "export" else
                                            dict(id="room", jobs=jobs, phase="decided"))
                wire.post("!glad export", root)
                b.tick()
                self.assertEqual("private Beiträge" in str(wire.out), private, wire.out)
                self.assertEqual("Record" in str(wire.out), not private, wire.out)

    def test_help_and_reset_show_what_applies(self):
        state = lambda hours: dict(profiles={"a": "claude:x:low"}, limits=dict(turns=12, hours=hours))
        wire = Wire()
        b = Bridge(wire, dict(desktop=False, projects={"app": dict(path=str(Path.cwd()), revision="a"*40)}), ":memory:",
                   lambda *args: dict(sources=[]))
        self.addCleanup(b.db.close)
        b.incoming(wire.get(wire.post("!glad help")))
        self.assertIn("claude:fixture:low", wire.out[-1][1])
        with patch.object(b, "call", return_value=dict(approve="0123456789", project=state(2), home=state(24))):
            b.incoming(wire.get(wire.post("!glad defaults reset app")))
        self.assertIn("2 Stunden", wire.out[-1][1])
        self.assertIn("24 Stunden", wire.out[-1][1])

    def test_the_manual_needs_no_valid_defaults(self):
        wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[]))
        with patch.object(b, "defaults", side_effect=Blocked("Two participants need two turns")):
            for text, manual in (("!glad help all", True), ("!glad defaults", False)):
                b.incoming(wire.get(wire.post(text)))
                self.assertIn("Vorgaben nicht verfügbar", str(wire.out[-3:]))
                self.assertEqual("!glad tally" in str(wire.out[-3:]), manual)
                wire.out.clear()

    def test_a_guide_works_with_a_running_session(self):
        plans = []
        def call(*args):
            if args[0] == "rounds":
                plans.append(args)
                return dict(status="already discussed")
            return dict(id="room", jobs=[], participants=[dict(seat="a"), dict(seat="b", session=True, listening=True)],
                        launch=dict(pair=["claude:fixture:low", None], source="home", turns=12, hours=24))
        wire, b, root = self.linked(call)
        wire.post("!glad guide Checklist", root)
        b.tick()
        self.assertEqual(plans[0].count("claude:fixture:low"), 2, wire.out)

    def test_a_guide_shows_the_masked_question(self):
        plan = dict(approve="0123456789ab", path=[], max_turns=1, questions=["Use password=x"], shown=dict(path=[], questions=["Use [removed]"]),
                    secrets=dict(count=1, places=[], committed=False))
        wire, b, root = self.linked(lambda *args: plan if args[0] == "rounds" else dict(id="room", jobs=[]))
        wire.post("!glad guide Checklist", root)
        b.tick()
        self.assertIn("Use [removed]", wire.out[-1][1])
        self.assertNotIn("password=x", str(wire.out))

    def test_a_follow_up_without_turns_names_the_budget(self):
        wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[dict(job="a", seat="a", state="reserved")]))
        original = b.call
        b.call = lambda *args, **options: (dict(queued=False, reason="budget") if args[:2] == ("queue", "put")
                                           else original(*args, **options))
        wire.post("And then?", root)
        b.tick()
        self.assertIn("Zu wenige Antworten übrig", wire.out[-1][1])

    def test_a_recheck_names_what_is_missing_on_the_host(self):
        def call(*args):
            if "--approve" in args:
                raise PreparationFailed(dict(host="test", directory="/work", kind="space"))
            return dict(approve="0123456789ab", reviewer="a", turns=1)
        wire, b, root = self.linked(call)
        text = "P1 B criterion Test now 0123456789"
        msg = wire.post("!glad recheck "+text, root)
        notes = []
        b.recheck(wire.get(msg), root, msg, "room", ["a","b"], text, False, notes.append)
        self.assertIn("**test**", notes[-1])

    def test_a_refused_verdict_names_the_reason(self):
        reason = "P1 was reported on this commit. Commit the fix"
        def call(*args):
            if args[0] == "resolve":
                error = Blocked("Check local engine and turn state")
                error.detail = reason
                raise error
            if args[0] == "waiting":
                return dict(items=[])
            return dict(id="room", jobs=[])
        wire, b, root = self.linked(call)
        with patch.object(b, "point_guard", return_value="guard"):
            wire.post("!glad fixed P1 | Done", root)
            b.tick()
            self.assertIn(reason, wire.out[-1][1])
            reason = "Evidence changed. Open the point again."
            wire.post("!glad fixed P1 | Done", root)
            b.tick()
        self.assertIn("aktuellen Stand prüfen", wire.out[-1][1])

    def test_a_review_waits_for_a_started_question_among_participants(self):
        import projects
        for state, busy in (("ready", False), ("reserved", True), ("done", True)):
            with self.subTest(state=state):
                job = dict(job="q", seat="b", asked_by="a", state=state, **(dict(answer="x") if state == "done" else {}))
                wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[job]))
                b.track(wire.get(root), root, [job], "asked")
                said = []
                post = wire.get(wire.post("!glad start code", root))
                projects.prepare(b, post, root, "room", "start", "code", said.append, bridge_module.signature)
                self.assertEqual("Runde läuft" in said[-1], busy, said)

    def selected(self, call=None, **cfg):
        """A project selected with a check mark in the thread of an existing conversation."""
        wire, b, root = self.linked(call or (lambda *args: dict(sources=[]) if args[0] == "source" else
                                             dict(id="room", jobs=[dict(job="one", seat="a", state="done", answer="x")])),
                                    projects={"app": dict(path=str(Path.cwd()), revision="a"*40)}, **cfg)
        card = "notice-"+wire.post("!glad context app", root)
        b.tick()
        wire.votes[card] = now()
        b.tick()
        self.assertIn("ausgewählt", wire.out[-1][1])
        return wire, b, root

    def test_the_first_question_of_a_selection_is_kept_with_its_room(self):
        wire, b, root = self.selected()
        question = wire.post("Is the installer safe?", root)
        with patch.object(b, "open_room", return_value=dict(id="new", jobs=[dict(job=s, seat=s, state="reserved") for s in "ab"])):
            b.tick()
        self.assertEqual(b.db.execute("SELECT root,post,stamp FROM questions WHERE room='new'").fetchone(),
                         (root, question, bridge_module.signature(wire.get(question))))

    def test_an_expired_selection_frees_the_conversation(self):
        import projects
        for own in (False, True):
            with self.subTest(own=own):
                wire, b, root = self.selected()
                if own:  # The message with the selection is the first post of its thread.
                    b.db.execute("UPDATE proposals SET data=json_set(data,'$.origin',root)")
                self.assertEqual(projects.reply_action(b, root, "And then?"), "use")
                b.db.execute("DELETE FROM previews")
                self.assertEqual(projects.reply_action(b, root, "And then?"), "next")
                self.assertFalse(b.one("SELECT 1 FROM proposals"))

    def test_a_deleted_selection_ends_with_an_answer(self):
        import projects
        wire, b, root = self.selected()
        origin = json.loads(b.one("SELECT data FROM proposals"))["origin"]
        wire.posts[origin]["delete_at"] = now()
        said = []
        question = wire.get(wire.post("Is the installer safe?", root))
        projects.prepare(b, question, root, "room", "use", question["message"], said.append, bridge_module.signature)
        self.assertIn("nicht gesendet", said[-1])
        self.assertFalse(b.one("SELECT 1 FROM proposals"))

    def test_an_approval_needs_the_current_source_list(self):
        import projects
        for state in ("listed", "removed", "unknown"):
            with self.subTest(state=state):
                listed = [dict(name="app", path=str(Path.cwd()), revision="a"*40)]
                def call(*args, **_):
                    if args[0] == "source":
                        if listed is None:
                            raise Blocked("Check local engine and turn state")
                        return dict(sources=listed)
                    return dict(id="room", jobs=[dict(job="one", seat="a", state="done", answer="x")])
                wire = Wire()
                b = Bridge(wire, dict(desktop=False), ":memory:", call)
                self.addCleanup(b.db.close)
                import sources
                sources.refresh(b)
                root = wire.post("!glad source app Review this")
                b.tick()
                code = b.one("SELECT code FROM previews")
                listed = dict(listed=listed, removed=[], unknown=None)[state]
                approved = projects.prepare(b, wire.get(wire.post("!glad start "+code, root)), root, None, "start", code,
                                            Mock(), bridge_module.signature)
                self.assertEqual(bool(approved), state == "listed")

    def test_criteria_need_a_template(self):
        wire = Wire()
        b = Bridge(wire, dict(desktop=False, projects={"app": dict(path=str(Path.cwd()), revision="a"*40)}), ":memory:",
                   lambda *args: dict(sources=[]))
        self.addCleanup(b.db.close)
        wire.post('!glad source app --criteria "Tests pass" Is this ready?')
        b.tick()
        self.assertIn("--template", wire.out[-1][1])
        self.assertFalse(b.one("SELECT 1 FROM previews"))

    def test_a_wrong_base_is_named_with_attached_sources(self):
        import projects
        for detail, shown in (("Choose an older base", "Basis"), ("Attached source unavailable", "GitHub-Issues"), ("", "GitHub-Issues")):
            with self.subTest(detail=detail):
                wire = Wire()
                b = Bridge(wire, dict(desktop=False, projects={"app": dict(path=str(Path.cwd()), revision="a"*40)}), ":memory:",
                           lambda *args: dict(sources=[]))
                self.addCleanup(b.db.close)
                error = Blocked("Check local engine and turn state")
                error.detail = detail
                wire.post("!glad source app --issue https://github.com/org/tool/issues/3 --base mian Does this fix it?")
                with patch.object(projects, "preview", side_effect=error):
                    b.tick()
                self.assertIn(shown, wire.out[-1][1])

    def test_cancel_tells_what_happened_to_a_source(self):
        import sources
        with tempfile.TemporaryDirectory() as tmp:
            for state in ("card", "running", "finished"):
                with self.subTest(state=state):
                    wire = Wire()
                    b = Bridge(wire, dict(desktop=False), Path(tmp)/state, lambda *args: dict(sources=[]))
                    self.addCleanup(b.db.close)
                    root = wire.post("!glad repo add app https://example.invalid/app.git")
                    b.handled(root)
                    if state == "card":
                        b.db.execute("INSERT INTO source_previews VALUES('card',?,'[]',?,0)", (root, now()))
                    else:
                        b.db.execute("INSERT INTO source_jobs VALUES('job',?,'[\"add\",\"app\"]',42,?,0,'token','source')",
                                     (root, time.time()))
                    if state == "finished":
                        (sources.jobs_dir(b)/"job.json").write_text(json.dumps(dict(data=dict(source=dict(
                            name="app", revision="a"*40, remote="r", pinned=None, branch="main", newer=False)))))
                    wire.post("!glad cancel", root)
                    with patch("sources.running", return_value=state == "running"), patch("sources.stop", return_value=True):
                        b.incoming(wire.get(list(wire.posts)[-1]))
                        sources.poll(b)
                    self.assertIn({"card": "Quellenvorschau verworfen", "running": "Download beendet",
                                   "finished": "app"}[state], wire.out[-1][1])

    def test_a_long_commit_message_can_be_approved(self):
        import sources
        wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[]))
        args = ["adopt", "room", "--message", "Long line. "*60]
        real = b.approvals.grant
        def grant(scope, binding, **options):
            self.assertLessEqual(len(binding), 512)
            return real(scope, binding, **options)
        with patch.object(b.approvals, "grant", grant):
            sources.remember(b, b.send(root, "card", "Preview"), root, args)
        wire.votes["card"] = now()
        with patch("sources.start") as start:
            sources.reactions(b)
        self.assertEqual(start.call_args.args[3], args)

    def test_a_link_check_reports_late_and_honestly(self):
        import sources
        view = dict(name="app", path=str(Path.cwd()), revision="a"*40)
        preview = dict(name="new", url="https://github.com/org/new", branch="main", revision="b"*40, path="/new",
                       reserve_mib=128, approval="code")
        for data, error, shown in ((None, "GitHub did not answer", "GitHub did not answer"),
                                   (dict(suggestions=[dict(slug="org/app", source="app")]), None, "bereits eine Quelle"),
                                   (dict(suggestions=[dict(slug="org/new", preview=preview)]), None, "**org/new**")):
            with self.subTest(shown=shown):
                wire, b, root = self.linked(lambda *args, **_: dict(sources=[view]))
                b.source_checks = [("key", root, Mock(is_alive=lambda: False), dict(r=(data, error)))]
                with patch.object(wire, "check", side_effect=TimeoutError):
                    sources.checks(b)
                self.assertFalse(wire.out)
                sources.checks(b)
                sources.checks(b)
                self.assertEqual(len(wire.out), 1)
                self.assertIn(shown, wire.out[0][1])

    def test_a_step_without_turns_says_so(self):
        import steps
        step = dict(kind="decision", job="one", open=True, answers=["1", "ok", "stop"], options=[dict(name="Yes")])
        said = []
        bridge = Mock(call=lambda *args: dict(move="stop", summary=dict(
            reason="No turns left in this room.", settled=[dict(question="Which?", answer="Yes")], open=[]))
            if "--answer" in args else step)
        steps.plan(bridge, "room", dict(jobs=[dict(job="one")]), "1", said.append)
        self.assertIn("Keine Antworten mehr", said[0])
        self.assertIn("Which? → Yes", said[0])

    def test_fresh_confirms_the_pinned_question(self):
        import addressing
        import fresh
        pin = dict(question="Is it safe?", profile="claude:x:low", source="one", paragraph=1, material="argument")
        view = dict(jobs=[dict(point=dict(question="Is hunter2 safe?"))])
        for repeat, asked in ((False, "Is it safe?"), (True, "Is hunter2 safe?")):
            for typed in ("", "now 0123456789"):
                with patch.object(addressing, "request", return_value=dict(pin, repeat_question=repeat)), \
                        patch.object(addressing, "against", return_value=[]), patch.object(fresh, "send") as send:
                    fresh.command(Mock(), {}, "root", view, {}, "fresh", typed, Mock(), None)
                # Preview and confirmation name the same question, so the code is compared.
                self.assertEqual(send.call_args.args[6][-1], f"{asked} {typed}".strip())

    def test_a_seat_without_a_profile_is_named(self):
        import fresh
        import successor
        view = dict(id="room", phase="decided", record=dict(basis=dict(via="mattermost")),
                    participants=[dict(seat=s, label=s.upper()) for s in "ab"])
        choice = dict(pair=["claude:x:low", bridge_module.t("Session")], turns=12, hours=24)
        said, bridge = [], Mock()
        fresh.command(bridge, {}, "root", view, choice, "forseti", "fresh B", said.append, None)
        successor.preview(bridge, "root", "msg", "room", view, choice, "What changed?", said.append, "stamp")
        self.assertIn("Platz B hat kein Modellprofil", said[0])
        self.assertIn("Plätze mit Profil: A", said[0])
        self.assertIn("Platz B hat kein Modellprofil", said[1])
        bridge.call.assert_not_called()

    def test_a_waiting_question_survives_no_timeout_silently(self):
        wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[dict(job="a", seat="a", state="done", answer="x")]))
        msg = wire.post("And then?", root)
        stamp = bridge_module.signature(wire.get(msg))
        b.db.execute("INSERT INTO queued VALUES('room')")
        original = b.call
        b.call = lambda *args, **options: (dict(origin=f"{msg}:{stamp}", ready=True) if args[0] == "queue"
                                           else original(*args, **options))
        with patch.object(b, "incoming", side_effect=sp.TimeoutExpired("gladsheim", 40)):
            b.advance("room")
        b.tick()
        self.assertIn("Nicht bestätigt", str(wire.out))

    def test_a_taken_message_never_ends_in_silence(self):
        view = dict(id="room", jobs=[dict(job="first", seat="a", state="reserved")])
        def call(*args):
            if args[0] == "source":
                return dict(sources=[])
            if args[0] == "--send-id":
                starts.append(args[1])
            return None if args[0] == "correction" else view
        # Requests before the message leaves the queue only delay it.
        told = []
        for step in range(1, 8):
            starts = []
            wire = Wire()
            b = Bridge(wire, dict(desktop=False, conversation=True), ":memory:", call)
            self.addCleanup(b.db.close)
            b.since = 0
            view["jobs"][0].update(state="reserved", answer=None)
            root = wire.post("!glad chat Question")
            b.tick()
            msg = wire.post("And then?", root)
            wire.posts[msg]["create_at"] += 1
            b.tick()
            view["jobs"][0].update(state="done", answer="Done")
            b.deliver(*b.db.execute("SELECT * FROM pending").fetchone())
            get, count = wire.get, itertools.count(1)
            def broken(post):
                if next(count) >= step:
                    raise Blocked("Mattermost HTTP 502")
                return get(post)
            with patch.object(wire, "get", side_effect=broken), contextlib.redirect_stderr(io.StringIO()):
                b.advance("room")
            for _ in range(3):
                b.tick()
            lost = [text for _, text in wire.out if text.startswith(bridge_module.t("Not confirmed. Check `!glad status` before you send it again."))]
            # The first start belongs to the question that opened the room.
            self.assertEqual(len(starts)-1+len(lost), 1, step)
            told += lost
        self.assertTrue(told)

    def test_a_message_without_an_engine_is_answered(self):
        down = [True]
        def call(*args):
            if down[0]:
                raise Blocked("Check local engine")
            return dict(id="room", jobs=[dict(job="x", seat="a", state="done", answer="Answer")])
        wire, b, root = self.linked(call)
        wire.post("Why?", root)
        with contextlib.redirect_stderr(io.StringIO()):
            for _ in range(2):
                with contextlib.suppress(Blocked):
                    b.tick()
        down[0] = False
        for _ in range(3):
            b.tick()
        self.assertEqual([x for x in wire.out if x[1].startswith(bridge_module.t("Not confirmed. Check `!glad status` before you send it again."))],
                         [(root, bridge_module.t("Not confirmed. Check `!glad status` before you send it again."))])

    def test_an_assignment_notice_waits_until_the_thread_answers(self):
        receipts = []
        def call(*args):
            if args[0] == "chat-queue":
                return [dict(notice="work-1", state="held", room="room", assignment=dict(
                    ticket="t", task="Task", writer="w", reviews=[], passed=None, project_test=True,
                    reason="Time elapsed"))]
            receipts.append(args[3])
        wire, b, root = self.linked(call)
        b.db.execute("INSERT INTO work_threads VALUES('room',?,'t')", (root,))
        b.db.execute("INSERT INTO desktop_origins VALUES('room',?,?)", (root, bridge_module.signature(wire.get(root))))
        for name, expected in (("check_reply", ["uncertain", "queued"]), ("reply", ["uncertain"])):
            receipts.clear()
            with patch.object(wire, name, side_effect=TimeoutError), self.assertRaises(TimeoutError):
                b.publish_desktop()
            self.assertEqual(receipts, expected)

    def test_a_result_after_back_gets_its_own_post(self):
        receipts = []
        def call(*args):
            if args[0] == "chat-queue":
                return [dict(notice="work-1", state="held", room="review", assignment=dict(
                    ticket="t", task="Task", writer="w", reviews=[], passed=None, project_test=True,
                    reason="Time elapsed"))]
            receipts.append(args[2:])
        wire, b, root = self.linked(call)
        stamp = bridge_module.signature(wire.get(root))
        b.db.execute("INSERT INTO desktop_origins VALUES('review',?,?)", (root, stamp))
        b.db.execute("INSERT INTO work_threads VALUES('review',?,'t')", (root,))
        b.publish_desktop()
        self.assertEqual(receipts, [("work-1", "uncertain"), ("work-1", "sent")])
        self.assertFalse([x for x in wire.out if x[0] == root])
        self.assertEqual(b.one("SELECT 1 FROM desktop_posts WHERE room='work-1'"), 1)
        self.assertIn("Raum `review`", list(wire.posts.values())[-1]["message"])
        # A refused post is offered again, a deleted original holds it.
        receipts.clear()
        with patch.object(wire, "post_thread", side_effect=Blocked("Mattermost HTTP 429")), self.assertRaises(Blocked):
            b.publish_desktop()
        self.assertEqual(receipts, [("work-1", "uncertain"), ("work-1", "queued")])
        receipts.clear()
        posts = len(wire.out)
        # A review asked inside the thread stands on its own question.
        asked = wire.post("Which host?", root)
        b.db.execute("INSERT INTO questions VALUES('approval','review',?,?,?)",
                     (root, asked, bridge_module.signature(wire.get(asked))))
        wire.posts[asked]["delete_at"] = now()
        for shown in (False, True):
            if shown:
                b.db.execute("INSERT INTO review_threads VALUES(?,'review')", (root,))
            receipts.clear()
            b.publish_desktop()
            self.assertEqual((receipts, len(wire.out)), ([("work-1", "held")], posts))
        b.db.execute("DELETE FROM questions")
        b.db.execute("DELETE FROM review_threads")
        receipts.clear()
        wire.posts[root]["delete_at"] = now()
        b.publish_desktop()
        self.assertEqual((receipts, len(wire.out)), ([("work-1", "held")], posts))

    def test_a_refused_post_is_sent_again(self):
        wire, b, root = self.linked(lambda *args: None)
        reply = wire.reply
        with patch.object(wire, "reply", side_effect=Blocked("Mattermost HTTP 429")), self.assertRaises(Blocked):
            b.send(root, "key", "Text")
        self.assertEqual(wire.reply, reply)
        b.send(root, "key", "Text")
        self.assertEqual(wire.out, [(root, "Text")])
        with patch.object(wire, "reply", side_effect=Blocked("Mattermost HTTP 502")), self.assertRaises(Blocked):
            b.send(root, "other", "Text")
        self.assertTrue(b.one("SELECT 1 FROM outbox WHERE id='other'"))

    def test_a_deleted_room_leaves_no_pending_round(self):
        def call(*args):
            error = Blocked("Check local engine")
            error.detail = "room was deleted"
            raise error
        wire, b, root = self.linked(call)
        with patch.object(b, "deliver", side_effect=lambda *args: call()):
            columns = len(b.db.execute("PRAGMA table_info(pending)").fetchall())
            b.db.execute(f"INSERT INTO pending VALUES({','.join('?'*columns)})", (root, root)+("",)*(columns-2))
            with contextlib.suppress(Blocked):
                b.tick()
        self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_a_repeated_opening_belongs_to_the_opening(self):
        jobs = [dict(job="a1", seat="a", state="done", omission="limit"),
                dict(job="b1", seat="b", state="done", answer="B"),
                dict(job="b2", seat="b", state="done", answer="Later"),
                dict(job="a2", seat="a", state="done", answer="A", repeat=True)]
        view = dict(jobs=jobs, participants=[dict(seat="a"), dict(seat="b")])
        self.assertEqual([j["job"] for j in Bridge.opening(view)], ["a1", "b1", "a2"])

    def test_code_within_a_line_opens_no_fence(self):
        wire, b, root = self.linked(lambda *args: None)
        text = "```cargo test``` runs it.\n\n" + "\n\n".join("word "*60 for _ in range(8))
        parts = [part for _, part in b.parts("k", text, limit=1200)]
        self.assertGreater(len(parts), 1)
        self.assertEqual([part.count("```") for part in parts], [2]+[0]*(len(parts)-1))

    def test_quote_takes_no_files(self):
        calls = []
        view = dict(id="room", jobs=[dict(job="turn", seat="a", state="done", answer="Answer")])
        wire, b, root = self.linked(lambda *args: calls.append(args) or view)
        wire.files = lambda post: ([dict(name="a.txt", text="private")], [])
        b.approvals = Mock()
        reach = b.call
        def call(*args, **options):
            if args[:2] == ("cite", "show"):
                return dict(room="room")
            if args[0] == "offer":
                return dict(code="code", digest="digest")
            return reach(*args, **options)
        with patch.object(b, "call", side_effect=call):
            post = wire.get(wire.post("What about this?", root))
            post["file_ids"] = ["f"*26]
            b.incoming(post)
        self.assertFalse([args for args in calls if args[0] != "show"])
        self.assertIn("nimmt keine Dateien an", wire.out[-1][1])

    def test_expired_quote_lets_later_questions_through(self):
        for first in ("What about this?", "@B What about this?"):
            with self.subTest(first=first):
                sent = []
                quote = dict(refused="stale")
                view = dict(id="room", jobs=[dict(job="turn", seat="a", state="done", answer="Answer")])
                def local(*args):
                    if args[0] == "address":
                        return dict(seat="b", question="What about this?")
                    if args[0] == "--send-id":
                        sent.append(args)
                        return dict(view, jobs=[dict(job="new"+s, seat=s, state="reserved") for s in "ab"])
                    return view
                wire, b, root = self.linked(local)
                reach = b.call
                def call(*args, **options):
                    if args[0] != "cite":
                        return reach(*args, **options)
                    if args[1] == "drop":
                        quote["refused"] = "none"
                    return dict(quote, dropped=1)
                with patch.object(b, "call", side_effect=call):
                    b.incoming(wire.get(wire.post(first, root)))
                    if first[0] != "@":
                        # This question was meant for one participant.
                        self.assertFalse(sent)
                        self.assertIn("Zitat abgelaufen", wire.out[-1][1])
                        b.incoming(wire.get(wire.post("And now?", root)))
                self.assertEqual(len(sent), 1)
                self.assertIn("challenge" if first[0] == "@" else "discuss", sent[0])

    def test_step_can_be_stopped_without_a_turn(self):
        for reason in ("expired", "paused"):
            for text in ("!glad step", "!glad step stop", "stop", "!glad step 1"):
                with self.subTest(reason=reason, text=text):
                    view = dict(id="room", jobs=[dict(job="one", seat="b", state="done", forseti="step")])
                    step = dict(kind="fact", question="Which host?", blocks="Setup", remaining=3,
                                job="one", answers=["1", "stop"], open=True)
                    def local(*args):
                        if args[0] == "forseti":
                            if "--answer" not in args:
                                return step
                            return (dict(move="stop", summary=dict(settled=[], open=[])) if args[-1] == "stop"
                                    else dict(move="step", seat="b"))
                        self.assertEqual(args[0], "show")
                        return view
                    wire, b, root = self.linked(local)
                    view["can"] = dict(ask=reason, ask_one=reason, queue=reason, edit="ok", reveal="revealed")
                    b.incoming(wire.get(wire.post(text, root)))
                    self.assertIn({"!glad step": "Which host?", "!glad step 1": bridge_module.refused()[reason]}.get(
                        text, "Abgebrochen"), wire.out[-1][1])

    def test_an_expired_quote_does_not_block_files(self):
        wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[dict(job="turn", seat="a", state="done", answer="Answer")]))
        wire.files = lambda post: ([dict(name="a.txt", text="Text")], [])
        reach, quote = b.call, dict(refused="stale")
        def call(*args, **options):
            if args[0] != "cite":
                return reach(*args, **options)
            if args[1] == "drop":
                quote["refused"] = "none"
            return dict(quote, dropped=1)
        with patch.object(b, "call", side_effect=call):
            post = wire.get(wire.post("What about this?", root))
            post["file_ids"] = ["f"*26]
            b.incoming(post)
        self.assertIn("Zitat abgelaufen", wire.out[-1][1])
        self.assertEqual(quote["refused"], "none")

    def test_only_the_quoted_question_uses_up_the_quote(self):
        for text in ("!glad a Check the implementation first", "What about this?"):
            with self.subTest(text=text):
                view = dict(id="room", jobs=[dict(job="turn", seat="a", state="done", answer="Answer")])
                dropped = []
                def local(*args):
                    if args[0] == "--send-id":
                        return dict(view, jobs=[dict(job="new", seat="a", state="reserved")])
                    return view
                wire, b, root = self.linked(local)
                reach = b.call
                def call(*args, **options):
                    if args[:2] == ("cite", "drop"):
                        dropped.append(args)
                    if args[:2] == ("cite", "show"):
                        return dict(room="room", source="turn", seat="a", paragraph=1, after="turn", material="argument", question="")
                    return reach(*args, **options)
                import addressing
                pin = dict(room="room", source="turn", seat="a", paragraph=1, after="turn", material="argument", question="")
                with patch.object(b, "call", side_effect=call), patch.object(addressing, "request", return_value=pin):
                    b.incoming(wire.get(wire.post(text, root)))
                self.assertTrue(b.one("SELECT 1 FROM pending"), wire.out)
                self.assertEqual(bool(dropped), text[0] != "!")

    def test_lost_reveal_reply_still_publishes(self):
        for lost in ("reply", "bridge"):
            with self.subTest(lost=lost):
                view = dict(id="room", phase="blind", jobs=[
                    dict(job=s, seat=s, state="done", answer="Answer of "+s) for s in "ab"])
                calls = []
                def local(*args):
                    if args[0] == "reveal":
                        calls.append(args)
                        view["phase"] = "open"
                        raise sp.TimeoutExpired(["gladsheim"], 40)
                    return view
                wire, b, root = self.linked(local)
                if lost == "bridge":
                    view["phase"] = "open"
                b.incoming(wire.get(wire.post("!glad reveal", root)))
                b.tick()
                for text in ("Answer of a", "Answer of b"):
                    self.assertEqual(str(wire.out).count(text), 1)
                b.incoming(wire.get(wire.post("!glad reveal", root)))
                b.tick()
                self.assertEqual(str(wire.out).count("Answer of a"), 1)
                self.assertEqual(len(calls), 1 if lost == "reply" else 0)

    def test_reveal_recovers_only_original_jobs(self):
        for change in ("added", "replaced", "unavailable"):
            with self.subTest(change=change):
                view = dict(id="room", phase="blind", jobs=[
                    dict(job=s, seat=s, state="done", answer="Review "+s) for s in "ab"])
                def local(*args):
                    if args[0] == "reveal":
                        view["phase"] = "open"
                        if change == "replaced":
                            view["jobs"].pop()
                        view["jobs"].append(dict(job="private", seat="b", state="done", answer="Private reply"))
                        raise TimeoutError()
                    if change == "unavailable" and args[0] == "show" and view["phase"] == "open":
                        raise TimeoutError()
                    return view
                wire, b, root = self.linked(local)
                b.incoming(wire.get(wire.post("!glad reveal", root)))
                b.tick()
                self.assertNotIn("Private reply", str(wire.out))
                if change != "added":
                    self.assertIn("nicht bestätigt", wire.out[-1][1])
                    self.assertNotIn("Review a", str(wire.out))
                else:
                    self.assertEqual(str(wire.out).count("Review "), 2)

    def test_reveal_after_failed_reply_check(self):
        view = dict(id="room", jobs=[dict(job=s, seat=s, state="done", answer="Review "+s) for s in "ab"])
        wire, b, root = self.linked(lambda *args: view)
        msg = wire.post("!glad reveal", root)
        b.incoming(wire.get(msg))
        with patch.object(wire, "check_reply", side_effect=[None, TimeoutError()]):
            b.tick()
        wire.posts[msg]["edit_at"] = 1
        b.tick()
        b.incoming(wire.get(wire.post("!glad reveal", root)))
        b.tick()
        for seat in "ab":
            self.assertEqual(str(wire.out).count("Review "+seat), 1)

    def test_reveal_does_not_repeat_an_uncertain_post(self):
        view = dict(id="room", jobs=[dict(job=s, seat=s, state="done", answer="Review "+s) for s in "ab"])
        wire, b, root = self.linked(lambda *args: view)
        msg = wire.post("!glad reveal", root)
        b.incoming(wire.get(msg))
        def lost(*args):
            Wire.reply(wire, *args)
            raise TimeoutError()
        with patch.object(wire, "reply", side_effect=lost):
            b.tick()
        wire.posts[msg]["edit_at"] = 1
        with patch.object(wire, "recover", side_effect=Uncertain("No match")):
            b.tick()
        b.incoming(wire.get(wire.post("!glad reveal", root)))
        b.tick()
        for seat in "ab":
            self.assertEqual(str(wire.out).count("Review "+seat), 1)

    def test_follow_up_after_back(self):
        sent = []
        view = dict(id="child", jobs=[dict(job="desktop", seat="a", state="reserved")])
        def local(*args):
            if args[0] == "--send-id":
                sent.append(args)
                return dict(view, jobs=[dict(job="new"+s, seat=s, state="reserved") for s in "ab"])
            return dict(view, id=args[1]) if args[0] == "show" else None
        wire, b, root = self.linked(local)
        b.bind(root, "child", "", True)
        msg = wire.post("And then?", root)
        b.tick()
        self.assertIn("nach dieser Runde", wire.out[-1][1])
        b.incoming(wire.get(wire.post("!glad back", root)))
        view["jobs"][0].update(state="done", answer="Done")
        b.tick()
        self.assertFalse(sent)
        self.assertIn("verworfen", wire.cards["notice-"+msg]["message"])
        self.assertFalse(b.one("SELECT 1 FROM queued"))

    def test_participant_reply_after_recovery(self):
        for failure in ("uncertain", "not_sent"):
            with self.subTest(failure=failure):
                job = dict(job="asked", seat="b", asked_by="a", question="Port?", state="uncertain")
                if failure == "not_sent":
                    job.update(state="ready", not_sent=dict(provider="client", host="local"))
                wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[job], deadline=time.time()+60))
                b.track(wire.get(root), root, [job], "asked")
                b.tick()
                job.update(state="done", answer="Port 8065", not_sent=None)
                b.tick()
                b.tick()
                self.assertEqual(str(wire.out).count("Port 8065"), 1)
                self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_back_waits_for_participant_reply(self):
        job = dict(job="asked", seat="b", asked_by="a", question="Port?", state="done", answer="Port 8065")
        wire, b, root = self.linked(lambda *args: dict(id="child", jobs=[job]))
        b.bind(root, "child", "", True)
        b.track(wire.get(root), root, [job], "asked")
        b.incoming(wire.get(wire.post("!glad back", root)))
        self.assertEqual(b.one("SELECT room FROM active_threads WHERE root=?", root), "child")
        b.tick()
        self.assertEqual(str(wire.out).count("Port 8065"), 1)
        b.incoming(wire.get(wire.post("!glad back", root)))
        self.assertEqual(b.one("SELECT room FROM active_threads WHERE root=?", root), "room")

    def test_unconfirmed_reveal_gets_a_reply(self):
        view = dict(id="room", phase="blind", jobs=[dict(job="a", seat="a", state="done")])
        def local(*args):
            if args[0] == "reveal":
                raise sp.TimeoutExpired(["gladsheim"], 40)
            return view
        wire, b, root = self.linked(local)
        b.incoming(wire.get(wire.post("!glad reveal", root)))
        self.assertIn("nicht bestätigt", wire.out[-1][1])
        self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_follow_up_waits_for_a_round_from_the_terminal(self):
        sent = []
        view = dict(id="room", jobs=[dict(job="desktop", seat="a", state="reserved")])
        def local(*args):
            if args[0] == "--send-id":
                sent.append(args)
                return dict(view, jobs=[dict(job="new"+s, seat=s, state="reserved") for s in "ab"])
            return None if args[0] == "correction" else view
        wire, b, root = self.linked(local)
        msg = wire.post("And then?", root)
        b.tick()
        self.assertIn("nach dieser Runde", wire.out[-1][1])
        self.assertFalse(sent)
        view["jobs"][0].update(state="done", answer="Done")
        b.tick()
        self.assertEqual([args[1] for args in sent], ["mm-"+msg])

    def test_ended_selection_returns_to_the_topic(self):
        from projects import channel_selection
        for ended in ("withdrawn", "expired"):
            with self.subTest(ended=ended):
                sent = []
                view = dict(id="room", material=dict(purpose="chat"),
                            jobs=[dict(job="old", seat="a", state="done", answer="Old")])
                def local(*args):
                    if args[0] == "offer-commit":
                        return dict(revision=args[-1])
                    if args[0] == "--send-id":
                        sent.append(args)
                        return dict(view, jobs=[dict(job="new"+s, seat=s, state="reserved") for s in "ab"])
                    return view
                wire, b, root = self.linked(local, projects=dict(demo=dict(path=str(Path.cwd()), revision="a"*40)))
                key = wire.post("!glad repos")
                b.incoming(wire.get(key))
                wire.votes["notice-"+key] = now()
                b.tick()
                self.assertEqual(channel_selection(b), key)
                if ended == "withdrawn":
                    del wire.votes["notice-"+key]
                    b.incoming(wire.get(wire.post("What now?")))
                    self.assertFalse(sent)
                    self.assertIn("nicht gesendet", wire.out[-1][1])
                else:
                    b.db.execute("UPDATE previews SET created=created-86400000")
                    b.tick()
                b.incoming(wire.get(wire.post("And now?")))
                self.assertEqual(len(sent), 1)
                self.assertIn("discuss", sent[0])
                self.assertFalse(b.one("SELECT 1 FROM proposals"))

    def test_long_assignment_status_arrives_in_parts(self):
        import assignment
        for state in ("complete", "running"):
            with self.subTest(state=state):
                history = [dict(role="writer", revision="a"*40, summary="S"*1500)] + [
                    dict(role="reviewer", profile=f"p{i}", verdict="fix", finding=f"Finding {i} "+"x "*900+f"END{i}")
                    for i in range(4)]
                order = dict(state=state, stamp="s", result=dict(history=history), missing=[],
                             plan=dict(ticket="t", writer="w", reviewer="p0"))
                running = dict(ticket="t", state=state, progress=dict(steps=3))
                wire, b, root = self.linked(lambda *args: order if args[0] == "work" else dict(implementation=running))
                b.db.execute("INSERT INTO work_threads VALUES('room',?,'t')", (root,))
                b.incoming(wire.get(wire.post("!glad work", root)))
                text = "".join(body for _, body in wire.out)
                for i in range(4):
                    self.assertEqual(text.count(f"END{i}"), 1)
                self.assertTrue(all(len(body) < 4000 for _, body in wire.out))
                self.assertIn("Teil 2 von", text)
                if state == "running":
                    before = len(wire.out)
                    running["progress"] = dict(steps=4)
                    assignment.refresh(b)
                    self.assertEqual(len(wire.out), before)
                    self.assertIn("Schritt 4", wire.out[-1][1])

    def test_assignment_status_tells_the_whole_question_and_the_test_result(self):
        for status, expected in (("failed", "Projekttest nicht bestanden"), ("timeout", "gestoppt oder die Zeit"),
                                 ("stopped", "gestoppt oder die Zeit"), ("unavailable", "nicht starten"),
                                 (None, "Projekttest nicht bestanden")):
            with self.subTest(status=status):
                writer = dict(role="writer", revision="a"*40, tests_passed=False, test_status=status)
                if not status:
                    del writer["test_status"]  # Recorded by an older version.
                order = dict(state="held", stamp="s", missing=[], plan=dict(ticket="t", writer="w", reviewer="r"),
                             result=dict(history=[writer], message="Owner decision required: "+"x "*350+"A or B?"))
                wire, b, root = self.linked(lambda *args: order)
                b.db.execute("INSERT INTO work_threads VALUES('room',?,'t')", (root,))
                b.incoming(wire.get(wire.post("!glad work", root)))
                self.assertIn("A or B?", wire.out[-1][1])
                self.assertIn(expected, wire.out[-1][1])
                self.assertEqual("nicht bestanden" in wire.out[-1][1], status in ("failed", None))

    def test_interrupt_a_round_from_the_terminal(self):
        calls = []
        view = dict(id="room", jobs=[dict(job="owner", seat="a", state="done"),
                                     dict(job="between", seat="b", state="reserved", asked_by="a")])
        wire, b, root = self.linked(lambda *args: calls.append(args) or view)
        for thread in (root, ""):
            calls.clear()
            b.incoming(wire.get(wire.post("!glad interrupt", thread)))
            self.assertIn(("interrupt", "room", "owner"), calls)
            self.assertIn("Runde unterbrochen", wire.out[-1][1])

    def test_discard_belongs_to_its_thread(self):
        draft = {}
        view = dict(id="room", jobs=[dict(job="turn", seat="a", state="done", answer="Answer")])
        def local(*args):
            if args[0] == "correction":
                if args[1] == "set":
                    draft.update(origin=args[args.index("--origin")+1], text=args[-1])
                elif args[1] == "discard":
                    draft.clear()
                return dict(draft) or None
            return view
        wire, b, root = self.linked(local)
        other = wire.post("Second thread")
        b.handled(other)
        b.db.execute("INSERT INTO links VALUES(?,?,?)", (other, root, bridge_module.signature(wire.get(other))))
        def send(text, thread=""):
            b.incoming(wire.get(wire.post(text, thread)))
            return wire.out[-1][1]
        send("!glad correct Use Linux", root)
        self.assertIn("anderen Thread", send("!glad discard", other))
        self.assertTrue(draft)
        self.assertIn("Keine", send("!glad discard", root))
        self.assertFalse(draft)
        # In the channel the command applies to the whole topic.
        send("!glad correct Use Linux", root)
        self.assertIn("Keine", send("!glad discard"))
        self.assertFalse(draft)

    def test_channel_uses_the_correction_of_its_topic(self):
        draft = {}
        sent = []
        view = dict(id="room", jobs=[dict(job="turn", seat="a", state="done", answer="Answer")])
        def local(*args):
            if args[0] == "correction":
                if args[1] == "set":
                    draft.update(origin=args[args.index("--origin")+1], text=args[-1])
                elif args[1] == "discard":
                    draft.clear()
                return dict(draft) or None
            if args[0] == "--send-id":
                sent.append(args[-1])
                return dict(view, jobs=[dict(job="new"+s, seat=s, state="reserved") for s in "ab"])
            return view
        for place in ("channel", "thread"):
            with self.subTest(place=place):
                sent.clear()
                draft.clear()
                wire, b, root = self.linked(local)
                b.checkpoint = lambda data: ""
                def send(text, thread=""):
                    b.incoming(wire.get(wire.post(text, thread)))
                    return wire.out[-1][1]
                send("!glad correct Consider Windows", root if place == "thread" else "")
                self.assertIn("Consider Windows", send("!glad status"))
                if place == "channel":
                    # Another thread still sends only its own draft.
                    self.assertIn("fehlt oder wurde geändert", send("!glad next", root))
                self.assertFalse(sent)
                send("!glad next")
                self.assertEqual(sent, ["Consider Windows"])
                self.assertFalse(draft)

    def test_edited_proposal_in_the_channel_can_be_refreshed(self):
        wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[]),
                                    projects=dict(demo=dict(path=str(Path.cwd()), revision="a"*40)))
        key = wire.post("!glad source demo Check startup")
        b.incoming(wire.get(key))
        first = approve(wire.out[-1][1])
        wire.posts[key].update(message="!glad source demo Check shutdown", edit_at=now())
        with patch.object(b, "start_review") as start:
            b.incoming(wire.get(wire.post(first, key)))
            self.assertIn("geändert", wire.out[-1][1])
            b.incoming(wire.get(wire.post("!glad refresh", key)))
            self.assertIn("Check shutdown", wire.out[-1][1])
            second = approve(wire.out[-1][1])
            b.incoming(wire.get(wire.post(first, key)))
            start.assert_not_called()
            b.incoming(wire.get(wire.post(second, key)))
            start.assert_called_once()
        wire.posts[key]["delete_at"] = now()
        b.incoming(wire.get(wire.post("!glad refresh", key)))
        self.assertIn("geändert oder gelöscht", wire.out[-1][1])

    def test_an_edited_proposal_with_a_file_can_be_refreshed(self):
        wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[]),
                                    projects=dict(demo=dict(path=str(Path.cwd()), revision="a"*40)))
        wire.files = Mock(return_value=([dict(name="a.txt", label="a.txt", text="Notes")], []))
        key = wire.post("!glad source demo Check startup")
        wire.posts[key]["file_ids"] = ["f"*26]
        b.incoming(wire.get(key))
        wire.posts[key].update(message="!glad source demo Check shutdown", edit_at=now())
        b.incoming(wire.get(wire.post("!glad refresh", key)))
        self.assertIn("Check shutdown", wire.out[-1][1])
        self.assertEqual(wire.files.call_count, 2)
        self.assertTrue(approve(wire.out[-1][1]))

    def test_refresh_never_revives_older_messages(self):
        """After an edit every earlier message in the thread stays refused, whatever the refresh says."""
        for enabled in (False, True):
            with self.subTest(enabled=enabled):
                sent = []
                def local(*args):
                    if args[0] == "--send-id":
                        sent.append(args[-1])
                    return dict(id="room", jobs=[])
                wire, b, root = self.linked(local, projects=dict(demo=dict(path=str(Path.cwd()), revision="a"*40)))
                clock = [now()-60000]
                def post(text, thread=""):
                    key = wire.post(text, thread)
                    clock[0] += 1000
                    wire.posts[key]["create_at"] = clock[0]
                    return key
                key = post("!glad source demo Check startup")
                b.incoming(wire.get(key))
                first = approve(wire.out[-1][1])
                # The round runs in another thread, the question waits in this one.
                b.track(wire.get(root), root, [dict(job="turn")], "publish")
                waiting = post("Is this still right?", key)
                stamp = bridge_module.signature(wire.get(waiting))
                b.call("queue", "put", "room", "--origin", waiting+":"+stamp)
                b.db.execute("INSERT OR IGNORE INTO queued VALUES('room')")
                late = post("!glad next Late", key)
                b.checked(key, waiting, stamp)
                wire.posts[key].update(message="!glad source demo Check shutdown", edit_at=clock[0])
                if not enabled:
                    b.projects.clear()
                    b.room_projects.clear()
                    b.db.execute("DELETE FROM pending")
                refresh = post("!glad refresh", key)
                b.incoming(wire.get(refresh))
                b.incoming(wire.get(post("!glad refresh", key)))
                b.db.execute("DELETE FROM pending")
                b.incoming(wire.get(refresh))
                b.advance("room")
                for older in (waiting, late):
                    self.assertRaises(Blocked, b.checked, key, older, bridge_module.signature(wire.get(older)))
                b.incoming(wire.get(late))
                self.assertFalse(sent)
                b.incoming(wire.get(post(first, key)))
                self.assertFalse(sent)
                fresh = post("A new message", key)
                b.checked(key, fresh, bridge_module.signature(wire.get(fresh)))
                # A second edit closes the thread again until the next refresh.
                wire.posts[key].update(message="!glad source demo Check again", edit_at=clock[0]+1)
                self.assertRaises(Blocked, b.checked, key, fresh, bridge_module.signature(wire.get(fresh)))
                # A refresh stands only for the text its author could see.
                refresh = post("!glad refresh", key)
                wire.posts[key].update(message="!glad source demo Unseen", edit_at=clock[0]+1)
                b.incoming(wire.get(refresh))
                self.assertIn("geändert oder gelöscht", wire.out[-1][1])
                self.assertRaises(Blocked, b.checked, key, refresh, bridge_module.signature(wire.get(refresh)))

    def test_delayed_refresh_never_moves_back(self):
        """Commands that a failed request delayed run in another order. A late refresh opens nothing."""
        for case in ("delayed", "expired", "files"):
            with self.subTest(case=case):
                sent = []
                def local(*args):
                    if args[0] == "--send-id":
                        sent.append(args[-1])
                    return dict(id="room", jobs=[dict(job="turn", seat="a", state="done", question="Q", answer="A")])
                wire, b, root = self.linked(local, projects=dict(demo=dict(path=str(Path.cwd()), revision="a"*40)))
                start = now()
                wire.posts[root]["create_at"] = start-300000
                b.db.execute("UPDATE rooms SET stamp=?", (bridge_module.signature(wire.get(root)),))
                def post(text, age, thread=""):
                    key = wire.post(text, thread)
                    wire.posts[key]["create_at"] = start - age*1000
                    return key
                key = post("!glad source demo Check startup", 250)
                with patch.object(bridge_module, "now", return_value=start-250000):
                    b.incoming(wire.get(key))
                wire.posts[key].update(message="!glad source demo Check shutdown", edit_at=start-200000)
                b.db.execute("UPDATE cursor SET ts=0")
                first = post("!glad refresh", 130 if case == "expired" else 50, key)
                question = post("Is this still right?", 40, key)
                if case == "files":
                    wire.posts[first]["file_ids"] = ["f"*26]
                if case == "delayed":
                    post("!glad refresh", 30, key)
                    get = wire.get
                    def fail(post):
                        if post in (first, question):
                            raise Blocked("Mattermost HTTP 502")
                        return get(post)
                    with patch.object(wire, "get", side_effect=fail):
                        b.tick()
                    self.assertIn("Check shutdown", wire.out[-1][1])
                    self.assertEqual(b.db.execute("SELECT id FROM received ORDER BY id").fetchall(), [(first,), (question,)])
                since = b.db.execute("SELECT * FROM edits").fetchall()
                for _ in range(2):
                    b.tick()
                self.assertFalse(sent)
                self.assertFalse(b.one("SELECT 1 FROM received"))
                self.assertRaises(Blocked, b.checked, key, question, bridge_module.signature(wire.get(question)))
                self.assertEqual(b.db.execute("SELECT * FROM edits").fetchall(), since)
                self.assertEqual(len(since), int(case == "delayed"))

    def test_failed_refresh_opens_nothing(self):
        """An outage in the middle of the check leaves the thread closed until the refresh really runs."""
        wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[]),
                                    projects=dict(demo=dict(path=str(Path.cwd()), revision="a"*40)))
        key = wire.post("!glad source demo Check startup")
        b.incoming(wire.get(key))
        wire.posts[key].update(message="!glad source demo Check shutdown", edit_at=now())
        get, seen = wire.get, []
        def edited(post):
            seen.append(post)
            if seen.count(key) == 3:  # Another edit right before the new text would be accepted.
                wire.posts[key].update(message="!glad source demo Unseen", edit_at=now()+1)
            return get(post)
        stamp = b.one("SELECT stamp FROM links WHERE root=?", key)
        refresh = wire.post("!glad refresh", key)
        with patch.object(wire, "get", side_effect=edited):
            b.incoming(wire.posts[refresh])
        self.assertIn("geändert oder gelöscht", wire.out[-1][1])
        self.assertEqual(b.one("SELECT stamp FROM links WHERE root=?", key), stamp)
        self.assertIsNone(b.one("SELECT 1 FROM edits"))
        wire.posts[key].update(message="!glad source demo Check shutdown", edit_at=now()-1)
        refresh = wire.post("!glad refresh", key)
        for failing in range(1, 20):
            count = [0]
            def fail(post):
                count[0] += 1
                if count[0] == failing:
                    raise Blocked("Mattermost HTTP 502")
                return get(post)
            with patch.object(wire, "get", side_effect=fail):
                try:
                    b.incoming(wire.posts[refresh])
                except Blocked:
                    pass
            if b.one("SELECT 1 FROM inbox WHERE id=?", refresh):
                break
            self.assertEqual(b.one("SELECT stamp FROM links WHERE root=?", key), stamp)
            self.assertIsNone(b.one("SELECT 1 FROM edits"))
        self.assertGreater(failing, 3)

    def test_refresh_waits_for_mattermost_without_a_lock(self):
        """Another process can write to the database meanwhile. What it changed is respected."""
        writes = dict(
            nothing=None,
            round="INSERT INTO pending VALUES('other',:key,'','[]','publish')",
            edit="INSERT INTO edits VALUES(:key,'other',9999999999999)",
            topic="UPDATE rooms SET stamp='other'",
            proposal="DELETE FROM proposals",
            link="UPDATE links SET stamp='other'")
        for name, write in writes.items():
            with self.subTest(change=name):
                wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[]),
                                            projects=dict(demo=dict(path=str(Path.cwd()), revision="a"*40)))
                key = wire.post("!glad source demo Check startup")
                b.incoming(wire.get(key))
                wire.posts[key].update(message="!glad source demo Check shutdown", edit_at=now())
                refresh = wire.post("!glad refresh", key)
                get, checked, passed = wire.get, b.checked, []
                before = b.one("SELECT stamp FROM links WHERE root=?", key)
                def check(readers=None):
                    self.assertFalse(b.db.in_transaction)
                def read(post):
                    self.assertFalse(b.db.in_transaction)
                    return get(post)
                def then_write(*args, **options):
                    checked(*args, **options)
                    # The refresh passed every check. Only the comparison before the change is left.
                    if options.get("opening"):
                        passed.append(args)
                        if write:
                            b.db.execute(write, dict(key=key))
                with patch.object(wire, "get", side_effect=read), patch.object(wire, "check", side_effect=check), \
                     patch.object(b, "checked", side_effect=then_write):
                    b.incoming(wire.posts[refresh])
                self.assertEqual(len(passed), 1)
                stamp = b.one("SELECT stamp FROM links WHERE root=?", key)
                since = b.one("SELECT post FROM edits WHERE root=?", key)
                if write:
                    self.assertEqual(stamp, "other" if name == "link" else before)
                    self.assertEqual(since, "other" if name == "edit" else None)
                    self.assertIn("geändert oder gelöscht", wire.out[-1][1])
                else:
                    self.assertEqual((stamp, since), (bridge_module.signature(get(key)), refresh))
                    self.assertIn("Check shutdown", wire.out[-1][1])

    def test_channel_status_covers_every_thread_of_the_topic(self):
        view = dict(id="room", jobs=[dict(job="one", seat="a", state="done", answer="First"),
                                     dict(job="two", seat="b", state="done", answer="Second")])
        wire, b, root = self.linked(lambda *args: None if args[0] == "correction" else view)
        b.checkpoint = lambda data: ""
        other = wire.post("Second thread")
        b.handled(other)
        b.db.execute("INSERT INTO links VALUES(?,?,?)", (other, root, bridge_module.signature(wire.get(other))))
        b.publish_answer(root, "room", "one", "first", "First")
        b.publish_answer(other, "room", "two", "second", "Second")
        def status(thread=""):
            b.incoming(wire.get(wire.post("!glad status", thread)))
            return wire.out[-1][1]
        self.assertNotIn("fehlt", status())
        wire.cards["second"]["delete_at"] = now()
        self.assertIn("fehlt Antwort 2", status())
        self.assertNotIn("fehlt", status(root))
        published = wire.published
        def partly(thread):
            if thread == root:
                raise Blocked("Mattermost HTTP 404")
            return published(thread)
        with patch.object(wire, "published", side_effect=partly):
            text = status()
            self.assertIn("fehlt Antwort 2", text)
            self.assertIn("nicht prüfbar", text)

    def test_channel_status_checks_few_threads(self):
        view = dict(id="room", jobs=[dict(job="j%d" % n, seat="a", state="done", answer="x") for n in range(11)])
        wire, b, root = self.linked(lambda *args: None if args[0] == "correction" else view)
        b.checkpoint = lambda data: ""
        for n in range(11):
            b.publish_answer(wire.post("Thread"), "room", "j%d" % n, "k%d" % n, "x")
        wire.cards["k10"]["delete_at"] = wire.cards["k0"]["delete_at"] = now()
        def status(**options):
            with patch.object(wire, "published", **options) as published:
                b.incoming(wire.get(wire.post("!glad status")))
            return wire.out[-1][1], published.call_count
        text, calls = status(wraps=wire.published)
        self.assertEqual(calls, 3)
        self.assertIn("fehlt Antwort 11.", text)
        self.assertIn("3 von 11 Threads", text)
        self.assertNotIn("nicht prüfbar", text)
        # One timeout is enough. The next commands must not wait for more.
        text, calls = status(side_effect=TimeoutError)
        self.assertEqual(calls, 1)
        self.assertIn("nicht prüfbar", text)
        self.assertIn("0 von 11 Threads", text)
        published = wire.published
        text, calls = status(side_effect=[published("x"), TimeoutError()])
        self.assertEqual(calls, 2)
        self.assertIn("1 von 11 Threads", text)

    def test_channel_help_describes_the_topic(self):
        def local(*args):
            return dict(id=args[1], jobs=[], material=dict(purpose="chat", project_revision=
                        "c"*40 if args[1] == "child" else None))
        wire, b, root = self.linked(local)
        b.bind(root, "child", "", True)
        for thread, revision in ((root, True), ("", False)):
            b.incoming(wire.get(wire.post("!glad help", thread)))
            self.assertEqual("c"*12 in wire.out[-1][1], revision)

    def test_busy_project_approval_names_the_refresh(self):
        import projects
        view = dict(id="room", jobs=[dict(job="turn", seat="a", state="reserved")])
        wire, b, root = self.linked(lambda *args: view,
                                    projects=dict(demo=dict(path=str(Path.cwd()), revision="a"*40)))
        source = wire.post("!glad source demo Check startup", root)
        b.incoming(wire.get(source))
        b.track(wire.get(root), root, view["jobs"], "publish")
        wire.votes["notice-"+source] = now()
        projects.reactions(b, bridge_module.signature)
        self.assertIn("!glad refresh", wire.out[-1][1])
        b.db.execute("DELETE FROM pending")
        b.incoming(wire.get(wire.post("!glad refresh", root)))
        self.assertIn("Check startup", wire.out[-1][1])

    def test_missing_login_keeps_the_proposal(self):
        for detail, hint in (("claude is not signed in with the owner's subscription on host1. Nothing started", "host1"),
                             ("Codex needs a ChatGPT login in auth.json.", "codex login")):
            with self.subTest(hint=hint):
                wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[]),
                                            projects=dict(demo=dict(path=str(Path.cwd()), revision="a"*40)))
                b.incoming(wire.get(wire.post("!glad source demo Check startup", root)))
                def refuse(*args):
                    failure = sp.CompletedProcess([], 1, b"", ("Error: "+detail).encode())
                    with patch.object(bridge_module.subprocess, "run", return_value=failure):
                        return engine("new")
                with patch.object(b, "open_room", side_effect=refuse):
                    b.incoming(wire.get(wire.post(approve(wire.out[-1][1]), root)))
                self.assertIn(hint, wire.out[-1][1])
                b.incoming(wire.get(wire.post("!glad refresh", root)))
                self.assertIn("Check startup", wire.out[-1][1])
                approve(wire.out[-1][1])

    def test_stop_in_a_closed_room_gets_a_reply(self):
        view = dict(id="room", phase="decided", jobs=[dict(job="turn", seat="a", state="done", answer="Answer")])
        def local(*args):
            if args[0] == "stop":
                raise Blocked("review closed")
            return view
        wire, b, root = self.linked(local)
        b.incoming(wire.get(wire.post("!glad stop", root)))
        self.assertIn("geschlossen", wire.out[-1][1])

    def test_answer_names_questions_without_a_turn(self):
        job = dict(job="turn", seat="a", state="done", answer="@B? Which port?", unasked=["b", "b"])
        wire, b, root = self.linked(lambda *args: dict(id="room", jobs=[job]))
        b.track(wire.get(root), root, [job], "publish")
        b.tick()
        self.assertEqual(str(wire.out).count("Kein Zug für die Frage an B."), 1)

    def forget_drafts(self, b):
        """Leave the database as an older bridge would: with attempts, without a copy of the posts."""
        b.db.execute("DELETE FROM drafts")

    def test_partly_delivered_answer_keeps_its_cuts(self):
        """Neither the notes of a newer bridge nor a later change of the text moves a cut."""
        import addressing
        notes = dict(unasked=["b"], native=dict(models=["other"], model_note="x"))
        for older in (True, False):
            for size in (3335, 3365, 3395):
                with self.subTest(older=older, size=size):
                    text = ("word "*700)[:3300] + "\n" + "y"*(size-3301)
                    jobs = [dict(job="long", seat="a", state="done", answer=text, sources=[dict(label="notes.txt")]*12),
                            dict(job="short", seat="b", state="done", answer="Short")]
                    if not older:
                        jobs[0].update(notes)
                    wire, b, root = self.linked(lambda *args: dict(id="room", jobs=jobs))
                    b.track(wire.get(root), root, jobs, "publish")
                    whole = addressing.safe(text) + addressing.details(jobs[0])
                    count = [0]
                    def lose(*args):
                        count[0] += 1
                        if count[0] == 2:
                            Wire.reply(wire, *args)
                            raise Blocked("Mattermost HTTP 502")
                        return Wire.reply(wire, *args)
                    with patch.object(wire, "reply", side_effect=lose):
                        b.tick()
                    self.assertEqual(count[0], 2)
                    before = list(wire.out)
                    if older:
                        self.forget_drafts(b)
                        jobs[0].update(notes)
                    else:
                        jobs[0].update(answer="A longer beginning. "*4+text, native=dict(models=["another-name"], model_note="x"))
                    for _ in range(3):
                        b.tick()
                    self.assertIsNone(b.one("SELECT 1 FROM pending"))
                    self.assertEqual(wire.out[:2], before[:2])
                    self.assertEqual("".join(re.sub(r"^.*?Teil \d von \d\n\n", "", body, flags=re.S)
                                             for _, body in wire.out if "Teil" in body), whole)
                    self.assertEqual(sum("Short" in body for _, body in wire.out), 1)
                    # No second copy of an answer stays behind.
                    self.assertIsNone(b.one("SELECT 1 FROM drafts"))

    def terminal_answer(self, job, receipt=None):
        """One finished terminal answer that waits for its thread. The engine lists it until its receipt."""
        receipts, scope = [], [None]
        def local(*args):
            if args[0] == "chat-queue":
                return [] if receipts else [dict(room="room", job="turn")]
            if args[0] == "chat-receipt":
                return receipt(receipts, args[-1]) if receipt else receipts.append(args[-1])
            return dict(id="room", jobs=[job], mattermost=scope[0])
        wire, b, root = self.linked(local)
        b.desktop, scope[0] = True, b.scope
        b.db.execute("INSERT INTO desktop_origins VALUES('room',?,?)", (root, bridge_module.signature(wire.get(root))))
        return wire, b, receipts

    def test_partly_delivered_terminal_answer_keeps_its_cuts(self):
        import addressing
        notes = dict(unasked=["b"], native=dict(models=["claude-other-name"], model_note="x"))
        for older, lost in itertools.product((True, False), (1, 2)):
            for changed in (False, True):
                for size in range(3340, 3460, 20):
                    with self.subTest(older=older, lost=lost, changed=changed, size=size):
                        words = "".join("w%d " % n for n in range(1000))[:3300]
                        job = dict(job="turn", seat="a", state="done", question="Q", answer=words+"\n"+"y"*(size-3301),
                                   delivery_status="queued", sources=[dict(label="notes.txt")]*12)
                        if not older:
                            job.update(notes)
                        # What a delivery without any failure posts.
                        wire, b, receipts = self.terminal_answer(dict(job))
                        b.tick()
                        undisturbed = [body for _, body in wire.out]
                        whole = "".join(re.sub(r"^Teil \d von \d\n\n", "", body) for body in undisturbed)
                        self.assertEqual(whole, "**Am Rechner** · Antwort 1 · Q\n\n**A**\n"+job["answer"]+addressing.details(job))
                        wire, b, receipts = self.terminal_answer(job)
                        # A part arrives, its receipt does not.
                        def lose(*args):
                            receipt = Wire.reply(wire, *args)
                            if len(wire.out) == lost:
                                raise Blocked("Mattermost HTTP 502")
                            return receipt
                        with patch.object(wire, "reply", side_effect=lose):
                            b.tick()
                        self.assertEqual((len(wire.out), receipts), (lost, []))
                        if older:
                            self.forget_drafts(b)
                            job.update(notes)
                        elif changed:
                            job["answer"] = "A longer beginning. "*4+job["answer"]
                        # Another outage must not cost the answer either.
                        with patch.object(wire, "check", side_effect=Blocked("Mattermost HTTP 502")):
                            b.tick()
                        self.assertFalse(receipts)
                        for _ in range(2):
                            b.tick()
                        self.assertEqual(receipts, ["sent"])
                        self.assertEqual([body for _, body in wire.out], undisturbed)
                        self.assertIsNone(b.one("SELECT 1 FROM drafts"))

    def test_lost_reply_to_the_receipt_leaves_no_draft(self):
        for reached in (True, False):
            with self.subTest(reached=reached):
                failing, reported = [True], []
                def receipt(receipts, status):
                    reported.append(status)
                    if reached or not failing[0]:
                        receipts.append(status)
                    if failing[0]:
                        raise Blocked("Engine reply lost")
                job = dict(job="turn", seat="a", state="done", question="Q", answer="word "*900, delivery_status="queued")
                wire, b, receipts = self.terminal_answer(job, receipt)
                self.assertRaises(Blocked, b.tick)
                posted = list(wire.out)
                self.assertGreater(len(posted), 1)
                self.assertTrue(b.one("SELECT 1 FROM drafts"))
                failing[0] = False
                if reached:
                    # A full page may leave out answers that still wait.
                    page = [dict(room="elsewhere", job="other%d" % n) for n in range(50)]
                    with patch.object(b, "call", side_effect=lambda *args: page if args[0] == "chat-queue" else None):
                        b.publish_desktop()
                    self.assertTrue(b.one("SELECT 1 FROM drafts"))
                b.tick()
                self.assertIsNone(b.one("SELECT 1 FROM drafts"))
                self.assertEqual((wire.out, receipts), (posted, ["sent"]))
                self.assertEqual(reported, ["sent"] if reached else ["sent", "sent"])

    def test_read_code_from_an_older_bridge_shows_what_was_previewed(self):
        import addressing
        job = dict(job="turn", seat="a", state="done", answer="Answer", unasked=["b"])
        view = dict(id="room", revision="r", jobs=[job], checkpoint=1, step="answer", deadline=0, paused=False)
        wire, b, root = self.linked(lambda *args: view)
        old = addressing.safe("A · Answer")
        for shown in (old, old+"\nKein Zug für die Frage an B. Grenze je Nachricht oder Zugbudget erreicht."):
            key = wire.post("!glad watch CODE")
            b.db.execute("INSERT INTO mobile VALUES(?,?,?,?,?,?,0)", (key, "room", now(), bridge_module.digest(["r", "turn", shown]),
                         key, bridge_module.signature(wire.get(key))))
            said = []
            b.mobile(wire.get(wire.post("!glad read", key)), key, "read", "", said.append)
            self.assertFalse(said)
            self.assertEqual(wire.out[-1], (key, shown))

    def test_quote_needs_an_answer_from_this_thread(self):
        import addressing
        view = dict(id="room", participants=[dict(seat="a", label="A")],
                    jobs=[dict(job=s, seat=s, state="done", answer="Answer "+s, delivery_status="sent") for s in "ab"])
        wire, b, root = self.linked(lambda *args: view)
        other = wire.post("Second thread")
        b.publish_answer(root, "room", "a", "x-a-0", "Answer a")
        b.publish_answer(other, "room", "b", "x-b-0", "Answer b")
        pin = dict(room="room", seat="a", answer=1, question="", paragraph=1, of=1, excerpt="Answer a",
                   material="argument", profile="example", after="b")
        for thread, against, shown in ((root, None, True), (other, None, False), (root, dict(answer=2, paragraph=1, excerpt="b"), False)):
            replies = []
            with patch.object(b, "call", return_value=dict(pin, against=against)):
                addressing.preview(b, thread, view, "quote", "A 1.1", lambda body: replies.append(body) or True,
                                   wire.get(wire.post("!glad quote A 1.1", thread)), bridge_module.signature)
            self.assertEqual("Nur bereits im Chat" not in replies[-1], shown)

    def test_a_quote_without_a_number_takes_the_latest_answer_of_its_thread(self):
        import addressing
        view = dict(id="room", participants=[dict(seat="b", label="B")],
                    jobs=[dict(job=s, seat="b", state="done", answer="Answer "+s, delivery_status="sent") for s in ("one", "two", "three")])
        wire, b, root = self.linked(lambda *args: view)
        other = wire.post("Second thread")
        for thread, job in ((root, "one"), (root, "two"), (other, "three")):
            b.publish_answer(thread, "room", job, f"x-{job}-0", "Answer "+job)
        for text, chosen in (("B", ["B", "B 2"]), ("B 3", ["B 3", "B 3 2"])):
            asked = []
            def call(*args, **options):
                if args[:2] == ("cite", "set"):
                    asked.append(args[-1])
                    if args[-1] == "B 3 2":
                        return dict(refused="recipient", people=[])
                    number = int(args[-1].split()[-1]) if args[-1][-1].isdigit() else 3
                    return dict(room="room", seat="b", answer=number, question="", paragraph=1, of=1, excerpt="x",
                                material="argument", profile="example", against=None, after="three")
                return dict(dropped=1)
            replies = []
            with patch.object(b, "call", side_effect=call):
                addressing.preview(b, root, view, "quote", text, lambda body: replies.append(body) or True,
                                   wire.get(wire.post("!glad quote "+text, root)), bridge_module.signature)
            self.assertEqual(asked, chosen)
            self.assertEqual("Nur bereits im Chat" in replies[-1], text == "B 3")

    def test_a_quote_finds_the_last_finished_answer_of_a_numbered_name(self):
        import addressing
        view = dict(id="room", participants=[dict(seat="b", label="Reader 2")],
                    jobs=[dict(job=s, seat="b", state="done", answer="Answer "+s, delivery_status="sent", answer_seq=seq)
                          for s, seq in (("one", 2), ("two", 1), ("three", 3))])
        wire, b, root = self.linked(lambda *args: view)
        other = wire.post("Second thread")
        for thread, job in ((root, "one"), (root, "two"), (other, "three")):
            b.publish_answer(thread, "room", job, f"x-{job}-0", "Answer "+job)
        pin = dict(room="room", seat="b", question="", paragraph=1, of=1, excerpt="x", material="argument",
                   profile="example", after="three")
        for name in ("Reader 2", "b"):
            with self.subTest(name=name):
                replies = []
                chosen = {name+" 1": 1, name+" 2": 2}
                with patch.object(b, "call", side_effect=lambda *args: dict(pin, answer=chosen.get(args[-1], 3))):
                    addressing.preview(b, root, view, "quote", name, lambda body: replies.append(body) or True,
                                       wire.get(wire.post("!glad quote "+name, root)), bridge_module.signature)
                self.assertIn("Antwort 1 ", replies[-1])

    def test_a_turn_that_came_in_between_ends_the_preview(self):
        import addressing
        view = dict(id="room", participants=[dict(seat="a", label="A")],
                    jobs=[dict(job="one", seat="a", state="done", answer="Answer", delivery_status="sent")])
        wire, b, root = self.linked(lambda *args: view)
        for op, answer, question in (("argument", 1, "Private question"), ("quote", 2, "")):
            with self.subTest(op=op):
                pin = dict(room="room", seat="a", answer=answer, question=question, paragraph=1, of=1, excerpt="Private",
                           material="argument", profile="example", after="two")
                replies = []
                with patch.object(b, "call", return_value=pin):
                    addressing.preview(b, root, view, op, "", lambda body: replies.append(body) or True,
                                       wire.get(wire.post("!glad "+op, root)), bridge_module.signature)
                self.assertNotIn("Private", str(replies))
                self.assertIn("Vorschau veraltet", replies[-1])

    def test_nested_review_keeps_its_parent(self):
        wire, b, root = self.linked(lambda *args: dict(id=args[1], jobs=[]),
                                    projects=dict(demo=dict(path=str(Path.cwd()), revision="a"*40)))
        b.bind(root, "second", "", True)
        for command in ("!glad source demo Check it", "!glad context demo"):
            b.incoming(wire.get(wire.post(command, root)))
            self.assertIn("!glad back", wire.out[-1][1])
            self.assertFalse(b.one("SELECT 1 FROM previews"))
        self.assertEqual(b.one("SELECT room FROM active_threads WHERE root=?", root), "second")
        b.incoming(wire.get(wire.post("!glad back", root)))
        self.assertEqual(b.one("SELECT room FROM active_threads WHERE root=?", root), "room")

    def test_change_group_names_its_reach_and_failures(self):
        failure = PreparationFailed(dict(kind="space", host="box", directory="/srv/work"))
        for error, expected in ((failure, "Kein Modell gestartet"),
                                (sp.TimeoutExpired(["gladsheim"], 40), "nicht bestätigt")):
            def local(*args):
                if args[0] == "show":
                    return dict(id="room", jobs=[])
                if "--approve" in args:
                    raise error
                return dict(group=dict(name="Team", size=1, roles={}, profiles=dict(a="claude:fixture:low")),
                            turns=4, hours=2, question="Q?", history="H", code="1234567890")
            wire, b, root = self.linked(local)
            b.incoming(wire.get(wire.post("!glad change-group Team", root)))
            self.assertIn("Nur dieser Thread", wire.out[-1][1])
            b.incoming(wire.get(wire.post("!glad change-group Team now 1234567890", root)))
            self.assertIn(expected, wire.out[-1][1])

    def test_mobile_reply_is_the_latest_shared_answer(self):
        first, second = jobs = [dict(job="a", seat="a", state="reserved", shared=True),
                                dict(job="b", seat="b", state="done", shared=True, answer="From B", answer_seq=1)]
        view = dict(id="room", phase="open", revision="r", jobs=jobs)
        b = Bridge(Wire(), dict(desktop=False), ":memory:", lambda *args: view)
        self.addCleanup(b.db.close)
        text, pin = b.mobile_text("room")
        self.assertIn("From B", text)
        first.update(state="done", answer="From A", answer_seq=2)
        text, latest = b.mobile_text("room")
        self.assertIn("From A", text)
        self.assertNotEqual(pin, latest)
        jobs.append(dict(job="c", seat="b", state="done", shared=False, answer="Private", answer_seq=3))
        self.assertEqual(b.mobile_text("room"), (text, latest))

    def test_fresh_start_timeout_gets_a_reply(self):
        shown = dict(voice=dict(profile="profile", guard="d"*64, after="job"))
        for replies, expected in (([], "Keine gültige Vorschau"), ([shown], "Start nicht bestätigt")):
            b = Mock()
            b.call.side_effect = [*replies, sp.TimeoutExpired(["gladsheim"], 40)]
            notes = []
            bridge_module.fresh.send(b, dict(id="msg"), "root", dict(id="room", jobs=[dict(job="job")]),
                                     {}, "profile", ["step", "--", "text"], notes.append, lambda _: "sig")
            self.assertEqual(len(notes), 1)
            self.assertIn(expected, notes[0])
            b.started.assert_not_called()

    def test_slow_start(self):
        wire = Wire()
        jobs = [dict(job="first", seat="a", state="done", answer="Later result")]
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: dict(id="room", jobs=jobs))
        self.addCleanup(b.db.close)
        call = b.call
        view = call("show", "room")
        def local(*args, **options):
            if args[0] != "--send-id":
                return call(*args, **options)
            with patch("subprocess.Popen") as launch:
                process = launch.return_value.__enter__.return_value
                process.returncode = 0
                process.communicate.side_effect = [
                    sp.TimeoutExpired(["gladsheim"], 40), (json.dumps(dict(v=1, data=view)).encode(), b"")]
                result = engine(*args, **options)
                launch.assert_called_once()
                self.assertEqual(process.communicate.call_args_list[0].kwargs["timeout"], 40)
                self.assertEqual(wire.out[0][0], root)
                self.assertIn("länger", wire.out[0][1])
                return result
        b.call = local
        root = wire.post("!glad chat Question")
        b.tick()
        b.tick()
        self.assertEqual(str(wire.out).count("Later result"), 1)
        self.assertTrue(all(thread == root for thread, _ in wire.out))

    def test_start_timeout(self):
        wire = Wire()
        starts = []
        def local(*args):
            starts.append(args[1])
            raise sp.TimeoutExpired(["gladsheim", "private"], 40)
        b = Bridge(wire, dict(desktop=False), ":memory:", local)
        self.addCleanup(b.db.close)
        root = wire.post("!glad chat Question")
        b.tick()
        b.tick()
        self.assertEqual(starts, ["mm-"+root])
        self.assertEqual(wire.out[0][0], root)
        self.assertIn("Start", wire.out[0][1])
        self.assertNotIn("private", str(wire.out))

    def test_command_prefix(self):
        wire = Wire()
        calls = []
        def local(*args):
            calls.append(args)
            return dict(id="room", jobs=[dict(job="first", seat="a", state="reserved")])
        b = Bridge(wire, dict(desktop=False, conversation=True), ":memory:", local)
        self.addCleanup(b.db.close)
        b.since = 0
        root = wire.post("!glad chat Question")
        b.tick()
        wire.post("!Glad stop", root)
        wire.post("!GLADd typo")
        b.tick()
        self.assertIn(("stop", "room"), calls)
        self.assertEqual([a[1] for a in calls if a[0]=="--send-id"], ["mm-"+root])
        wire.members = lambda: {"x"*26}
        wire.api = lambda path: dict(username="reader")
        wire.post("!gLaD readers")
        b.tick()
        self.assertEqual(wire.readers, wire.members())

    def test_received_command_expires(self):
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: self.fail(args))
        self.addCleanup(b.db.close)
        root = wire.post("Question")
        msg = wire.post("!glad next Too late", root)
        wire.allowed = False
        b.tick()
        self.assertTrue(b.one("SELECT 1 FROM received WHERE id=?", msg))
        wire.allowed = True
        with patch("bridge.now", return_value=now()+121000):
            b.tick()
            b.tick()
        (thread, text), = wire.out
        self.assertEqual(thread, root)
        self.assertIn("abgelaufen", text)
        self.assertIn("nicht ausgeführt", text)

    def test_outage_log(self):
        from contextlib import redirect_stderr
        from io import StringIO
        wire = Wire()
        wire.members = lambda: set()
        wire.recent = Mock(side_effect=[TimeoutError("read timed out"), OSError("down"),
                                        [], [], [], [], [], [], [], KeyboardInterrupt])
        refused = Blocked("Check local engine and turn state")
        refused.detail = "Unsupported protocol"
        call = Mock(side_effect=[[], sp.TimeoutExpired(["gladsheim","private"],40), Blocked("down"),
                                 [], [], refused, []])
        b = bridge_module.Bridge(wire, dict(shared_defaults=True, desktop=False), ":memory:", call)
        self.addCleanup(b.db.close)
        b.publish_desktop = lambda: b.call("chat-queue", b.scope)
        log = StringIO()
        with tempfile.TemporaryDirectory() as tmp:
            config = Path(tmp)/"config"
            config.write_text('{"language":"de"}')
            with patch("sys.argv", ["bridge", str(config), str(Path(tmp, "state")), "credential"]), \
                    patch("bridge.Channel", return_value=wire), patch("bridge.Bridge", return_value=b), \
                    patch("sources.refresh"), patch("bridge.time.sleep"), redirect_stderr(log):
                self.assertRaises(KeyboardInterrupt, bridge_module.main)
        lines = log.getvalue().splitlines()
        self.assertEqual(len(lines), 6, lines)
        self.assertIn("Mattermost", lines[0])
        self.assertIn("read timed out", lines[0])
        self.assertIn("Mattermost recovered", lines[1])
        self.assertIn("engine", lines[2].lower())
        self.assertIn("40", lines[2])
        self.assertIn("Engine recovered", lines[3])
        self.assertIn("Unsupported protocol", lines[4])
        self.assertEqual(lines[5], lines[3])
        self.assertNotIn("private", log.getvalue())

    def test_room_commands(self):
        # Check what the dispatcher handles independently of the spelling suggestions.
        import ast
        import inspect
        import textwrap
        handled = set(bridge_module.addressing.SEATS)
        for handler in (Bridge.incoming, Bridge.mobile, Bridge.room_report, bridge_module.fresh.command):
            tree = ast.parse(textwrap.dedent(inspect.getsource(handler)))
            for node in ast.walk(tree):
                if (isinstance(node, ast.Compare) and isinstance(node.left, ast.Name)
                        and node.left.id == "op" and isinstance(node.ops[0], (ast.Eq, ast.In))):
                    handled.update(v.value for v in ast.walk(node.comparators[0])
                                   if isinstance(v, ast.Constant) and isinstance(v.value, str))
        self.assertIn('op.startswith("@")', inspect.getsource(Bridge.incoming))
        handled.add("@a")
        load("en")
        self.addCleanup(load, "de")
        groups = bridge_module.manual_groups() + bridge_module.manual_code()
        manual = {cmd.lower() for _, rows in groups for cmd, _ in rows}
        self.assertEqual(handled, bridge_module.KNOWN)
        for key, label, value in engine("room-keys"):
            if value.startswith("!glad "):
                command = value[6:].lower()
                self.assertIn(command, manual, (key, label))
                self.assertIn(command.split()[0], handled, (key, label))

    def test_misspelled_command(self):
        wire = Wire()
        b = Bridge(wire, dict(conversation=True), ":memory:", lambda *args: self.fail(args))
        self.addCleanup(b.db.close)
        root = wire.post("Question")
        b.bind(root, "room", bridge_module.signature(wire.get(root)), False)
        for thread in ("", root):
            post = wire.get(wire.post("!glad exprot answer this", thread))
            b.incoming(post)
            b.incoming(post)
            self.assertIn("!glad export", wire.out[-1][1])
            self.assertIn("!glad help all", wire.out[-1][1])
        self.assertEqual(len(wire.out), 2)
        b.incoming(wire.get(wire.post("!glad grnat", root)))
        self.assertNotIn("grant", wire.out[-1][1])
        self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_short_step_replies(self):
        for text, route in [("2", "step"), ("ok", "step"), ("JA", "step"), ("Nein", "step"),
                            ("stop", "stop"), ("0", "invalid"), ("4", "invalid"), ("-1", "invalid"),
                            ("2 Fragen", "discuss"), ("nein", "discuss"), ("2", "closed"),
                            ("2", "quote"), ("2", "stale")]:
            with self.subTest(text=text, route=route):
                wire = Wire()
                step = dict(kind="decision", job="one", answers=["1","2","3","ok","stop"],
                            options=[dict(name="Nein" if route == "step" else "Später")], open=route!="closed")
                view = dict(id="room", jobs=[dict(job="one", seat="b", state="done", forseti="step")])
                sends = []
                def local(*args):
                    if args[0] == "forseti":
                        if "--answer" in args:
                            self.assertEqual(args[-1], text)
                            if route == "invalid":
                                raise Blocked()
                            if text == "stop":
                                return dict(move="stop", summary=dict(settled=[], open=[]))
                            return dict(move="step", seat="b")
                        if route == "stale":
                            view["jobs"][-1]["job"] = "two"
                        return step
                    if args[0] == "--send-id":
                        sends.append(args)
                        return dict(id="room", jobs=[dict(job="new",seat=s,state="reserved") for s in "ab"])
                    return view
                b = Bridge(wire, dict(desktop=False, conversation=True), ":memory:", local)
                self.addCleanup(b.db.close)
                root = wire.post("Question")
                b.bind(root, "room", bridge_module.signature(wire.get(root)), False)
                post = wire.get(wire.post(text, root))
                post["create_at"] = b.since+1
                with patch.object(b, "quoted", return_value=route=="quote"):
                    b.incoming(post)
                if route in ("invalid","stop","quote","stale"):
                    self.assertFalse(sends)
                    hint = dict(invalid="1, 2, 3", stop="Abgebrochen", quote="Zitat fehlt", stale="gewechselt")
                    self.assertIn(hint[route], wire.out[-1][1])
                else:
                    send, = sends
                    self.assertIn("challenge" if route=="step" else "discuss", send)
                    self.assertEqual("--step" in send, route=="step")
                    self.assertEqual(send[send.index("--after")+1], "one")

    def test_revisit_dates_and_finding_notes(self):
        wire = Wire()
        calls = []
        note = "place not found in this commit · earlier rejected as P3: Beleg fehlt"
        point = dict(kind="point", number=1, version=1, ready=True, status="deferred", guard="g",
                     revisit="2099-01-15", place_note=note, question="Gilt das?", excerpt="Text")
        view = dict(id="room", jobs=[], phase="open", can=dict(record="ok"), points=[point])
        def local(*args):
            calls.append(args)
            if args[0]=="waiting":
                return dict(items=[point])
            if args[0]=="why":
                return "Revisit 2099-01-15"
            if "--revisit=2099-02-31" in args or "--revisit=2000-01-01" in args:
                error=Blocked()
                error.detail="Choose today or a later date, for example 2030-01-15."
                raise error
            return view
        b=Bridge(wire,dict(desktop=False),":memory:",local)
        self.addCleanup(b.db.close)
        root=wire.post("Frage")
        stamp=bridge_module.signature(wire.get(root))
        b.bind(root,"room",stamp,False)
        b.point_card(root,"room",root,stamp)
        for text in ("Wiedervorlage am 2099-01-15","Stelle in diesem Commit nicht gefunden","früher verworfen als P3"):
            self.assertIn(text,wire.out[-1][1])
        def send(text):
            b.incoming(wire.get(wire.post("!glad "+text,root)))
            return wire.out[-1][1]
        for op,subject,date,action in (("defer","P1","15.01.2099","resolve"),("decide","Ja","2099-01-15","decide")):
            self.assertIn("Wiedervorlage am 2099-01-15",send(f"{op} {subject} bis {date} | Grund"))
            self.assertTrue(any(c[0]==action and "--revisit=2099-01-15" in c and c[-1]=="Grund" for c in calls))
            for bad in ("31.02.2099","2000-01-01"):
                self.assertIn("zum Beispiel",send(f"{op} {subject} bis {bad} | Grund"))
        view["phase"]="decided"
        self.assertIn("Wiedervorlage am 2099-01-15",send("revisit 15.01.2099"))
        self.assertIn("Wiedervorlage am 2099-01-05",send("revisit 5.1.2099"))
        send("decide Wir behalten v1 bis Freitag | Grund")
        decided=next(c for c in reversed(calls) if c[0]=="decide")
        self.assertIn("Wir behalten v1 bis Freitag",decided)
        self.assertFalse(any(x.startswith("--revisit") for x in decided))
        self.assertIn("gelöscht",send("revisit ohne"))
        self.assertEqual(calls[-1],("revisit","room","--","none"))

    def test_due_thread_comes_before_newer_threads(self):
        wire=Wire()
        def local(*args):
            if args[0]=="due-rooms":
                return ["old"]
            if args[1]=="old":
                return dict(items=[dict(kind="decision",due=True,room="Alt",revisit="2026-01-01")])
            return dict(items=[dict(kind="reveal",room="Neu")])
        b=Bridge(wire,dict(desktop=False),":memory:",local)
        self.addCleanup(b.db.close)
        for room in ["old",*map(str,range(9))]:
            root=wire.post("Frage")
            b.bind(root,room,bridge_module.signature(wire.get(root)),False)
        body=b.pending_threads(1)
        self.assertLess(body.index("Beschluss · fällig"),body.index("Bewertung abgeschlossen"))
        self.assertIn("!glad weiter",body)
        self.assertIn("!glad revisit ohne",body)

    def test_board_moves_resumes_and_stops_silently(self):
        wire=Wire()
        data=dict(waiting=[],running=[],finished=[],more=0)
        calls=[]
        def local(*args):
            calls.append(args)
            return data
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/"bridge.db"
            b=Bridge(wire,dict(desktop=False),path,local)
            root=wire.post("Frage")
            b.bind(root,"room",bridge_module.signature(wire.get(root)),False)
            def send(command="!glad board"):
                b.incoming(wire.get(wire.post(command)))
                return b.one("SELECT post FROM board")
            first=send()
            self.assertIn("anheften",wire.get(first)["message"])
            self.assertNotIn("Wartet",wire.get(first)["message"])
            self.assertEqual(calls,[("board","room")])
            b.db.close()
            b=Bridge(wire,dict(desktop=False),path,local)
            self.addCleanup(b.db.close)
            def refresh():
                b.db.execute("UPDATE board SET checked=0")
                b.board()
            item=dict(id="room",question="Was fehlt @all?")
            data.update(waiting=[dict(item,kind="point",number=2,due=True)],
                        running=[dict(item,kind="round",since=1000,steps=2)],
                        finished=[dict(item,kind="open")],more=4)
            b.board()
            self.assertEqual(len(calls),1)
            refresh()
            refresh()
            self.assertEqual(len(wire.updates),1)
            body=wire.get(first)["message"]
            for word in ("Wartet auf dich","Läuft gerade","Zuletzt fertig","fällig","Schritt 2",root,
                         "und 4 weitere, siehe !glad inbox"):
                self.assertIn(word,body)
            self.assertNotIn("@all",body)
            second=send()
            self.assertNotEqual(first,second)
            self.assertIn("umgezogen",wire.get(first)["message"])
            self.assertIsNone(send("!glad board off"))
            card=send()
            wire.posts[card].update(message="Stand vor dem Verbindungsabbruch")
            refresh()
            self.assertIn("Wartet auf dich",wire.get(card)["message"])
            wire.posts[card].update(delete_at=now())
            before=len(wire.posts),len(calls)
            refresh()
            self.assertIsNone(b.one("SELECT post FROM board"))
            self.assertEqual(before,(len(wire.posts),len(calls)))
            card=send()
            wire.posts[card].update(delete_at=now())
            self.assertNotIn(send(),(None,card))

    def test_ask_points_once(self):
        wire=Wire()
        root=wire.post("Frage")
        calls=[]
        def local(*args):
            calls.append(args)
            if args[0]=="show":
                return dict(id="room",jobs=[dict(job="one",state="done",seat="a",answer="Beleg")],
                            points=[dict(number=n,source="one") for n in (1,2)])
            if args[0]=="check":
                if args[2]=="P9,P2":
                    raise Blocked()
                return dict(approve="123456789a",points=[dict(number=n,question="Warum?",excerpt="Zeile "+str(n)) for n in (1,2)])
            if args[0]=="--send-id":
                return dict(id="room",jobs=[dict(job="two",seat="b",state="reserved")])
            self.fail(args)
        b=Bridge(wire,dict(desktop=False),":memory:",local)
        self.addCleanup(b.db.close)
        b.bind(root,"room",bridge_module.signature(wire.get(root)),False)
        def ask(text):
            b.incoming(wire.get(wire.post("!glad ask "+text,root)))
            return wire.out[-1][1]
        self.assertIn("veröffentlichte Aussagen",ask("P1 P2"))
        b.db.execute("INSERT INTO outbox VALUES('answer-one-0','receipt')")
        self.assertIn("offene Punkte",ask("P9 P2"))
        self.assertIn("Eine Antwort von A",ask("P1 P2"))
        self.assertEqual(calls[-1][-1],"")
        body=ask("B P1 P2 | Warum?")
        for word in ("von B","Zeile 1","Zeile 2","jetzt 123456789a"):
            self.assertIn(word,body)
        self.assertFalse(any("--send-id" in call for call in calls))
        ask("B P1 P2 | Warum? jetzt 123456789a")
        sends=[call for call in calls if "--send-id" in call]
        self.assertEqual(len(sends),1)
        self.assertEqual(sends[0][3:],("check","room","P1,P2","b","--after","one","--approve","123456789a","--","Warum?"))

    def test_inbox_reveal(self):
        wire = Wire()
        title = "Was\n[jetzt](x) **@all** `@here` " + "ü"*70 + "Ende"
        item = dict(kind="reveal", room=title, age=20)
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: [] if args[0]=="due-rooms" else dict(items=[item]))
        self.addCleanup(b.db.close)
        root = wire.post("Question")
        stamp = bridge_module.signature(wire.get(root))
        b.bind(root, "room", stamp, False)
        text = b.pending_threads(1)
        self.assertIn(r"Was \[jetzt\]\(x\) \*\*@", text)
        self.assertIn("… · ", text)
        self.assertIn(time.strftime("%Z")+"]("+wire.permalink(root)+")", text)
        self.assertNotIn("@all", text)
        self.assertNotIn("@here", text)
        self.assertNotIn("Ende", text)
        self.assertIn("Bewertung abgeschlossen", text)
        b.point_card(root, "room", root, stamp)
        self.assertIn("!glad reveal", wire.out[-1][1])

    def test_inbox_leaves_out_deleted_rooms(self):
        for desktop in (False, True):
            with self.subTest(desktop=desktop):
                def local(*args):
                    if args[0] == "due-rooms":
                        return []
                    if args[1] == "gone":
                        error = Blocked("Check local engine and turn state")
                        error.detail = "This room was deleted."
                        raise error
                    if args[1] == "lost":
                        raise Blocked("Check local engine and turn state")
                    return dict(items=[dict(kind="reveal", room="Current", age=1)], mattermost=scope)
                scope = None
                wire = Wire()
                b = Bridge(wire, dict(desktop=desktop), ":memory:", local)
                self.addCleanup(b.db.close)
                scope = b.scope
                for name in ("gone", "current"):
                    root = wire.post(name)
                    b.bind(root, name, bridge_module.signature(wire.get(root)), False)
                text = b.pending_threads(1)
                self.assertIn("Current", text)
                self.assertNotIn("nicht verifizierbar", text)
                root = wire.post("lost")
                b.bind(root, "lost", bridge_module.signature(wire.get(root)), False)
                self.assertIn("1 Threads nicht verifizierbar", b.pending_threads(1))

    def test_post_parts(self):
        b = Bridge(Wire(), dict(desktop=False), ":memory:", lambda *args: None)
        self.addCleanup(b.db.close)
        for sep in ("\n\n", "\n", " ", ""):
            text = "a"*3000 + sep + "b"*1500
            parts = list(b.parts("test", text))
            first, second = parts
            self.assertTrue(first[0].endswith("-0"))
            if sep:
                self.assertTrue(first[1].endswith(sep))
            bodies = [body.split("\n\n",1)[1] for _,body in parts]
            self.assertTrue(second[0].endswith("-"+str(len(bodies[0]))))
            self.assertEqual("".join(bodies), text)
        for fence in ("```", "~~~~", "````"):
            text = fence+"rust\n" + "    let n = 7;\n"*700 + fence
            parts = list(b.parts("test", text, head="Antwort 1 · "))
            self.assertEqual(parts, list(b.parts("test", text, head="Antwort 1 · ")))
            for n, (_,body) in enumerate(parts, 1):
                self.assertLessEqual(len(body), 3500)
                self.assertTrue(body.startswith(f"Antwort 1 · Teil {n} von {len(parts)}\n\n{fence}rust\n"))
                self.assertTrue(body.endswith(fence))
                self.assertEqual(body.count(fence), 2)

    def test_old_answer_resumes_at_old_offset(self):
        wire = Wire()
        text = "a"*3100+"\n\n"+"b"*5200
        job = dict(job="first", seat="a", state="done", answer=text,
                   limits=[dict(provider="claude", status="warning", window="five_hour")])
        view = dict(id="room", jobs=[job], phase="open")
        root = wire.post("!glad chat Question")
        cfg = dict(desktop=False)
        with tempfile.TemporaryDirectory() as tmp:
            db = Path(tmp)/"bridge"
            b = Bridge(wire, cfg, db, lambda *args: view)
            b.incoming(wire.get(root))
            key = root+"-first-0"
            b.publish_answer(root, "room", "first", key, "**A** · `claude:fixture:low` · Antwort 1\n\n"+text[:3500])
            b.db.execute("UPDATE outbox SET receipt=NULL WHERE id=?", (key,))
            b.db.close()
            b = Bridge(wire, cfg, db, lambda *args: view)
            self.addCleanup(b.db.close)
            b.tick()
            b.tick()
            self.assertFalse(b.one("SELECT 1 FROM pending"))
            self.assertTrue(bridge_module.addressing.published(b, job))
            self.assertEqual(sum(body.count("b") for _,body in wire.out[1:]), 5200)
            self.assertEqual(sum(body.count("a"*3100) for _,body in wire.out), 1)

    def test_live_assignment(self):
        wire = Wire()
        step = dict(steps=2, last="rg `@all`", quiet=17, partial="Secret")
        order = dict(state="running", plan=dict(ticket="t"))
        view = dict(phase="open", implementation=dict(state="running", ticket="t", progress=step))
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: order if args[0]=="work" else view)
        self.addCleanup(b.db.close)
        root = wire.post("Review")
        b.bind(root, "room", bridge_module.signature(wire.get(root)), False)
        b.db.execute("INSERT INTO work_threads VALUES('room',?,'t')", (root,))
        msg = wire.post("!glad work", root)
        b.incoming(wire.get(msg))
        self.assertIn("Schritt 2", wire.out[0][1])
        self.assertIn("seit 17 s", wire.out[0][1])
        self.assertNotIn("@all", wire.out[0][1])
        self.assertNotIn("Secret", wire.out[0][1])
        step.update(steps=3, last="Thinking")
        with patch.object(time, "monotonic", side_effect=itertools.count(100, 5)):
            bridge_module.assignment.refresh(b)
            self.assertIn("Denkt nach", wire.out[0][1])
            view["phase"] = "blind"
            bridge_module.assignment.refresh(b)
            self.assertIn("Schritt 3", wire.out[0][1])
            self.assertNotIn("Denkt nach", wire.out[0][1])
            self.assertNotIn("17 s", wire.out[0][1])
            view["implementation"]["ticket"] = "other"
            bridge_module.assignment.refresh(b)
            self.assertNotIn("Schritt", wire.out[0][1])
        self.assertEqual(len(wire.out), 1)
        self.assertFalse(b.work_posts)

    def test_key_reports(self):
        wire, calls = Wire(), []
        view = dict(id="room", purpose="chat", phase="decided",
                    jobs=[dict(job="one", seat="a", state="done", shared=True)],
                    points=[dict(number=1, question="Wieso?", status="confirmed", excerpt="Auszug")])

        def local(*args):
            calls.append(args)
            if args[0] == "show":
                return view
            if args[0] == "catch-up":
                return dict(points=[], new=[dict(job="one", author="A", question="Was?", answer="Neu!")])
            if args[0] == "highlights":
                return [[0, "Question", "Wieso?"]]
            if args[0] == "compare":
                if view.get("previous"):
                    return "Question changed\n- old\n+ new"
                raise Blocked()
            if args[0] == "name":
                if args[-2] != "b":
                    raise Blocked()
                return view
            return dict(text="# Decision record\n\n    @all " + "ü"*7100,
                        secrets=dict(count=1,committed=False,places=[dict(file="export",line=4,kind="GitLab")]))

        b = Bridge(wire, dict(desktop=False), ":memory:", local)
        self.addCleanup(b.db.close)
        root = wire.post("Question")
        b.bind(root, "room", bridge_module.signature(wire.get(root)), False)

        def send(command):
            wire.out.clear()
            b.incoming(wire.get(wire.post("!glad "+command, root)))
            self.assertTrue(all(r == root and len(t) <= 3500 for r,t in wire.out))
            return "".join(t for _,t in wire.out)

        for command, args in [("export", ("export","room")), ("export lesbar", ("reading-copy","room")),
                              ("adr P1 P2", ("adr","room","--point","1","--point","2")), ("adr", ("adr","room"))]:
            body = send(command)
            self.assertIn("Beschlussprotokoll", body)
            self.assertIn("1 Stelle", body)
            self.assertIn("Export:4 GitLab", body)
            self.assertNotIn("@all", body)
            self.assertEqual(body.count("ü"), 7100)
            self.assertTrue(wire.out[-1][1].split("\n\n",1)[1].startswith("    ü"))
            self.assertEqual(calls[-1], args)
        self.assertIn("Kein Vergleich", send("vergleich"))
        view["previous"] = {"id":"older"}
        self.assertIn("Frage geändert\n- old\n+ new", send("vergleich"))
        self.assertIn("bestätigt", send("punkte"))
        self.assertIn("Frage · Antwort 1", send("highlights"))
        self.assertIn("Neu!", send("neu"))
        self.assertEqual(calls[-2:], [("catch-up", "room"), ("catch-up", "room", "--through", "one")])
        view["jobs"][0]["shared"] = False
        self.assertNotIn("Neu!", send("neu"))
        self.assertEqual(calls[-1], ("catch-up", "room"))
        self.assertIn("private", send("export"))
        view["phase"] = "open"
        self.assertIn("heißt jetzt", send("name B Skeptiker"))
        self.assertEqual(calls[-1], ("name", "room", "--", "b", "Skeptiker"))
        self.assertIn("prüfen", send("name Z Name"))
        for bad in ("export privat", "adr P0", "adr 1", "neu alles"):
            send(bad)
            self.assertEqual(calls[-1], ("show", "room"))
        view["phase"] = "blind"
        for command in ("export", "adr P1", "neu", "punkte", "vergleich", "highlights"):
            self.assertIn("verdeckt", send(command).lower())
            self.assertEqual(calls[-1], ("show", "room"))

    def test_change_group_in_thread(self):
        wire, starts = Wire(), []
        group = dict(name="Team", size=1, roles={}, profiles={"a": "claude:fixture:low"})
        def local(*args):
            if args[0] == "show":
                return dict(id="old", jobs=[])
            self.assertIn("change-group", args)
            self.assertEqual(args[-2:], ("--", "Team"))
            if "--approve" not in args:
                return dict(group=group, turns=4, hours=2, question="Frage?", history="Verlauf", code="1234567890")
            if args[args.index("--approve")+1] != "1234567890":
                raise Blocked()
            starts.append(args)
            return dict(id="new", jobs=[dict(job="one", seat="a", state="ready")],
                        launch=dict(pair=[group["profiles"]["a"]], source="Team"))
        b = Bridge(wire, dict(conversation=True), ":memory:", local)
        self.addCleanup(b.db.close)
        root = wire.post("Question")
        b.bind(root, "old", bridge_module.signature(wire.get(root)), False)
        command = "!glad wechsel Team"
        b.incoming(wire.get(wire.post(command)))
        self.assertIn("im Thread", wire.out[-1][1])
        b.incoming(wire.get(wire.post(command, root)))
        preview = wire.out[-1][1]
        for part in ("Frage?", "Verlauf", "claude:fixture:low", "4 Antworten", "2 Stunden"):
            self.assertIn(part, preview)
        confirm = re.search(r"!glad wechsel Team jetzt \w+", preview)[0]
        b.incoming(wire.get(wire.post(confirm[:-1]+"1", root)))
        foreign = wire.get(wire.post(confirm, root))
        foreign["user_id"] = "r"*26
        b.incoming(foreign)
        self.assertFalse(starts)
        self.assertEqual(b.one("SELECT room FROM active_threads WHERE root=?",root), "old")
        post = wire.get(wire.post(confirm, root))
        b.incoming(post)
        b.incoming(post)
        self.assertEqual(len(starts), 1)
        self.assertEqual(b.one("SELECT room FROM active_threads WHERE root=?",root), "new")
        self.assertEqual(b.one("SELECT room FROM rooms WHERE root=?",root), "old")

    def test_reveal_marks_the_finding_without_changing_the_answer(self):
        wire=Wire()
        job=dict(job="one",seat="a",state="done",answer="FINDING high x:5 Fehler")
        point=dict(source="one",number=2,paragraph=1,
                   place_note="place not found in this commit · earlier rejected as P3: @all")
        view=dict(id="room",jobs=[job],phase="open",points=[point],
                  criterion_table="Criterion | A | B\nC2 | not met | not checked · Hilfe")
        b=Bridge(wire,dict(desktop=False),":memory:",lambda *args:view)
        self.addCleanup(b.db.close)
        root=wire.post("Frage")
        b.bind(root,"room",bridge_module.signature(wire.get(root)),False)
        msg=wire.post("!glad reveal",root)
        b.track(wire.get(msg),root,[job],"publish")
        b.tick()
        text=next(body for _,body in wire.out if job["answer"] in body)
        self.assertIn("P2 · Absatz 1 · Stelle in diesem Commit nicht gefunden",text)
        self.assertIn("früher verworfen als P3",text)
        self.assertTrue(any("C2 | nicht erfüllt | nicht geprüft · Hilfe" in t for _,t in wire.out))
        report=bridge_module.german_record("## Criterion verdicts\n\n    Criterion | A | B\n    C2 | not met | not checked · Hilfe\n\n"
                                           "Assignment criterion verdicts\n\n    Criterion | A\n    C1 | met · Test\n")
        self.assertIn("## Urteile je Kriterium\n\n    Kriterium | A | B\n    C2 | nicht erfüllt | nicht geprüft", report)
        self.assertIn("Urteile je Auftragskriterium\n\n    Kriterium | A\n    C1 | erfüllt", report)
        self.assertNotIn("@all",text)

    def test_partial_reveal(self):
        wire = Wire()
        view = dict(id="room", phase="blind", can=dict(partial=True),
                    jobs=[dict(job="one", state="done"), dict(job="two", state="ready")])
        reveals = []
        def local(*args):
            if args == ("reveal-partial", "room"):
                reveals.append(args)
                view["jobs"][1].update(state="done", omission="missing")
                view["phase"] = "open"
                view["can"]["partial"] = False
            else:
                self.assertEqual(args, ("show", "room"))
            return view
        b = Bridge(wire, dict(desktop=False), ":memory:", local)
        self.addCleanup(b.db.close)
        root = wire.post("Question")
        b.bind(root, "room", bridge_module.signature(wire.get(root)), False)
        def send(command):
            b.incoming(wire.get(wire.post(command, root)))
            return wire.out[-1][1]
        preview = "!glad reveal teil"
        confirm = re.search(r"!glad reveal teil jetzt \w+", send(preview))[0]
        send(preview)
        send(confirm)
        send(preview+" ja")
        self.assertFalse(reveals)
        confirm = re.search(r"!glad reveal teil jetzt \w+", send(preview))[0]
        send(confirm)
        send(confirm)
        self.assertEqual(len(reveals), 1)
        self.assertEqual(json.loads(b.one("SELECT jobs FROM pending")), ["one"])

    def test_partial_reveal_from_another_thread(self):
        view = dict(id="room", phase="blind", can=dict(partial=True),
                    jobs=[dict(job="one", seat="a", state="done", answer="First"), dict(job="two", seat="b", state="ready")])
        def local(*args):
            if args[0] == "reveal-partial":
                view["jobs"][1].update(state="done", omission="missing")
                view.update(phase="open", can=dict(partial=False))
            return view
        wire, b, root = self.linked(local)
        b.track(wire.get(root), root, view["jobs"], "blind")
        other = wire.post("Second thread")
        b.handled(other)
        b.db.execute("INSERT INTO links VALUES(?,?,?)", (other, root, bridge_module.signature(wire.get(other))))
        b.incoming(wire.get(wire.post("!glad reveal partial", other)))
        confirm = re.search(r"!glad reveal teil jetzt \w+", wire.out[-1][1])[0]
        b.incoming(wire.get(wire.post(confirm, other)))
        self.assertEqual(b.db.execute("SELECT root,jobs FROM pending").fetchall(), [(other, '["one"]')])

    def test_partial_reveal_keeps_the_project_test(self):
        for thread in ("same", "other"):
            with self.subTest(thread=thread):
                people = [dict(seat=s, label=s.upper()) for s in "ab"]
                view = dict(id="room", phase="blind", can=dict(partial=True), participants=people,
                            jobs=[dict(job="one", seat="a", state="ready"),
                                  dict(job="two", seat="b", state="done", answer="Second")],
                            project_test=dict(command=["cargo","test"], passed=False, output="", summary="failed"))
                def local(*args):
                    if args[0] == "reveal-partial":
                        view["jobs"][0].update(state="done", omission="missing")
                        view.update(phase="open", can=dict(partial=False))
                    return view
                wire, b, root = self.linked(local)
                b.track(wire.get(root), root, view["jobs"], "blind")
                place = root
                if thread == "other":
                    place = wire.post("Second thread")
                    b.handled(place)
                    b.db.execute("INSERT INTO links VALUES(?,?,?)", (place, root, bridge_module.signature(wire.get(place))))
                b.incoming(wire.get(wire.post("!glad reveal partial", place)))
                confirm = re.search(r"!glad reveal teil jetzt \w+", wire.out[-1][1])[0]
                b.incoming(wire.get(wire.post(confirm, place)))
                for _ in range(3):
                    b.tick()
                self.assertEqual(sum("nicht bestanden" in text for _, text in wire.out), 1)
                self.assertEqual(sum("Second" in text for where, text in wire.out if where == place), 1)
                self.assertIsNone(b.one("SELECT 1 FROM pending"))

    def test_tally(self):
        wire=Wire()
        calls=[]
        row=dict(turns=3,writer=1,reviewer=2,findings=2,confirmed=1,fixed=1,rejected=0,
                 deferred=0,open=1,alone=1,no_location=1,not_checkable=2,tool_issues=0,unanswered=0,
                 input=100,cached=31,output=5,reported_usd=None,**{"pass":1,"fix":1,"question":0})
        rows=[dict(row,profile="running session"),dict(row,profile="codex:small:low",path="private"),
              dict(row,profile="claude:small:low",reported_usd=.0029057)]
        def local(*args):
            calls.append(args)
            return dict(rows=rows,days=30 if len(args)>1 else None)
        b=Bridge(wire,dict(desktop=False),":memory:",local)
        self.addCleanup(b.db.close)
        short,full=b.guide("unused",True),bridge_module.manual(bridge_module.manual_groups()+bridge_module.manual_code())
        self.assertIn("!glad help all",short)
        self.assertIn("!glad tally 30",full)
        # One command per line. The short help fits a phone screen, the long one a single post.
        self.assertLess(len(short.splitlines()),14)
        self.assertLess(len(full),8000)  # Mattermost accepts 16383 characters.
        self.assertTrue(all(len(line)<140 and line.count("`!glad ")<2 for line in full.splitlines()))
        other=wire.get(wire.post("!glad tally"))
        other["user_id"]="r"*26
        b.incoming(other)
        self.assertFalse(wire.out)
        for bad in ("0","-1","30 mehr","4294967296"):
            b.incoming(wire.get(wire.post("!glad tally "+bad)))
            self.assertIn("positive Anzahl Tage",wire.out[-1][1])
        self.assertFalse(calls)
        b.incoming(wire.get(wire.post("!glad tally")))
        body=wire.out[-1][1]
        for expected in ("|Profil|Befunde|Bestätigt|","Nicht prüfbar","Behoben zählt auch als bestätigt",
                         "Gelöschte Räume","|100|31|5|–|","|100|31|5|0,0029|","Werkzeugprobleme"):
            self.assertIn(expected,body)
        self.assertEqual(body.count("Laufende Sitzung"),1)
        self.assertNotIn("private",body)
        rows.extend(dict(row,profile=f"codex:fixture-{i}:high") for i in range(150))
        wire.out.clear()
        command=wire.get(wire.post("!glad tally 30"))
        b.incoming(command)
        b.incoming(command)
        self.assertEqual(calls,[("tally",),("tally","--days","30")])
        self.assertGreater(len(wire.out),2)
        for root,post in wire.out:
            self.assertEqual(root,command["id"])
            self.assertLessEqual(len(post.encode()),3500)
            self.assertIn("letzte 30 Tage",post)
            if "fixture-" in post:
                self.assertIn("|Profil|",post)
        self.assertEqual(sum(p.count("fixture-") for _,p in wire.out),300)
        rows.clear()
        b.incoming(wire.get(wire.post("!glad tally 1")))
        self.assertIn("Keine Antworten oder Befunde",wire.out[-1][1])

    def test_inbox_scope(self):
        from bridge import signature
        wire=Wire()
        requests=[]
        def local(*args):
            if args[0]=="due-rooms":
                self.assertEqual(set(args[1:]),set(map(str,range(10))))
                return []
            self.assertEqual(len(args),2)
            self.assertEqual(args[0],"waiting")
            requests.append(args[1])
            if args[1]=="9":  # returned to the operator: listed, marked, not counted as mine
                return dict(items=[dict(number=4,version=1,status="open",ready=True,
                                        question="needs a test system".ljust(160, ".")+"private tail",**{"with":"operator"})])
            return dict(items=[dict(kind="assignment",status="complete",age=15),
                               dict(kind="forseti",question="Which file?",age=80),
                               dict(number=1,version=2,status="deferred",ready=True,
                                   question="private question",claim="private claim",reason="private reason")])
        b=Bridge(wire,dict(desktop=False,profiles=["claude:fixture:low","codex:fixture:low"]),":memory:",local)
        self.addCleanup(b.db.close)
        roots=[]
        for i in range(10):
            root=wire.post("topic "+str(i))
            roots.append(root)
            b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(root,str(i),signature(wire.get(root))))
        alias=wire.post("follow-up")
        b.db.execute("INSERT INTO links VALUES(?,?,?)",(alias,root,signature(wire.get(alias))))
        wire.posts[roots[5]]["message"]="changed"
        wire.posts[roots[6]]["delete_at"]=1
        current=b.pending_threads(1)
        self.assertEqual(requests,["9","8","7","4","3","2"])
        # The occasion is shown (owner decision 18.12.), claim and reason stay in the thread.
        self.assertIn("Auftrag · fertig, wartet auf Abnahme · vor 0 min",current)
        self.assertIn("Forseti · vor 1 min · Which file?",current)
        self.assertIn("P1v2 vertagt · private question",current)
        self.assertNotIn("private claim",current)
        self.assertNotIn("private reason",current)
        self.assertNotIn(alias,current)
        self.assertIn("2 Threads nicht verifizierbar",current)
        self.assertIn("!glad inbox 2",current)
        self.assertEqual(current.count("P1v2 vertagt"),5)
        self.assertIn("1 bei Betrieb oder Umsetzung",current)
        self.assertIn("P4 [Betrieb] · "+"needs a test system".ljust(160, "."),current)
        self.assertNotIn("private tail",current)
        requests.clear()
        self.assertIn(roots[0],b.pending_threads(2))
        self.assertEqual(requests,["1","0"])
        requests.clear()
        wire.allowed=False
        self.assertNotIn("https://",b.pending_threads(1))
        self.assertFalse(requests)
        channel=Channel.__new__(Channel)
        channel.host="chat.invalid"
        channel.port=8443
        channel.team="t"*26
        channel.api=lambda path: dict(id=channel.team,name="pilot")
        self.assertEqual(channel.permalink(root),"https://chat.invalid:8443/pilot/pl/"+root)
        channel.api=lambda path: dict(id=channel.team,name="../other")
        with self.assertRaises(Blocked):
            channel.permalink(root)

    def test_context_is_local(self):
        wire=Wire()
        commit="a"*40
        cfg={"desktop":False,"profiles":["claude:fixture:low","codex:fixture:low"], "conversation":True,
             "projects":{"sample":{"path":str(Path.cwd()),"revision":commit}}}
        calls=[]
        def local(*args):
            if args[0]=="offer-commit":
                return dict(revision=args[-1])
            calls.append(args)
            self.assertEqual(args, ("show","test-room"))
            return dict(material=dict(purpose="chat",project_revision=None,shared_sources=1),
                        setup=dict(a="Analyst",sources=[dict(text="private source")]),
                        jobs=[dict(answer="private reply")], revision="hidden-brief-hash")

        b=Bridge(wire,cfg,":memory:",local)
        self.addCleanup(b.db.close)
        time.sleep(.005)
        wire.post("Könnt ihr eigentlich den Installationscode von Gjallarhorn sehen?")
        b.tick()
        self.assertIn("Kein Projekt",wire.out[-1][1])
        self.assertIn("sample",wire.out[-1][1])
        wire.post("!glad context sample")
        b.tick()
        self.assertIn(commit,wire.out[-1][1])
        self.assertEqual(calls,[])
        key=wire.post("!glad context")
        b.tick()
        from bridge import signature
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(key,"test-room",signature(wire.get(key))))
        wire.post("!glad context",key)
        b.tick()
        self.assertEqual(calls,[("show","test-room")])
        body=wire.out[-1][1]
        for needle in ("Kein Projekt","Analyst","Quellen: 1","unbekannt","claude:fixture","codex:fixture"):
            self.assertIn(needle,body)
        self.assertNotIn("private",body)
        self.assertNotIn("hidden-brief",body)
        from projects import reply_action
        # A local visibility question inside an ongoing discussion is passive.
        thread=wire.post("Original chat")
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(thread,"other-room",signature(wire.get(thread))))
        b.call=mocked(lambda *args: local("show","test-room"),cfg["profiles"])
        inquiry=wire.post("!glad context",thread)
        b.incoming(wire.get(inquiry))
        self.assertIn("✅",wire.out[-1][1])
        self.assertEqual(reply_action(b,thread,"Let's continue"),"next")

    def test_context_tells_what_history_the_copies_hold(self):
        revision = "a"*40
        view = dict(id="room", jobs=[], material=dict(purpose="review", project_revision=revision),
                    launch=dict(pair=["a","b"], source="home", project=dict(name="demo", revision=revision)))
        full = dict(path=str(Path.cwd()), revision=revision)
        single = dict(full, github_snapshot="org/demo", reserve_mib=128)
        texts = {None: "Je eine Git-Kopie · demo", "full": "mit Historie · demo", "single": "ohne frühere Historie · demo"}
        for start, spec in ((None, None), ("full", full), ("single", single)):
            with self.subTest(start=start):
                wire = Wire()
                b = Bridge(wire, dict(desktop=False, projects=dict(demo=full)), ":memory:", lambda *args: view)
                self.addCleanup(b.db.close)
                root = wire.post("Room")
                b.bind(root, "room", bridge_module.signature(wire.get(root)), False, **(dict(spec=spec) if spec else {}))
                # What the name stands for later says nothing about this room.
                b.projects["demo"] = full if start == "single" else single
                self.assertIn(texts[start], b.context("room", detailed=True)[0])

    def test_started_review_records_its_history(self):
        for snapshot in (False, True):
            with self.subTest(snapshot=snapshot):
                spec = dict(path=str(Path.cwd()), revision="a"*40, **(dict(github_snapshot="org/demo", reserve_mib=128) if snapshot else {}))
                def local(*args):
                    if args[0] == "github-snapshot":
                        return dict(approval="plan", download=False, host="host")
                    return dict(id="new" if args[0] == "--send-id" else "room", jobs=[dict(job="turn"+s, seat=s, state="reserved") for s in "ab"] if args[0] == "--send-id" else [])
                wire, b, root = self.linked(local, projects=dict(demo=spec))
                b.incoming(wire.get(wire.post("!glad source demo Check startup", root)))
                b.incoming(wire.get(wire.post(approve(wire.out[-1][1]), root)))
                self.assertEqual(b.one("SELECT history FROM checkouts WHERE room='new'"), int(not snapshot))

    def test_repository_selection(self):
        from bridge import signature
        inventory_question = lambda text: engine("intent","--",text)["inventory"]
        wire = Wire()
        sha = "a"*40
        spec = dict(path=str(Path.cwd()), revision=sha, github_pinned="org/private")
        cfg = dict(desktop=False, conversation=True, projects={"demo":spec},
                   profiles=["claude:fixture:low","codex:fixture:low"])
        launches = []
        def call(*args):
            if args[0] == "offer-commit":
                self.assertEqual(args[-1],sha)
                return {"revision":sha}
            if args[0] == "show":
                self.assertEqual(args[1],"exhausted")
                return dict(remaining=0, question="DO NOT COPY", material=dict(purpose="chat"))
            self.assertIn("project-chat",args)
            self.assertIn("round-robin",args)
            launches.append(args)
            return dict(id="review",phase="open",jobs=[
                dict(seat=k,job=k,state="reserved") for k in "ab"])
        def post(text, root=""):
            key = wire.post(text,root)
            b.incoming(wire.get(key))
            return key
        def approve_repo(key):
            wire.votes["notice-"+key] = now()
            import projects
            projects.reactions(b,signature)

        with tempfile.TemporaryDirectory() as tmp:
            db = Path(tmp)/"bridge"
            b = Bridge(wire,cfg,db,call)
            time.sleep(.005)
            old = wire.post("Old discussion")
            b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(old,"exhausted",signature(wire.get(old))))
            for text in ("welche repos sind hier freigegeben", "!glad chat welche repos sind hier freigegeben",
                         "Welche Repositories sind verfügbar?", "!glad context", "!glad link", "!glad repos"):
                key = post(text)
                body = wire.out[-1][1]
                self.assertTrue(body.startswith("**Freigegebene Repositories**"))
                for item in ("demo", "Lesezugriff","✅",sha):
                    self.assertIn(item,body)
                self.assertIn("kein",body.lower())
                self.assertNotIn("DO NOT COPY",body)
            self.assertFalse(inventory_question("Welche Repos sind hier freigegeben und weshalb?"))
            post("Not approved",key)
            self.assertIn("Zuerst",wire.out[-1][1])
            post("!glad c Question", key)
            self.assertIn("Zum Start", wire.out[-1][1])
            approve_repo(key)
            self.assertIn("ausgewählt",wire.out[-1][1])
            self.assertFalse(launches)
            b.db.close()
            b = Bridge(wire,cfg,db,call)
            self.addCleanup(b.db.close)
            question = post("Check the installer",key)
            self.assertEqual(len(launches),1)
            self.assertEqual(launches[0][-1],"Check the installer")
            self.assertIn(sha,launches[0])
            self.assertNotIn("DO NOT COPY",str(launches))
            self.assertEqual(b.one("SELECT room FROM active_threads WHERE root=?",key),"review")
            b.incoming(wire.get(question))
            approve_repo(key)
            self.assertEqual(len(launches),1)

    def test_expired_selection_keeps_new_question(self):
        from bridge import signature
        from projects import channel_selection
        wire=Wire()
        cfg=dict(desktop=False,conversation=True,profiles=["claude:fixture:low","codex:fixture:low"],
                 projects={"demo":dict(path=str(Path.cwd()), revision="a"*40)})
        launches=[]
        def local(*args):
            if args[0]=="offer-commit":
                return dict(revision=args[-1])
            if args[0]=="show":
                self.assertEqual(args[1],"old")
                return dict(material=dict(purpose="chat"))
            launches.append(args)
            return dict(id="r",phase="open",jobs=[dict(seat=k,job=k,state="reserved") for k in "ab"])
        b=Bridge(wire,cfg,":memory:",local)
        self.addCleanup(b.db.close)
        old=wire.post("Prior text chat")
        b.db.execute("INSERT INTO inbox VALUES(?)",(old,))
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(old,"old",signature(wire.get(old))))
        selected=wire.post("!glad repos")
        b.tick()
        wire.votes["notice-"+selected]=now()
        b.tick()
        # The previous release promised thread-only selection.
        b.db.execute("UPDATE proposals SET data=json_remove(data,'$.discussion','$.channel','$.topic')")
        self.assertIsNone(channel_selection(b))
        b.db.execute("UPDATE previews SET created=created-601000")
        message=wire.post("!glad d20 What changed overnight?")
        b.tick()
        self.assertFalse(launches)
        for word in ("abgelaufen","W20","What changed overnight?","demo","✅"):
            self.assertIn(word,wire.out[-1][1])
        for text,thread in [("!glad status",""),("!glad help",""),("!glad context",message),
                            ("Noch ein Gedanke zum Build",""),("!glad a Check again",message), ("!glad h Check again","")]:
            wire.post(text,thread)
            b.tick()
            self.assertIn("wartet auf Freigabe",wire.out[-1][1])
            self.assertFalse(launches)
        import projects
        # The source disappears for a while. The question and its place wait.
        spec=b.projects.pop("demo")
        wire.votes["notice-"+message]=now()
        projects.reactions(b,signature)
        self.assertFalse(launches)
        del wire.votes["notice-"+message]
        b.projects["demo"]=spec
        again=wire.post("!glad refresh",message)
        b.tick()
        for word in ("W20","What changed overnight?","✅"):
            self.assertIn(word,wire.out[-1][1])
        wire.votes["notice-"+again]=now()
        projects.reactions(b,signature)
        projects.reactions(b,signature)
        self.assertEqual(len(launches),1)
        self.assertEqual(launches[0][-1],"What changed overnight?")
        self.assertIn("project-chat",launches[0])
        self.assertIn("d20",launches[0])
        self.assertEqual(b.one("SELECT room FROM rooms WHERE root=?",message),"r")

    def test_channel_checkout_scope(self):
        from bridge import signature
        from projects import channel_selection
        wire = Wire()
        cfg = dict(desktop=False, conversation=True, profiles=["claude:fixture:low","codex:fixture:low"],
                   projects={"demo":dict(path=str(Path.cwd()), revision="a"*40)})
        def local(*args):
            if args[0]=="offer-commit":
                return dict(revision=args[-1])
            self.assertEqual(args[0],"show")
            return dict(material=dict(purpose="chat"))
        b = Bridge(wire,cfg,":memory:",local)
        self.addCleanup(b.db.close)
        def post(text,root=""):
            key=wire.post(text,root)
            b.incoming(wire.get(key))
            return key
        def topic(room):
            key=wire.post("Original chat")
            b.db.execute("INSERT INTO inbox VALUES(?)",(key,))
            b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(key,room,signature(wire.get(key))))
            return key
        def select(root=""):
            key=post("!glad repos",root)
            wire.votes["notice-"+key]=now()
            b.tick()
            return key
        prior=topic("earlier")
        selected=select(prior)
        self.assertNotIn("im Kanal",wire.out[-1][1])
        self.assertIsNone(channel_selection(b))
        key=select()
        self.assertIn("im Kanal",wire.out[-1][1])
        self.assertEqual(channel_selection(b),key)
        post("!glad context")
        self.assertIn("ist ausgewählt",wire.out[-1][1])
        post("!glad cancel")
        self.assertIsNone(channel_selection(b))
        key=select()
        b.db.execute("UPDATE previews SET created=created-601000 WHERE root=?",(key,))
        renewal=post("Has the code changed?")
        self.assertIn("abgelaufen",wire.out[-1][1])
        post("!glad status",prior)
        self.assertIn("ausgewählt",wire.out[-1][1])
        post("!glad cancel")
        self.assertIn("verworfen",wire.out[-1][1])
        wire.votes["notice-"+renewal]=now()
        b.tick()
        self.assertFalse(b.one("SELECT 1 FROM proposals WHERE root=?",renewal))
        self.assertFalse(b.one("SELECT 1 FROM previews WHERE root=? AND NOT consumed",renewal))
        key=select()
        self.assertEqual(channel_selection(b),key)
        topic("later")
        self.assertIsNone(channel_selection(b))
        self.assertEqual(b.one("SELECT room FROM active_threads WHERE root=?",prior),"earlier")

    @unittest.skipUnless(os.name=="posix", "uses executable Git fixture")
    def test_channel_project_conversation(self):
        """Reproduce a selection followed by three channel posts, across restarts."""
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            repo=root/"sample"
            repo.mkdir()
            (repo/"sample.txt").write_text("only in the selected checkout")
            def git(*args):
                return sp.check_output(["git",*args],cwd=repo,text=True).strip()
            git("init","-q")
            git("add","sample.txt")
            git("-c","user.name=Tester","-c","user.email=test@example.invalid",
                "-c","commit.gpgSign=false","commit","-qm","Night change fixture")
            sha=git("rev-parse","HEAD")
            for name in ("claude","codex"):
                script=root/name
                shutil.copyfile(Path(__file__).resolve().parents[2]/"tests/fixtures/harness.py",script)
                script.chmod(0o700)
            wire=Wire()
            cfg=dict(desktop=False,conversation=True,profiles=["claude:fixture:low","codex:fixture:low"],
                     projects={"demo":dict(path=str(repo),revision=sha)})
            env=dict(GLADSHEIM_HOME=str(root/"home"),GLADSHEIM_WORK=tmp,CODEX_HOME=login(root),CALL_LOG=str(root/"calls"),
                     PATH=tmp+os.pathsep+os.environ["PATH"])
            with patch.dict(os.environ,env),sp.Popen([os.environ.get("GLADSHEIM_BIN","gladsheim"),"engine","--enable-native"],cwd=tmp) as proc:
                try:
                    for _ in range(100):
                        try:
                            engine("list")
                            break
                        except Blocked:
                            time.sleep(.05)
                    def send(text,thread=""):
                        key=wire.post(text,thread)
                        for _ in range(140):
                            b.tick()
                            if not b.one("select count(*) from pending"):
                                return key
                            time.sleep(.1)
                        self.fail("Round stalled")
                    b=Bridge(wire,cfg,root/"db")
                    time.sleep(.01)
                    prior=send("!glad chat old unrelated chat")
                    prior_id=b.one("select room from rooms where root=?",prior)
                    select=send("welche repos sind hier freigegeben")
                    self.assertIn("im Kanal",wire.out[-1][1])
                    wire.votes["notice-"+select]=now()
                    b.tick()
                    self.assertEqual(len(engine("list")),1)
                    for text,thread in [("!glad status",""),("!glad help",""),("!glad status",select)]:
                        send(text,thread)
                        self.assertIn("ausgewählt",wire.out[-1][1])
                        self.assertIn(sha[:12],wire.out[-1][1])
                        self.assertNotIn("Text ohne Checkout",wire.out[-1][1])
                    self.assertEqual(len(engine("show",prior_id)["jobs"]),2)
                    b.db.close()
                    for i,text in enumerate(("Wir sind auf dem Nightly Stand, wie gehe ich jetzt damit um?",
                                             "!glad d20 Was haltet ihr vom nightly build?",
                                             "Was wurde über Nacht implementiert?")):
                        b=Bridge(wire,cfg,root/"db")
                        msg=send(text)
                        room=b.one("select room from active_threads where root=?",msg)
                        self.assertEqual(room,b.one("select room from active_threads where root=?",select))
                        self.assertNotEqual(room,prior_id)
                        view=engine("show",room)
                        self.assertEqual(view["material"]["project_revision"],sha)
                        self.assertEqual(len(view["jobs"]),2*i+2)
                        for job in view["jobs"][-2:]:
                            self.assertEqual(job["state"],"done")
                            self.assertIn("project fixture",job["answer"])
                            self.assertEqual("D20" in job["discussion"]["summary"],i==1)
                            self.assertTrue(any(r==msg and job["answer"] in body and sha[:8] in body
                                                for r,body in wire.out))
                        b.db.close()
                    b=Bridge(wire,cfg,root/"db")
                    for text,expected in [("!glad context","Git-Gespräch"),("!glad status",sha[:8]),
                                          ("!glad help","!glad w20"),("!glad help all","!glad quote")]:
                        send(text)
                        body=wire.out[-1][1]
                        self.assertIn(expected,body)
                        self.assertNotIn("hält Entwürfe",body)
                    send("!glad pause")
                    send("!glad help")
                    self.assertIn("!glad resume",wire.out[-1][1])
                    send("!glad resume")
                    send("!glad context",prior)
                    self.assertIn("Kein Projekt ausgecheckt",wire.out[-1][1])
                    send("Hey Codex, implementiere die Hilfe und Claude reviewt dann.")
                    self.assertIn("Beschluss",wire.out[-1][1])
                    self.assertEqual(len(engine("show",room)["jobs"]),6)
                    send("!glad decide Add help | installer test | none | Help works | Installer only",msg)
                    work=send("Hey Codex, implementiere die Hilfe und Claude reviewt dann.")
                    self.assertIn("✅",wire.out[-1][1])
                    self.assertIn("Installer only",wire.out[-1][1])
                    self.assertEqual(b.one("SELECT root FROM work_cards"),work)
                    send("!glad work stop")
                    self.assertEqual(engine("work",room,"status")["state"],"draft")
                    send("!glad drop",work)
                    self.assertEqual(engine("work",room,"status")["state"],"cancelled")
                    b.db.close()
                    self.assertEqual(len(engine("show",prior_id)["jobs"]),2)
                    self.assertEqual(len(engine("list")),2)
                finally:
                    proc.terminate()

    def test_repository_offer_guards(self):
        wire = Wire()
        spec = dict(path=str(Path.cwd()),revision="a"*40)
        projects = {}
        cfg = dict(conversation=True,desktop=False,projects=projects,
                   profiles=["claude:fixture:low","codex:fixture:low"])
        def call(*args, **_):
            if args == ("source","list"):
                return dict(sources=[dict(spec,name=name,remote=None,pinned=None,branch="main",newer=False)
                                     for name,spec in projects.items()])
            self.assertEqual(args[0],"offer-commit")
            return {"revision":args[-1]}
        b = Bridge(wire,cfg,":memory:",call)
        self.addCleanup(b.db.close)
        time.sleep(.005)
        def post(text,root=""):
            key = wire.post(text,root)
            b.tick()
            return key
        post("welche repos sind hier freigegeben")
        self.assertIn("kein Projekt freigegeben",wire.out[-1][1])
        self.assertNotIn("✅",wire.out[-1][1])
        projects.update(one=dict(spec),two=dict(spec))
        key = post("!glad link")
        self.assertIn("Nummer",wire.out[-1][1])
        self.assertNotIn("✅",wire.out[-1][1])
        picked = post("2",key)
        self.assertIn("two für beide",wire.out[-1][1])
        wire.votes["notice-"+picked] = now()
        b.tick()
        self.assertIn("ausgewählt",wire.out[-1][1])
        vote = wire.votes.pop("notice-"+picked)
        post("Not after withdrawal",key)
        self.assertIn("zurückgezogen",wire.out[-1][1])
        wire.votes["notice-"+picked] = vote
        projects["two"]["revision"] = "b"*40
        post("Don't send",key)
        self.assertIn("geändert",wire.out[-1][1])
        post("!glad cancel",key)
        key = post("!glad context one")
        wire.cards["notice-"+key]["message"] += " changed"
        wire.votes["notice-"+key] = now()
        b.tick()
        self.assertIn("geändert",wire.out[-1][1])
        key = post("!glad context two")
        wire.votes["notice-"+key] = now()
        b.tick()
        with patch("projects.time.time",return_value=time.time()+601):
            post("No late start",key)
        self.assertIn("abgelaufen",wire.out[-1][1])

    def test_a_failed_pick_keeps_the_numbers(self):
        wire = Wire()
        spec, gone = dict(path=str(Path.cwd()), revision="a"*40), [True]
        projects = dict(one=dict(spec), two=dict(spec, revision="b"*40))
        def call(*args, **_):
            if args[0] == "source":
                return dict(sources=[dict(spec, name=name, remote=None, pinned=None, branch="main", newer=False)
                                     for name, spec in projects.items()])
            if gone[0]:
                raise Blocked("Check local engine and turn state")
            return dict(revision=args[-1])
        b = Bridge(wire, dict(conversation=True, desktop=False, projects=projects), ":memory:", call)
        self.addCleanup(b.db.close)
        b.since = 0
        root = wire.post("!glad link")
        b.tick()
        for gone[0] in (True, False):
            wire.post("!glad pick 2", root)
            b.tick()
            self.assertEqual("two" in wire.out[-1][1] and "✅" in wire.out[-1][1], not gone[0], wire.out[-1][1])

    def test_channel_source_recovery(self):
        from bridge import signature
        intent = lambda text: engine("intent","--",text)["intent"]
        wire = Wire()
        cfg = {"desktop": False, "conversation": True,
               "profiles": ["claude:fixture:low", "codex:fixture:low"]}
        commit = "b" * 40
        slug = "example/private"
        url = "https://github.com/" + slug
        calls = []
        def inspect(*args, **_):
            if args == ("show", "exhausted"):
                return {}
            if args[0] == "source":
                return dict(sources=[], suggestions=[])
            calls.append(args[0])
            self.assertEqual(args[0], "offer-commit")
            return {"revision": args[-1]}

        def send(text, root=""):
            post = wire.post(text, root)
            b.incoming(wire.get(post))
            return post, wire.out[-1][1]

        with tempfile.TemporaryDirectory() as tmp, patch(__name__+".public_head") as remote:
            db = Path(tmp)/"bridge"
            b = Bridge(wire, cfg, db, inspect)
            self.addCleanup(b.db.close)
            time.sleep(.005)
            prior = wire.post("Earlier conversation")
            b.db.execute("INSERT INTO rooms VALUES(?,?,?)",
                         (prior, "exhausted", signature(wire.get(prior))))
            _, help_text = send("Da wir jetzt auf dem Nightly Stand sind, erzählt mir mal wie ich jetzt damit umgehe")
            self.assertIn("Kein Git-Projekt", help_text)
            self.assertNotIn("!glad work", help_text)
            root, notice = send("Gladsheim, stell den beiden " + url + " zur Verfügung")
            self.assertIn("nicht freigegeben", notice)
            self.assertIn("!glad refresh", notice)
            self.assertNotIn(url, b.one("SELECT data FROM proposals WHERE root=?",root))
            self.assertIn("Lesezugriff", send("und das heisst?")[1])
            self.assertIn("Lesezugriff", send("Was bedeutet das?", root)[1])
            self.assertIn("kein Projekt freigegeben", send("Codex implementiert, Claude prüft.", root)[1])
            self.assertTrue(intent("Codex soll das umsetzen, Claude prüft danach."))
            self.assertFalse(intent("Wie implementiert ihr den Review?"))
            other, notice = send("!glad stell den beiden " + url + " zur Verfügung")
            self.assertIn("nicht freigegeben", notice)
            self.assertIn("verworfen", send("!glad cancel", other)[1])
            self.assertEqual(calls, [])
            b.db.close()

            spec = {"github_pinned": slug, "path": tmp, "revision": commit}
            cfg["projects"] = {"pilot": spec}
            b = Bridge(wire, cfg, db, inspect)
            self.addCleanup(b.db.close)
            self.assertEqual(calls, [])
            self.assertIn("Kein aktueller", send("!glad refresh", other)[1])
            self.assertIn(commit, send("!glad link", other)[1])
            self.assertIn("verworfen", send("!glad cancel", other)[1])
            self.assertEqual(calls, ["offer-commit"])
            calls.clear()
            preview = send("!glad refresh", root)[1]
            self.assertIn("Lokale Kopie", preview)
            self.assertIn(commit, preview)
            self.assertIn("stell den beiden", preview)
            self.assertIn("für beide auswählen?", preview)
            self.assertEqual(calls, ["offer-commit"])
            self.assertIn("Kein aktueller", send(approve(preview), other)[1])
            spec["revision"] = "d"*40
            self.assertIn("geändert", send(approve(preview), root)[1])
            self.assertEqual(calls, ["offer-commit"])
            self.assertIn("d"*40, send("!glad refresh", root)[1])
            remote.assert_not_called()
            for projects in ({"x":spec, "y":dict(spec, github_pinned=slug.upper())},
                             {"x":dict(spec, github=slug)}, {"x":dict(spec, github_pinned="bad")}):
                with self.assertRaises(Blocked):
                    Bridge(wire, dict(cfg, projects=projects), ":memory:", inspect)

    def test_first_public_checkout(self):
        for fault in ("withdraw","changed","changed-card","before","cancel","success"):
            with self.subTest(fault=fault):
                wire=Wire()
                pin=dict(path=str(Path.cwd()/"first"),revision="a"*40,github_snapshot="org/demo",reserve_mib=128)
                cfg=dict(projects={"demo":pin},profiles=["claude:fixture:low","codex:fixture:low"],
                         desktop=False,conversation=True)
                downloads,starts=[],[]
                def call(*args):
                    if args[0]=="github-snapshot":
                        if "--approve" in args:
                            downloads.append(args)
                            self.assertEqual(args[-1],"receipt")
                            if fault=="withdraw":
                                wire.votes.clear()
                            if fault=="changed":
                                wire.posts[root]["edit_at"]=now()
                            if fault=="changed-card":
                                wire.cards[card]["message"]="changed"
                        return dict(source=pin["github_snapshot"],host="test",reserve_mib=128,
                                    revision=pin["revision"],approval="receipt",download=not downloads)
                    starts.append(args)
                    return dict(id="one",phase="blind",jobs=[
                        dict(job="job"+seat,seat=seat,state="reserved") for seat in "ab"])
                b=Bridge(wire,cfg,":memory:",call)
                self.addCleanup(b.db.close)
                root=wire.post("!glad link https://github.com/org/demo Installer?")
                b.incoming(wire.get(root))
                card="notice-"+root
                self.assertIn("kein Downloadlimit",wire.get(card)["message"])
                self.assertFalse(downloads or starts)
                if fault=="cancel":
                    b.incoming(wire.get(wire.post("!glad cancel",root)))
                if fault=="before":
                    wire.posts[root]["edit_at"]=now()
                wire.votes[card]=now()
                from bridge import signature
                import projects
                projects.reactions(b,signature)
                projects.reactions(b,signature)
                self.assertEqual(len(downloads),int(fault not in ("cancel","before")))
                self.assertEqual(len(starts),int(fault=="success"))
                if starts:
                    self.assertEqual(starts[0][-1],"Installer?")
                    self.assertIn(pin["revision"],starts[0])

    def test_project_consent(self):
        wire=Wire()
        a="a"*40
        newer="b"*40
        cfg={"desktop":False,"profiles":["claude:fixture:low","codex:fixture:low"], "conversation":True,
             "projects":{key:{"path":str(Path.cwd()),"revision":a,"github":"org/"+key}
                         for key in ["one","two"]}}
        sent=[]
        rooms={}
        def call(*args, **_):
            if args[0]=="show":
                return rooms[args[1]]
            if args[0]=="offer-commit":
                return {"revision":args[-1]}
            if args[0]=="source":
                return dict(sources=[],suggestions=[])
            sent.append(args)
            key="r"+str(len(sent))
            result=dict(id=key,phase="blind" if "new" in args else "open",
                        question=args[-1],remaining=10,deadline=now()//1000+120,
                        jobs=[dict(job=key+seat,seat=seat,state="done",answer="ok") for seat in "ab"])
            rooms[key]=result
            return result
        with tempfile.TemporaryDirectory() as tmp:
            db=Path(tmp)/"bridge"
            b=Bridge(wire,cfg,db,call)
            root=wire.post("!glad chat Can the installer run?")
            b.tick()
            def reply(text):
                wire.post(text,root)
                b.tick()
                return wire.out[-1][1]
            with patch(__name__+".public_head",return_value=a) as remote:
                self.assertIn("nicht freigegeben",reply("https://github.com/other/team"))
                urls="https://github.com/org/one https://github.com/org/two"
                self.assertIn("2 two",reply(urls))
                self.assertFalse(remote.called)
                self.assertIn("verworfen",reply("!glad cancel"))
                self.assertIn("Kein aktueller",reply("!glad start"))
                self.assertEqual(len(sent),1)
                reply(urls)
                remote.side_effect=Blocked()
                self.assertIn("two nicht verfügbar",reply("!glad pick 2"))
                remote.side_effect=None
                preview=reply("!glad pick 2")
                self.assertIn(a,preview)
                self.assertIn("Can the installer run?",preview)
                self.assertIn("claude:fixture:low",preview)
                self.assertEqual(len(sent),1)
                b.db.close()
                b=Bridge(wire,cfg,db,call)
                remote.return_value=newer
                self.assertIn("passt nicht",reply("!glad start"))
                self.assertEqual(len(sent),1)
                reply(approve(preview))
                self.assertEqual(remote.call_count,2)
                self.assertEqual(sent[-1][-1],"Can the installer run?")
                self.assertEqual(sent[-1][sent[-1].index("--revision")+1],a)
                self.assertEqual(b.one("SELECT room FROM active_threads WHERE root=?",root),"r2")
                reply("!glad start")
                self.assertEqual(len(sent),2)
                self.assertIn("Zurück",reply("!glad back"))
                self.assertEqual(b.one("SELECT room FROM active_threads WHERE root=?",root),"r1")
                card=reply("!glad source one Local question")
                self.assertIn(a,card)
                cfg["projects"]["one"]["revision"]=newer
                self.assertIn("geändert",reply(approve(card)))
                self.assertEqual(len(sent),2)
                latest=reply("!glad pick 1")
                self.assertIn(newer,latest)
                self.assertIn("passt nicht",reply(approve(card)))
                self.assertEqual(len(sent),2)
                wire.votes[b.one("SELECT post FROM previews WHERE code=?",approve(latest).split()[-1])]=now()
                b.tick()
                b.tick()
                self.assertEqual(sent[-1][-1],"Local question")
                self.assertEqual(len(sent),3)
                b.db.close()

    def test_secret_warning_on_project_card(self):
        wire = Wire()
        cfg = dict(desktop=False, projects=dict(sample=dict(path=str(Path.cwd()), revision="b"*40)))
        b = Bridge(wire, cfg, ":memory:", lambda *args: dict(revision="a"*40))
        self.addCleanup(b.db.close)
        token = "gh" + "p_" + "Za7b"*9
        root = wire.post("Frage")
        wire.post("!glad source sample --base main Frage "+token, root)
        pin = dict(count=2, committed=True, places=[
            dict(file="question",line=1,kind="GitHub"),dict(file="config",line=4,kind="URL password")])
        replay = proposal
        def warning(*args):
            return dict(replay(*args), secrets=pin, shown_request="Frage [removed]")
        with patch(__name__+".proposal", side_effect=warning):
            b.tick()
        card = wire.out[-1][1]
        for part in ("Warnung","2 Stellen","Frage:1 GitHub","config:4 Passwort in URL",
                     "nur der mitgelieferte Diff", "Nur bekannte Formen", "kein Beweis"):
            self.assertIn(part,card)
        self.assertNotIn(token,card)
        self.assertFalse(any(token in row for row in b.db.iterdump()))
        wire.cards[next(iter(wire.cards))]["message"] = "Geändert"
        wire.post(approve(card),root)
        b.tick()
        self.assertFalse(b.one("SELECT count(*) FROM rooms"))

    def test_review_base(self):
        wire = Wire()
        base, tip = "a"*40, "b"*40
        cfg = dict(desktop=False, projects=dict(sample=dict(path=str(Path.cwd()), revision=tip)))
        starts = []
        def local(*args):
            if args[0] == "offer-commit":
                return dict(revision=base if args[1] == "main" else tip)
            if args[0] == "--send-id":
                starts.append(args)
            return dict(id="room", phase="blind", jobs=[dict(job="turn", seat="a", state="reserved")])
        b = Bridge(wire, cfg, ":memory:", local)
        self.addCleanup(b.db.close)
        root = wire.post("Question")
        wire.post("!glad source sample --base main What changed?", root)
        b.tick()
        card = wire.out[-1][1]
        self.assertIn(base, card)
        self.assertIn(tip, card)
        self.assertFalse(starts)
        wire.post(approve(card), root)
        b.tick()
        args, = starts
        self.assertEqual(args[args.index("--base")+1], base)
        self.assertEqual(args[-1], "What changed?")

    def test_ask_keeps_jetzt_until_explicit_confirmation(self):
        wire = Wire()
        sent = []
        question = "Was machen wir jetzt"
        def local(*args):
            if args[0] == "--send-id":
                sent.append(args)
                if "--again" not in args:
                    error = Blocked()
                    error.detail = "Nothing changed since turn 4"
                    raise error
            return dict(id="room", jobs=[dict(job="turn", state="done", seat="a", answer="Text")])
        b = Bridge(wire, dict(desktop=False), ":memory:", local)
        self.addCleanup(b.db.close)
        root = wire.post("Frage")
        b.bind(root, "room", bridge_module.signature(wire.get(root)), False)
        pin = dict(source="turn", seat="a", paragraph=1, after="turn", material="argument")
        with patch.object(bridge_module.addressing, "request", return_value=pin):
            b.incoming(wire.get(wire.post("!glad ask " + question, root)))
            self.assertNotIn("--again", sent[-1])
            self.assertIn("!glad ask Frage | jetzt", wire.out[-1][1])
            b.incoming(wire.get(wire.post("!glad ask " + question + " | jetzt", root)))
        self.assertIn("--again", sent[-1])
        self.assertEqual([args[-1] for args in sent], [question, question])

    def test_fresh_preview(self):
        for kind, text, expected in (("step", "--checkout", "nur lesen"),
                                     ("check", "Was machen wir jetzt", "Seit Antwort 4")):
            b = Mock()
            guard = "d"*64
            shown = dict(profile="profile", guard=guard, after="job", revision="a"*40)
            if kind == "check":
                shown["repeat_turn"] = 4
            b.call.side_effect = [dict(voice=shown)]*3 + [{}, {}]
            notes = []
            for suffix in ("", " jetzt 0123456789", " jetzt "+guard[:10]):
                bridge_module.fresh.send(b, dict(id="msg"), "root", dict(id="room", jobs=[dict(job="job")]),
                                         {}, "profile", [kind, "--", text+suffix], notes.append, lambda _: "sig")
            self.assertEqual(len(notes), 2)
            self.assertIn(expected, notes[0])
            self.assertIn("jetzt "+guard[:10], notes[0])
            b.started.assert_called_once()
            sent = b.call.call_args_list[-2].args
            self.assertIn("--checkout" if kind == "step" else "--again", sent)
            self.assertEqual(sent[-1], "" if kind == "step" else text)
        b = Mock()
        b.call.side_effect = [dict(job="job", answers=[], open=True), dict(move="step", profile="profile")]
        choice = "--checkout 2 jetzt "+guard[:10]
        self.assertEqual(bridge_module.steps.plan(b, "room", dict(jobs=[dict(job="job")]), choice, notes.append), (None, choice, "profile"))
        b.call.assert_called_with("forseti", "room", "--answer", "2")
        b.call.side_effect = [dict(job="job", answers=[], open=True), dict(move="step", profile="profile")]
        bridge_module.steps.plan(b, "room", dict(jobs=[dict(job="job")]), "--checkout Was machen wir jetzt", notes.append)
        b.call.assert_called_with("forseti", "room", "--answer", "Was machen wir jetzt")

    def test_project_test_preview(self):
        wire=Wire()
        cfg=dict(desktop=False,projects=dict(sample=dict(path=str(Path.cwd()),revision="b"*40)))
        starts=[]
        allowed=False
        test = dict(command=["cargo","test"], running=True)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        state = str(Path(tmp.name) / "bridge.db")
        def local(*args):
            if args[0]=="project-test":
                if not allowed:
                    error=Blocked()
                    error.detail="gladsheim source allow"
                    raise error
                return dict(test=["cargo","test"],test_minutes=3,stamp="stamp")
            if args[0]=="--send-id":
                starts.append(args)
            return dict(id="room",phase="blind",jobs=[dict(job="turn",seat="a",state="reserved")],
                        project_test=test)
        b=Bridge(wire,cfg,state,local)
        self.addCleanup(b.db.close)
        for allowed in (False,True):
            root=wire.post("Frage")
            wire.post("!glad source sample --test Sicher?",root)
            b.tick()
            card=wire.out[-1][1]
            self.assertFalse(starts)
            if not allowed:
                self.assertIn("source allow",card)
                continue
            self.assertIn("3 Minuten",card)
            self.assertIn("cargo",card)
            wire.post(approve(card),root)
            b.tick()
            self.assertIn("--test=stamp",starts[0])
            self.assertIn("Projekttest läuft", wire.out[-1][1])
            test = dict(command=["cargo","test"],passed=False,output="Fehler [removed]",
                        summary="failed · Possible secrets removed (1)")
            def lose(root, body, key):
                Wire.reply(wire, root, body, key)
                raise Blocked("Lost receipt")
            for attempt in range(2):
                b.db.close()
                b = Bridge(wire, cfg, state, local)
                self.addCleanup(b.db.close)
                if attempt == 0:
                    with patch.object(wire, "reply", side_effect=lose):
                        b.tick()
                    continue
                b.tick()
                b.tick()
            self.assertTrue(b.one("SELECT receipt FROM outbox WHERE id=?", "test-room"))
            results = [text for _,text in wire.out if "nicht bestanden" in text]
            self.assertEqual(len(results), 1)
            self.assertIn("> Fehler [removed]", results[0])
            self.assertIn("Mögliche Zugangsdaten entfernt", results[0])
            self.assertEqual(len(starts), 1)

    def test_project_setup_beside_the_test(self):
        import assignment
        failed = ("Project setup did not finish: failed (exit status: 1): npm ci · The sandbox has no network. "
                  "Allow a local package cache with --test-read")
        changed = ("Project setup changed files that Git does not ignore: package-lock.json, docs/a.b. "
                   "Use a command that keeps tracked files, or add generated files to .gitignore")
        for language, words in (
                ("de", ("Projektvorbereitung", "läuft vorher", "vor der Umsetzung und vor dem Test", "kein Netzwerk")),
                ("en", ("Project setup", "runs first", "before implementation and before the test", "no network"))):
            load(language)
            self.addCleanup(load, "de")
            setup, first, both, network = words
            wire = Wire()
            result = dict(command=["npm","test"], setup=["npm","ci"], passed=None, output="offline", summary=failed)
            def local(*args):
                if args[0] == "project-test":
                    return dict(test=["npm","test"], setup=["npm","ci"], test_minutes=3, stamp="stamp")
                return dict(id="room", phase="blind", jobs=[dict(job="turn",seat="a",state="reserved")], project_test=result)
            b = Bridge(wire, dict(desktop=False, projects=dict(sample=dict(path=str(Path.cwd()),revision="b"*40))), ":memory:", local)
            self.addCleanup(b.db.close)
            root = wire.post("Frage")
            wire.post("!glad source sample --test Sicher?", root)
            b.tick()
            card = wire.out[-1][1]
            self.assertIn(setup, card)
            self.assertIn('["npm", "ci"]', card)
            self.assertIn(first, card)
            wire.post(approve(card), root)
            b.tick()
            b.tick()
            posted, = [text for _, text in wire.out if "> offline" in text]
            self.assertIn('["npm", "ci"]', posted)
            self.assertNotIn("nicht bestanden", posted)
            for said in (posted, assignment.reason(failed)):
                self.assertIn(setup, said)
                self.assertIn(network, said)
            for said in (assignment.reason(changed), Bridge.test_status(dict(summary=changed, passed=None))):
                self.assertIn("package-lock.json, docs/a.b", said)
            # The notice carries only the start of the reason.
            self.assertIn(setup, assignment.reason("Project setup did not finish"))
            plan = dict(task="Hilfe", scope="Text", criteria="ok", tests="diff-check", base="a"*40, writer="w", reviewer="r",
                        choices={}, reference="direct", budget=2, minutes=30, fixes=1, policy=dict(setup=["npm","ci"], test=["npm","test"]))
            text = assignment.assignment_text(dict(plan=plan, missing=[]))
            self.assertIn("npm ci", text)
            self.assertNotIn("Gjallarhorn", text)
            plan["policy"]["gjallarhorn"] = "/home/me/private/device.toml"
            checked = assignment.assignment_text(dict(plan=plan, missing=[]))
            self.assertIn("Gjallarhorn", checked)
            self.assertNotIn("device.toml", checked)
            self.assertIn(both, text)
            self.assertIn("AGENTS.md", text)
            self.assertIn("Punktdateien" if language == "de" else "dotfiles", text)
            info = dict(checkpoint=1, step="project setup failed", phase="blind", paused=False, remaining=2, deadline=0, revision="abc")
            self.assertIn(setup.lower(), Bridge.checkpoint(info).lower())

    def test_review_template(self):
        wire = Wire()
        cfg = dict(desktop=False, projects=dict(sample=dict(path=str(Path.cwd()), revision="b"*40)))
        starts = []
        name = "Requirements and rules"
        digest = "1"*64
        def local(*args):
            if args[0] == "offer-template":
                if args[1] != name:
                    raise Blocked()
                return dict(name=name, a="Requirements", b="Project rules", criteria="Tests bestehen", sha256=digest)
            if args[0] == "offer-commit":
                return dict(revision="a"*40)
            if args[0] == "--send-id":
                starts.append(args)
            return dict(id="room", phase="blind", jobs=[dict(job="turn",seat="a",state="reserved")])
        b = Bridge(wire, cfg, ":memory:", local)
        self.addCleanup(b.db.close)
        def send(text, root=""):
            wire.post(text, root)
            b.tick()
            return wire.out[-1][1]
        for bad in ('"Unclosed', 'Unknown', 'Architecture --template Other', ''):
            self.assertIn("Vorlage", send("!glad source sample --template "+bad))
        card = send(f'!glad source sample --base main --template "{name}"')
        self.assertIn("Prüfe diesen Commit.", card)
        self.assertIn("Vorlage · Requirements and rules", card)
        self.assertIn("Kriterien · Tests bestehen", card)
        root = wire.post(f'!glad project sample --template "{name}" --criteria "Hilfe prüfen" --base main What changed?')
        b.tick()
        card = wire.out[-1][1]
        self.assertIn("Vorlage · Requirements and rules · A Requirements · B Project rules", card)
        self.assertIn("Kriterien · Hilfe prüfen", card)
        self.assertNotIn("Tests bestehen", card)
        self.assertIn("Frage\n> What changed?", card)
        digest = "2"*64
        self.assertIn("geändert", send(approve(card), root))
        updated = send("!glad refresh", root)
        self.assertIn("Vorlage", updated)
        self.assertIn("passt nicht", send(approve(card), root))
        self.assertFalse(starts)
        send(approve(updated), root)
        args, = starts
        self.assertEqual(args[args.index("--template")+1], name)
        self.assertEqual(args[args.index("--criteria")+1], "Hilfe prüfen")
        self.assertEqual(args[args.index("--guide")+1], name+"="+digest)
        self.assertEqual(args[args.index("--base")+1], "a"*40)
        self.assertEqual(args[-1], "What changed?")

    def test_late_approval(self):
        wire=Wire()
        cfg=dict(desktop=False,profiles=["claude:fixture:low","codex:fixture:low"],
                 projects={"one":dict(path=str(Path.cwd()),revision="a"*40)})
        def inspect(*args):
            self.assertEqual(args[0],"offer-commit")
            return {"revision":args[-1]}
        b=Bridge(wire,cfg,":memory:",inspect)
        a=wire.post("!glad source one alpha")
        other=wire.post("!glad source one beta")
        b.tick()
        alpha,beta=[approve(body) for _,body in wire.out]
        wire.post(alpha,other)
        b.tick()
        self.assertIn("passt nicht",wire.out[-1][1])
        wire.posts[a].update(message="!glad source one corrected",edit_at=now())
        wire.post(alpha,a)
        b.tick()
        self.assertIn("bearbeitet",wire.out[-1][1])
        wire.post("!glad refresh",a)
        b.tick()
        self.assertIn("Geändert · Frage",wire.out[-1][1])
        self.assertIn("corrected",wire.out[-1][1])
        key=approve(wire.out[-1][1])
        post=b.one("SELECT post FROM previews WHERE code=?",key.split()[-1])
        wire.cards[post]["message"]="changed"
        wire.post(key,a)
        b.tick()
        self.assertIn("geändert",wire.out[-1][1])
        b.db.execute("UPDATE previews SET created=created-601000 WHERE root=?",(other,))
        wire.post(beta,other)
        b.tick()
        self.assertIn("abgelaufen",wire.out[-1][1])
        self.assertEqual(b.one("SELECT count(*) FROM rooms"),0)
        b.db.close()

    def test_private_audience(self):
        channel = object.__new__(Channel)
        channel.owner, channel.bot = "o"*26, "b"*26
        channel.team, channel.channel = "t"*26, "c"*26
        channel.route = "/channels/"+channel.channel
        members = [{"user_id": channel.owner}, {"user_id": channel.bot}]
        room = dict(id=channel.channel, team_id=channel.team, type="P", delete_at=0)
        data = {"/users/me": dict(id=channel.bot, delete_at=0), channel.route: room,
                channel.route+"/members?per_page=200": members}
        channel.api = data.__getitem__
        channel.check()
        root, receipt = "r"*26, "x"*26
        post = dict(id=receipt, channel_id=channel.channel, root_id=root, user_id=channel.bot,
                    props={"gladsheim_receipt":"key"}, message="answer", delete_at=0)
        data["/posts/"+root+"/thread"] = dict(posts={receipt:post})
        self.assertEqual(channel.recover(root,"key","answer"),receipt)
        for k, bad in (("message","wrong"),("root_id","y"*26),("delete_at",1),
                       ("user_id",channel.owner),("props",{})):
            with patch.dict(post,{k:bad}):
                self.assertRaises(Blocked,channel.recover,root,"key","answer")
        room["type"] = "O"
        self.assertRaises(Blocked, channel.check)
        room["type"] = "P"
        members.append({"user_id":"x"*26})
        self.assertRaises(Blocked, channel.check)
        # A reader the owner accepted may stay; the owner may not leave.
        channel.readers = channel.members()
        channel.check()
        del members[0]
        self.assertRaises(Blocked, channel.check)
        self.assertRaises(Blocked, identifier, "garbage/path")

    def test_readers(self):
        # The owner accepts the members as they are; nobody else can.
        wire = Wire()
        b = Bridge(wire, {"profiles":["a","b"]}, ":memory:")
        self.addCleanup(b.db.close)
        reader = "x"*26
        wire.members = lambda: {reader}
        wire.api = lambda path: dict(username="ben")
        wire.posts[wire.post("!glad readers")]["user_id"] = reader
        b.tick()
        self.assertEqual((set(wire.readers), wire.out), (set(), []))
        foreign = wire.post("Other thread")
        wire.posts[foreign]["user_id"] = reader
        wire.post("!glad readers", foreign)
        b.tick()
        self.assertFalse(wire.readers)
        self.assertFalse(b.one("SELECT count(*) FROM readers"))
        msg = wire.post("!glad readers")
        original = dict(wire.get(msg))
        wire.posts[msg]["edit_at"] = 1
        self.assertRaises(InvalidPost, b.incoming, original)
        self.assertFalse(wire.readers)
        self.assertFalse(b.one("SELECT count(*) FROM readers"))
        wire.post("!glad readers")
        b.tick()
        self.assertEqual(wire.readers, {reader})
        self.assertEqual(b.db.execute("SELECT id FROM readers").fetchall(), [(reader,)])
        self.assertIn("Mitlesende im Kanal: 1 (@\u200bben)", wire.out[-1][1])

    def test_failed_reader_check_needs_new_command(self):
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: None)
        self.addCleanup(b.db.close)
        wire.members = lambda: {"y"*26}
        wire.api = lambda path: dict(username="reader")
        msg = wire.post("!glad readers")
        with patch.object(wire, "get", side_effect=Blocked):
            b.tick()
        self.assertIn("erneut senden", wire.out[-1][1])
        self.assertFalse(b.one("SELECT 1 FROM received WHERE id=?", msg))
        wire.members = lambda: {"y"*26, "x"*26}
        b.tick()
        self.assertFalse(wire.readers)
        wire.post("!glad readers")
        b.tick()
        self.assertEqual(wire.readers, wire.members())

    def test_reader_change_on_restart(self):
        wire = Wire()
        reader = "x"*26
        wire.members = lambda: {reader}
        wire.api = lambda path: dict(username="reader")
        config = dict(shared_defaults=True, desktop=False, language="de")
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            (path/"config").write_text(json.dumps(config))
            argv = ["bridge", str(path/"config"), str(path/"state"), "credential"]
            def poll():
                wire.post("!glad chat blocked")
                wire.post("!glad readers")
                return list(wire.posts.values())
            wire.recent = lambda since: poll()
            with patch("sys.argv", argv), patch("bridge.Channel", return_value=wire), \
                    patch("sources.refresh"), patch("bridge.time.sleep", side_effect=KeyboardInterrupt):
                self.assertRaises(KeyboardInterrupt, bridge_module.main)
            self.assertEqual(wire.readers, {reader})
            self.assertEqual(len(wire.out), 1)
            self.assertIn("Mitlesende", wire.out[0][1])

    def test_turn_material(self):
        wire = Wire()
        old, new = "a"*40, "b"*40
        jobs = [dict(job="quote", seat="a", state="done", answer="Excerpt",
                     point=dict(material="argument", input_revision="c"*40)),
                dict(job="again", seat="b", state="done", answer="Change", reassessment=True,
                     coverage=dict(checked="Datei",not_checked="Tests fehlen"),
                     native=dict(model_note="warning",family_mismatch=True,models=["claude-opus-5-6"]))]
        view = dict(id="room", jobs=jobs, phase="open",
                    launch=dict(pair=["a","b"], source="home", project=dict(name="sample", revision=old)),
                    points=[dict(check_job="again", material="original", input_revision=new)])
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: view)
        self.addCleanup(b.db.close)
        wire.post("!glad chat Question")
        b.tick()
        progress, excerpt, change = [body for _, body in wire.out]
        self.assertNotIn(old[:12], str(wire.out))
        self.assertNotIn("c"*12, str(wire.out))
        for body in (progress, excerpt):
            self.assertIn("nur die Aussage, keine Git-Kopie", body)
        # The answer itself ends with its coverage.
        self.assertNotIn("Geprüft",change)
        self.assertIn("Warnung: andere Modellfamilie",change)
        self.assertIn("claude-opus-5-6",change)
        for body in (progress, change):
            self.assertIn(new[:12], body)
        view["points"] = [dict(check_job="later", material="argument", input_revision=None,
                               past=[dict(check_job="again", basis=dict(commit=new))])]
        self.assertIn(new[:12], b.turn_material(b.launched(view), jobs[1]))

    def test_reported_model(self):
        import addressing
        run = dict(models=["claude-sonnet-5-6"], family_mismatch=False)
        self.assertEqual(addressing.details(dict(native=run)), "")
        run["model_note"] = "answered by claude-sonnet-5-6"
        self.assertEqual(addressing.details(dict(native=run)), "\nGemeldetes Modell · claude-sonnet-5-6")

    def test_independent_forseti_material(self):
        choice = dict(revision="a"*40, inputs={})
        for kind in ("moderation", "step"):
            text = Bridge.turn_material(choice, dict(job="turn", voice=dict(kind=kind)))
            self.assertIn("gemeinsamer Verlauf", text)
            self.assertIn("keine Git-Kopie", text)
            self.assertNotIn("a"*12, text)
            self.assertEqual("Quellen" in text, kind == "step")

    def test_retry_before_start(self):
        wire = Wire()
        starts = []
        def call(*args):
            if args[0] == "--send-id":
                starts.append(args[1])
                raise TimeoutError("Lost start reply")
            self.fail(args)
        with tempfile.TemporaryDirectory() as tmp:
            db = Path(tmp)/"bridge"
            cfg = dict(desktop=False)
            b = Bridge(wire, cfg, db, call)
            wire.allowed = False
            expired = wire.post("!glad chat Too late")
            wire.posts[expired]["create_at"] -= 60000
            b.db.execute("UPDATE cursor SET ts=?", (wire.posts[expired]["create_at"],))
            msg = wire.post("!glad chat Start once")
            edited = wire.post("!glad chat Keep original")
            wire.posts[wire.post("Unrelated")]["create_at"] += 1000
            b.tick()
            self.assertFalse(starts)
            b.db.close()
            wire.allowed = True
            wire.posts[edited]["message"] = "!glad chat Changed"
            b = Bridge(wire, cfg, db, call)
            self.addCleanup(b.db.close)
            with patch("bridge.now", return_value=now()+65000):
                b.tick()
                b.db.execute("UPDATE cursor SET ts=0")
                b.tick()
            self.assertEqual(starts, ["mm-"+msg])
            self.assertFalse(b.one("SELECT count(*) FROM received"))

    def test_controls_after_reconnect(self):
        for op in ("pause", "stop"):
            for changed in (False, True):
                with self.subTest(op=op, changed=changed):
                    wire = Wire()
                    controls = []
                    jobs = [dict(job="first", seat="a", state="reserved")]
                    def call(*args):
                        if args[0] == op:
                            controls.append(args)
                        return dict(id="room", jobs=jobs)
                    b = Bridge(wire, dict(desktop=False, conversation=True), ":memory:", call)
                    self.addCleanup(b.db.close)
                    root = wire.post("!glad chat First")
                    b.tick()
                    wire.allowed = False
                    wire.post("!glad "+op, root if op == "stop" else "")
                    b.tick()
                    if changed:
                        jobs.append(dict(job="next", seat="b", state="reserved"))
                    wire.allowed = True
                    b.tick()
                    b.tick()
                    self.assertEqual(controls, [] if changed else [(op, "room")])

    def test_stop_without_pending(self):
        wire = Wire()
        jobs = [dict(job="first", seat="a", state="done", answer="Done")]
        stopped = []
        def call(*args):
            if args[0] == "stop":
                stopped.append(args)
            return dict(id="room", jobs=jobs)
        b = Bridge(wire, dict(desktop=False), ":memory:", call)
        self.addCleanup(b.db.close)
        root = wire.post("!glad chat First")
        b.tick()
        self.assertFalse(b.one("SELECT 1 FROM pending"))
        wire.allowed = False
        msg = wire.post("!glad stop", root)
        b.tick()
        self.assertEqual(b.one("SELECT last_job FROM received WHERE id=?", msg), "first")
        jobs.append(dict(job="desktop", seat="b", state="reserved"))
        wire.allowed = True
        b.tick()
        self.assertFalse(stopped)
        self.assertIn("Runde hat inzwischen gewechselt", wire.out[-1][1])
        wire.post("!glad stop", root)
        with patch.object(b, "call", side_effect=Blocked):
            b.tick()
        self.assertIn("Runde unbekannt", wire.out[-1][1])
        b.tick()
        self.assertFalse(stopped)

    def test_channel_stop_beside_a_review(self):
        wire = Wire()
        stopped = []
        def call(*args):
            if args[0] == "stop":
                stopped.append(args[1])
            room = args[1] if args[0] in ("show", "stop") else "talk"
            return dict(id=room, jobs=[dict(job=room+"-turn", seat="a", state="done", answer="Done")])
        b = Bridge(wire, dict(desktop=False, conversation=True), ":memory:", call)
        self.addCleanup(b.db.close)
        root = wire.post("!glad chat First")
        b.tick()
        b.db.execute("INSERT INTO review_threads VALUES(?,?)", (root, "review"))
        wire.post("!glad stop")
        b.tick()
        self.assertEqual(stopped, ["talk"])
        wire.post("!glad stop", root)
        b.tick()
        self.assertEqual(stopped, ["talk", "review"])

    def test_round_notice_receipt(self):
        for failed in (False, True):
            with self.subTest(failed=failed):
                wire = Wire()
                jobs = [dict(job="a", seat="a", state="uncertain" if failed else "done", answer="Hidden")]
                view = dict(id="room", jobs=jobs, phase="blind")
                def call(*args):
                    if args[0] == "reveal":
                        view["phase"] = "open"
                    return view
                tmp = tempfile.TemporaryDirectory()
                self.addCleanup(tmp.cleanup)
                path = Path(tmp.name)/"bridge"
                b = Bridge(wire, dict(desktop=False), path, call)
                root = wire.post("!glad review Check")
                key = "failed-a" if failed else "ready-"+root
                def lose(target, body, receipt):
                    post = Wire.reply(wire, target, body, receipt)
                    if receipt == key:
                        raise TimeoutError("Lost receipt")
                    return post
                wire.reply = lose
                b.tick()
                self.assertFalse(b.one("SELECT count(*) FROM pending"))
                self.assertNotIn("Hidden", str(wire.out))
                b.db.close()
                b = Bridge(wire, dict(desktop=False), path, call)
                self.addCleanup(b.db.close)
                self.assertEqual(str(wire.out).count("@owner"), int(not failed))
                if not failed:
                    wire.post("!glad reveal", root)
                    with patch.object(wire, "recover", side_effect=Blocked()):
                        b.tick()
                    self.assertEqual(view["phase"], "open")
                b.tick()
                self.assertEqual(b.one("SELECT receipt FROM outbox WHERE id=?", key), key)
                self.assertEqual(wire.out.count(wire.out[wire.positions[key]]), 1)
                self.assertEqual(str(wire.out).count("@owner"), int(not failed))

    def test_backlog(self):
        from urllib.parse import parse_qs, urlsplit
        wire = Wire()
        wire.route = "/channels/"+wire.channel
        wire.recent = lambda since: Channel.recent(wire, since)
        start = now()
        for i in range(215):
            wire.posts[wire.post("!glad" if i%10 == 0 else "Other")]["create_at"] = start + i//3
        ids = list(wire.posts)
        def api(url):
            query = parse_qs(urlsplit(url).query)
            page = int(query.get("page", ["0"])[0])
            rows = ids[::-1]
            if "after" in query:
                stamp = wire.get(query["after"][0])["create_at"]
                if start < stamp < start+50 and not interrupted:
                    interrupted.append(stamp)
                    raise Blocked("Disconnected")
                rows = [key for key in ids if wire.get(key)["create_at"] > stamp]
            page_ids = rows[page*100:page*100+100]
            return dict(order=page_ids, posts={key:wire.get(key) for key in reversed(page_ids)},
                        has_next=len(rows) > (page+1)*100)
        interrupted = []
        wire.api = api
        with tempfile.TemporaryDirectory() as tmp:
            db = Path(tmp)/"bridge"
            b = Bridge(wire, dict(desktop=False), db)
            b.db.execute("UPDATE cursor SET ts=?", (start,))
            self.assertRaises(Blocked, b.tick)
            self.assertGreater(b.one("SELECT ts FROM cursor"), start)
            b.db.close()
            b = Bridge(wire, dict(desktop=False), db)
            self.addCleanup(b.db.close)
            b.tick()
            b.tick()
            self.assertEqual([root for root, _ in wire.out], ids[::10])
            self.assertEqual(b.one("SELECT ts FROM cursor"), wire.get(ids[-1])["create_at"])

    def test_setup_finds_the_ids_and_explains_a_failed_check(self):
        import transport
        team, room, bot, owner = (c*26 for c in "tcbo")
        answers = {"/users/me/teams": [dict(id=team)], "/users/me": dict(id=bot, delete_at=0),
                   f"/users/me/teams/{team}/channels": [dict(id=room, name="lab", type="P", team_id=team),
                                                         dict(id="x"*26, name="town", type="O", team_id=team)],
                   "/users/username/me": dict(id=owner)}
        with tempfile.TemporaryDirectory() as home:
            token = Path(home, "access")
            token.write_text("fixture\n")
            with patch.object(Channel, "api", lambda self, path, *a, **k: answers[path]):
                found = transport.settings("https://chat.example", str(token), "lab", "@me")
                self.assertEqual([found[k] for k in ("team", "channel", "owner", "bot")], [team, room, owner, bot])
                self.assertRaisesRegex(Blocked, "Found 0", transport.settings, "https://chat.example", str(token), "town", "me")
            saved = Path(home, "room.json")
            for change, status, says in ((dict(owner="me"), None, "in owner"), (dict(url="http://chat.example"), None, "HTTPS"),
                                         ({}, 401, "token is wrong"), ({}, 403, "Add it to the team")):
                saved.write_text(json.dumps(dict(found, **change)))
                with patch.object(Channel, "api", side_effect=Blocked(f"Mattermost HTTP {status}")):
                    self.assertIn(says, transport.main(str(saved), str(token)))
            token.write_text("")
            self.assertIn("empty", transport.main(str(saved), str(token)))

    def test_file_transport(self):
        channel = Channel.__new__(Channel)
        channel.owner, channel.channel = Wire.owner, Wire.channel
        channel.token = "fixture"
        channel.connection = Mock()
        key = "x"*26
        post = dict(id="p"*26, user_id=Wire.owner, channel_id=Wire.channel, file_ids=[key])
        info = dict(id=key, post_id=post["id"], user_id=Wire.owner, name="../a/\x1b**@all**.png",
                    mime_type="image/png")
        def response(body, status=200):
            result = Mock(status=status)
            result.read.return_value = body
            return result
        def read(content, status=200):
            raw = response(content, status)
            channel.connection.getresponse.side_effect = [response(json.dumps(info).encode()), raw]
            files, errors = channel.files(post)
            if status == 200:
                raw.read.assert_called_once_with(65537)
            return files, errors
        files, errors = read(b"Text\n!glad work accept")
        self.assertEqual(errors, [])
        self.assertEqual(files[0]["text"], "Text\n!glad work accept")
        self.assertFalse(set(files[0]["label"]) & set("/@*\x1b"))
        self.assertEqual(channel.connection.request.call_args.args[1], "/api/v4/files/"+key)
        self.assertEqual(channel.connection.request.call_args.args[3]["Authorization"], "Bearer fixture")
        for bad in [b"\x89PNG", b"a\0", b"\x7f", b"\xc2\x80", b"", b"x"*65537]:
            self.assertTrue(read(bad)[1])
        self.assertTrue(read(b"",302)[1])
        self.assertTrue(channel.files(dict(post,file_ids=[key]*5))[1])
        # The caller compares the edited post with what the owner approved.
        channel.connection.getresponse.side_effect = [response(json.dumps(info).encode()), response(b"Text")]
        self.assertEqual(channel.files(dict(post,edit_at=1))[1], [])
        self.assertRaises(InvalidPost, channel.files, dict(post,user_id="x"*26))
        self.assertRaises(InvalidPost, channel.files, dict(post,channel_id="d"*26))
        info["post_id"]="x"*26
        channel.connection.getresponse.side_effect=[response(json.dumps(info).encode())]
        self.assertTrue(channel.files(post)[1])

    def test_a_cut_reply_counts_as_interrupted(self):
        from transport import transient
        channel = Channel.__new__(Channel)
        channel.token = "fixture"
        channel.connection = Mock()
        for body, length, error in ((b'{"id":', 20, Blocked), (b"broken", 0, ValueError)):
            response = Mock(status=200, length=length)
            response.read.return_value = body
            channel.connection.getresponse.return_value = response
            with self.assertRaises(error) as caught:
                channel.api("/users/me")
            self.assertEqual(transient(caught.exception), length > 0)

    def test_quoted_material_card(self):
        for command in ["!glad chat", "!glad review", "!glad issue https://github.com/org/tool/issues/5",
                        "!glad source sample --issue https://github.com/org/tool/pull/5"]:
            for change in ["", "file_ids", "user_id", "message"]:
                wire = Wire()
                wire.files = Mock(return_value=([dict(label="text.png",text="!glad work accept @all")],[]))
                root = wire.post(command+" Frage")
                wire.posts[root].update(file_ids=["x"*26])
                cfg=dict(desktop=False,projects=dict(sample=dict(path=str(Path.cwd()),revision="b"*40)))
                b=Bridge(wire,cfg,":memory:",lambda *args:self.fail(args))
                self.addCleanup(b.db.close)
                original = b.call
                calls=[]
                def call(*args, **kwargs):
                    if args[0]=="--send-id":
                        calls.append(args)
                        return dict(id="room")
                    if args[:2] in [("offer","material"),("offer","preview")]:
                        self.assertEqual(kwargs["files"],wire.files.return_value[0])
                        if "github.com" in command:
                            self.assertIn("--issue",args)
                        scope = "mm:"+root
                        binding = args[args.index("--binding")+1]+"-abc" if "--binding" in args else "test"
                        return dict(code=b.approvals.grant(scope,binding),valid=600,digest="abc",
                                    shown_request="Frage",revision="b"*40,
                                    choice=dict(source="home",pair=["a","b"],turns=12,hours=24),
                                    material=[dict(label="text.png",bytes=22,sha256="f"*64),
                                              dict(label="org/tool#5",bytes=30,sha256="a"*64,snapshot="Snapshot 12:00 UTC")])
                    if args[:2]==("offer","take"):
                        return {}
                    if args[0]=="show":
                        return dict(id="room")
                    return original(*args, **kwargs)
                b.call = call
                b.started = Mock()
                b.incoming(wire.get(root))
                card=wire.out[-1][1]
                self.assertIn("Stand 12:00 UTC",card)
                self.assertIn("text.png",card)
                self.assertNotIn("@all",card)
                self.assertNotIn("!glad work accept",b.one("SELECT data FROM proposals"))
                self.assertFalse(calls)
                if change:
                    wire.posts[root][change] = ["z"*26] if change=="file_ids" else "changed"
                approval = wire.get(wire.post(approve(card),root))
                if change == "user_id":
                    self.assertRaises(InvalidPost,b.incoming,approval)
                else:
                    b.incoming(approval)
                self.assertEqual(len(calls),int(not change))
                wire.files.assert_called_once()
                if calls:
                    self.assertTrue(calls[0][1].startswith("mm-sources-"))
                    self.assertEqual(calls[0][-1],"Frage")

    def test_files_rechecked_and_refused_together(self):
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: self.fail(args))
        self.addCleanup(b.db.close)
        root = wire.post("!glad chat Frage")
        wire.posts[root].update(file_ids=["x"*26,"y"*26])
        wire.files = Mock(return_value=([dict(label="ok",text="OK")],["Bild · Nur Text erlaubt."]))
        b.incoming(wire.get(root))
        self.assertIn("Bild",wire.out[-1][1])
        self.assertFalse(b.one("SELECT 1 FROM proposals"))
        for changes in [dict(user_id="z"*26),dict(channel_id="t"*26),dict(edit_at=now())]:
            b.incoming(dict(wire.get(root),**changes))
        wire.files.assert_called_once()

    def test_follow_up_files_and_changed_post(self):
        for changed in (False, True):
            wire = Wire()
            root = wire.post("Conversation")
            msg = wire.post("!glad next Weiter?", root)
            wire.posts[msg]["file_ids"] = ["x"*26]
            wire.files = Mock(return_value=([dict(label="notes.txt",text="!glad stop @all")],[]))
            starts = []
            def room(*args):
                if args[0]=="--send-id":
                    starts.append(args)
                return dict(id="room",jobs=[dict(job="prev",seat="a",state="done")])
            b=Bridge(wire,dict(desktop=False),":memory:",room)
            self.addCleanup(b.db.close)
            b.bind(root,"room",bridge_module.signature(wire.get(root)),False)
            b.started=Mock()
            original=b.call
            def call(*args,**kwargs):
                if args[:2]==("offer","material"):
                    self.assertEqual(kwargs["files"],wire.files.return_value[0])
                    if changed:
                        wire.posts[msg]["file_ids"]=["y"*26]
                    key=args[args.index("--binding")+1]+"-abc"
                    return dict(code=b.approvals.grant(args[args.index("--scope")+1],key),digest="abc")
                return original(*args,**kwargs)
            b.call=call
            if changed:
                self.assertRaises(InvalidPost,b.incoming,wire.get(msg))
                self.assertFalse(starts)
            else:
                b.incoming(wire.get(msg))
                self.assertEqual(len(starts),1)
                self.assertTrue(starts[0][1].startswith("mm-files-"))
                self.assertEqual(starts[0][-1],"Weiter?")
                self.assertNotIn("@all",str(starts))
                self.assertIn("notes.txt",bridge_module.addressing.details(dict(sources=[dict(label="notes.txt")])))

    def test_bare_issue_link_never_loads(self):
        wire=Wire()
        b=Bridge(wire,dict(desktop=False,conversation=True),":memory:",lambda *args:self.fail(args))
        self.addCleanup(b.db.close)
        b.since=0
        for kind in ("issues","pull"):
            b.incoming(wire.get(wire.post(f"https://github.com/org/tool/{kind}/5")))
            self.assertIn("Noch nichts geladen",wire.out[-1][1])
        self.assertFalse(b.one("SELECT 1 FROM proposals"))

    def test_attached_command(self):
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: self.fail(args))
        self.addCleanup(b.db.close)
        root = wire.post("Question")
        for extra in ({}, dict(user_id=wire.bot), dict(edit_at=now()), dict(props={"from_webhook":True})):
            msg = wire.post("!glad status", root)
            wire.posts[msg].update(file_ids=["private"], **extra)
        b.tick()
        b.tick()
        self.assertEqual(wire.out, [(root, "Dieser Befehl nimmt keine Dateien an. Nichts gestartet.")])

    def test_lost_receipt(self):
        wire = Wire()
        b = Bridge(wire, {"profiles":["a","b"]}, ":memory:")
        def interrupted(*args):
            wire.out.append(args)
            raise TimeoutError
        wire.reply = interrupted
        self.assertRaises(TimeoutError, b.send, "root", "test", "body")
        self.assertRaises(Blocked, b.send, "root", "test", "body")
        self.assertEqual(len(wire.out), 1)
        b.db.close()

    def test_unfinished_answer(self):
        wire = Wire()
        step = dict(steps=1,last="Writing",partial="old"+"x"*610+"\n# @all `![x](https://example.invalid)")
        job = dict(job="1",seat="a",state="reserved",native=dict(state="started"),progress=step)
        view = dict(id="room",jobs=[job],phase="open",remaining=4)
        b = Bridge(wire,dict(desktop=False),":memory:",lambda *args:None if args[0]=="correction" else view)
        self.addCleanup(b.db.close)
        root = wire.post("!glad chat Question")
        with patch("bridge.time.monotonic",return_value=10) as clock:
            b.tick()
            text = wire.out[0][1]
            self.assertIn("A schreibt gerade, noch nicht fertig",text)
            self.assertIn("\n> ` # @\u200ball '! [x]",text)
            self.assertNotIn("old",text)
            self.assertNotIn("@all",text)
            self.assertNotIn("![",text)
            self.assertNotIn("https://",text)
            self.assertNotIn("](",text)
            self.assertNotIn("\n#",text)
            step["partial"] = "Live marker"
            clock.return_value = 12.9
            b.tick()
            self.assertEqual(len(wire.updates),1)
            clock.return_value = 13
            b.tick()
            self.assertIn("Live marker",wire.out[0][1])
            clock.return_value = 17
            b.tick()
            self.assertEqual(len(wire.updates),2)
        b.checkpoint = lambda data: ""
        wire.post("!glad status",root)
        b.tick()
        self.assertNotIn("Live marker",wire.out[-1][1])
        self.assertNotIn("Live marker","".join(b.db.iterdump()))
        job.update(state="done",answer="Final",native=dict(context=dict(percent=20,window=500)))
        view["waiting"] = dict(kind="question")
        def finish(*args, **kwargs):
            self.assertIn("Final",wire.out[-1][1])
            Wire.progress(wire,*args,**kwargs)
        wire.progress = finish
        b.tick()
        self.assertEqual(wire.out[0][1].splitlines(),["Noch 4 Antworten","Offene Frage · `!glad next Antwort`",
                                                     "Kontext · A 20 % von 500"])
        self.assertNotIn("Live marker",str(wire.out))

    def test_resume_at_reset(self):
        from bridge import signature
        self.addCleanup(load, "de")
        for language, words in (("de", "ein weiterer Zug"), ("en", "one more turn")):
            load(language)
            wire = Wire()
            room = dict(id="room", jobs=[dict(job="turn", seat="a", state="done")],
                        current_limits=[dict(provider="claude", window="five_hour", status="rejected")])
            def local(*args):
                if args[0] == "correction":
                    return None
                if args[0] == "progress":
                    return dict(remaining=2, deadline=1800000000, checkpoint=1, step="no answer",
                                phase="open", paused=False, revision="abc")
                if args == ("resume", "room", "--cancel"):
                    del room["continuation"]
                    return dict(continuation_reason="Cancelled by owner")
                if args[0] == "resume":
                    self.assertEqual(args, ("resume", "room", "--at-reset"))
                    room["continuation"] = dict(seat="a", profile="claude:fixture:low", local="15:01", utc="13:01")
                return room
            b = Bridge(wire, dict(desktop=False), ":memory:", local)
            self.addCleanup(b.db.close)
            root = wire.post("Room")
            b.bind(root, "room", signature(wire.get(root)), False)
            for cmd in ("!glad resume at reset", "!glad status"):
                before = len(wire.out)
                wire.post(cmd, root)
                b.tick()
                body = " ".join(text for _, text in wire.out[before:])
                for expected in (words, "15:01", "13:01 UTC", "claude:fixture", "!glad resume cancel"):
                    self.assertIn(expected, body)
            wire.post("!glad resume cancel", root)
            b.tick()
            self.assertNotIn("continuation", room)
            self.assertIn("abgesagt" if language == "de" else "cancelled", wire.out[-1][1])

    def test_status_replacement(self):
        for case in ("clean","refused","author","root","receipt","edited","addition","limit","failed","lost"):
            with self.subTest(case=case), tempfile.TemporaryDirectory() as tmp:
                wire = Wire()
                cfg = dict(desktop=False)
                path = Path(tmp)/"bridge.db"
                job = dict(job="first",seat="a",state="done",answer="First answer")
                if case=="addition":
                    job["additions"]=[dict(seq=1,state="taken in")]
                if case=="limit":
                    job["limits"]=[dict(provider="claude",status="warning",window="five_hour")]
                if case=="failed":
                    job["state"]="uncertain"
                view = dict(id="room",jobs=[job],phase="open")
                def local(*args):
                    return view
                b = Bridge(wire,cfg,path,local)
                root = wire.post("!glad chat First")
                b.tick()
                key = "notice-"+root
                original = wire.cards[key]
                if case=="addition":
                    self.assertIn("Ergänzung",original["message"])
                if case=="limit":
                    self.assertIn("Vorwarnung",original["message"])
                if case=="author":
                    original["user_id"]=wire.owner
                if case=="root":
                    original["root_id"]="other"
                if case=="receipt":
                    original["props"]["gladsheim_receipt"]="answer"
                if case=="edited":
                    original["message"]+=" ergänzt"
                b.db.close()
                b = Bridge(wire,cfg,path,local)
                msg = wire.post("!glad next Second",root)
                second = dict(job="second",seat="a",state="done",answer="Second answer")
                view["jobs"]=[second]
                # Simulate the handoff after start. Only a recorded status replaces the old one.
                b.handled(msg)
                b.track(wire.get(msg),root,[second],"publish")
                if case!="lost":
                    b.send(root,"notice-"+msg,"Begonnen")
                with patch.object(wire,"api",wraps=wire.api) as delete:
                    if case=="refused":
                        delete.side_effect=Blocked()
                    b.tick()
                    b.tick()
                    self.assertEqual(delete.call_count,int(case in ("clean","refused")))
                b.db.close()
                b = Bridge(wire,cfg,path,local)
                b.tick()
                b.db.close()
                self.assertEqual(wire.deleted,[key] if case=="clean" else [])
                self.assertEqual(sum("Second answer" in body for _,body in wire.out),1)

    def test_all_answer_parts_need_receipts(self):
        wire = Wire()
        job = dict(job="first",seat="a",state="done",answer="x"*4000)
        view = dict(id="room",jobs=[job],phase="open")
        b = Bridge(wire,dict(desktop=False),":memory:",lambda *args:view)
        self.addCleanup(b.db.close)
        root = wire.post("!glad chat First")
        def lose(target, body, key):
            receipt = Wire.reply(wire,target,body,key)
            if "Teil 2 von 2" in body:
                raise Blocked("Lost receipt")
            return receipt
        wire.reply = lose
        b.tick()
        self.assertIsNone(b.one("SELECT completed FROM room_status"))
        self.assertEqual(len(wire.out),3)
        b.tick()
        self.assertTrue(b.one("SELECT completed FROM room_status"))
        self.assertTrue(bridge_module.addressing.published(b, job))
        self.assertTrue(all(len(body) <= 3500 for _, body in wire.out))
        self.assertEqual(len(wire.out),3)

    def test_summary_actions(self):
        b = Bridge(Wire(),dict(desktop=False),":memory:",lambda *args:None)
        self.addCleanup(b.db.close)
        view = dict(jobs=[],remaining=2,round={})
        for kind,state,command in [("point","open","waiting"),("forseti","decision","step"),("clarify","","clarify Antwort"),
                                   ("assignment","draft","work"),("assignment","complete","work accept")]:
            view["round"]["waiting"]=dict(kind=kind,status=state)
            body = b.summary(view,dict(pair=[]),[],"publish")
            self.assertIn(f"`!glad {command}`",body)
            self.assertEqual(body.count("!glad"),1)
            self.assertLessEqual(len(body.splitlines()),3)

    def test_live_round(self):
        wire = Wire()
        jobs = [dict(job="1", seat="b", state="reserved", native=dict(state="started")),
                dict(job="2", seat="a", state="waiting")]
        view = dict(id="room", jobs=jobs, phase="open", deadline=now()//1000+120)
        cfg = {"desktop":False,"profiles": ["claude:test:low", "claude:test:low"]}
        b = Bridge(wire, cfg, ":memory:", lambda *args: view)
        self.addCleanup(b.db.close)
        root = wire.post("!glad chat order")
        b.tick()
        b.tick()
        self.assertEqual(len(wire.updates), 1)
        self.assertIn("wartet auf B", wire.out[0][1])
        self.assertEqual(wire.updates[-1][1], {"b"})
        jobs[0].update(state="done", answer="First reply")
        jobs[1].update(state="reserved", native=dict(state="started"))
        b.tick()
        self.assertEqual(wire.updates[-1][1], {"a"})
        self.assertIn("First reply", wire.out[-1][1])
        b.tick()
        jobs[1].update(state="done", answer="Second reply")
        b.tick()
        self.assertEqual(wire.updates[-1][1], set())
        self.assertEqual(len(wire.out), 3)
        self.assertEqual(wire.out[0][1], "Noch 10 Antworten")
        self.assertIn("Second reply", wire.out[-1][1])
        self.assertTrue(all(r == root for r, _ in wire.out))

    def test_codex_file_login(self):
        wire=Wire()
        def local(*args):
            failure=sp.CompletedProcess([],1,b"",b"Error: Codex needs a ChatGPT login in auth.json. private")
            with patch.object(bridge_module.subprocess,"run",return_value=failure):
                return engine(*args)
        b=Bridge(wire,dict(desktop=False),":memory:",local)
        self.addCleanup(b.db.close)
        wire.post("!glad chat Frage")
        b.tick()
        text=wire.out[-1][1]
        self.assertIn("Codex benötigt",text)
        self.assertIn("auth.json",text)
        self.assertIn("codex login",text)
        self.assertNotIn("private",text)

    def test_undone_change(self):
        said=bridge_module.assignment.reason("The writer undid the whole change. Nothing differs from the approved base")
        self.assertIn("vollständig zurückgenommen",said)

    def test_codex_probe_refusal(self):
        self.assertIn("Sandbox-Prüfung", bridge_module.assignment.reason("Codex sandbox check failed."))
        self.assertIn("codex login", bridge_module.assignment.reason("Codex needs a ChatGPT login in auth.json."))
        retained = ". Owner can inspect retained work or cancel and replan."
        for message, shown in (
                ("The client finished without an answer", "leer geantwortet"),
                ("The client finished without an answer: Try later", "Try later"),
                ("The sign-in expired during the work", "neue Anmeldung"),
                ("The provider ended the call without an answer: Overloaded", "Overloaded"),
                ("No prompt was sent. Codex needs a ChatGPT login in auth.json.", "codex login"),
                ("No prompt was sent. claude is not signed in with the owner's subscription on host. Check claude auth login. "
                 "Nothing started, no turn used.", "anmelden")):
            said = bridge_module.assignment.reason(message+retained)
            self.assertIn(shown, said, message)
            self.assertNotIn("retained", said)
        wire=Wire()
        view=dict(id="room",jobs=[],notice="Saved. Codex sandbox check failed. Update Codex.")
        b=Bridge(wire,dict(desktop=False),":memory:",lambda *args:view)
        self.addCleanup(b.db.close)
        wire.post("!glad chat Frage")
        b.tick()
        text=wire.out[-1][1]
        self.assertIn("Sandbox-Prüfung",text)
        self.assertIn("gladsheim doctor",text)
        self.assertNotIn("Update Codex",text)

    def test_turn_diagnostics(self):
        for fields, expected in [({"failure":"sandbox"},"Sandbox-Prüfung"), ({"failure":"empty"},"leer geantwortet"), ({"failure":"timeout"},"nicht mehr reagiert"),
                                 ({"failure":"too_large"},"zu groß"),
                                 ({"login_required":True},"neue Anmeldung"), ({"tool_issue":True},"unvollständig")]:
            wire=Wire()
            job=dict(job="1", seat="b", state="reserved", **fields)
            view=dict(id="room", jobs=[job], phase="open")
            b=Bridge(wire, dict(desktop=False,profiles=["a","b"]), ":memory:", lambda *args: view)
            self.addCleanup(b.db.close)
            wire.post("!glad chat order")
            b.tick()
            if "tool_issue" in fields:
                job.update(state="done",answer="Answer kept")
            else:
                job.update(state="uncertain")
            b.tick()
            b.tick()
            self.assertEqual(len(wire.out),2)
            self.assertIn(expected,wire.out[-1][1])
            if "tool_issue" in fields:
                self.assertIn("Answer kept",wire.out[-1][1])

    def test_invalid_follow_up_releases_room(self):
        from bridge import signature
        wire = Wire()
        jobs = [dict(job="turn", seat="a", state="done", answer="Held reply")]
        b = Bridge(wire, dict(desktop=False, profiles=["a","b"]), ":memory:",
                   lambda *args: dict(id="room", jobs=jobs))
        self.addCleanup(b.db.close)
        root = wire.post("Room")
        b.bind(root, "room", signature(wire.get(root)), False)
        for change in ("edit_at", "delete_at"):
            msg = wire.post("Question", root)
            b.track(wire.get(msg), root, jobs, "publish")
            with patch.object(wire, "get", side_effect=Blocked("Temporary outage")):
                b.tick()
            self.assertEqual(b.one("SELECT id FROM pending"), msg)
            wire.posts[msg][change] = 1
            b.tick()
            self.assertFalse(b.one("SELECT count(*) FROM pending"))
        self.assertNotIn("Held reply", str(wire.out))

    def test_recheck_tracks_returned_turn(self):
        from bridge import signature
        wire = Wire()
        root = wire.post("Review")
        msg = wire.post("!glad recheck P1 kriterium Test jetzt 0123456789", root)
        def local(*args):
            if args[0] == "recheck":
                return dict(approve="0123456789ab", reviewer="a", turns=1)
            if "--approve" in args:
                self.assertEqual(args[args.index("--client")+1],"a")
            return dict(jobs=[dict(job="report" if args[0]=="show" else "check", seat="a", state="ready")])
        b = Bridge(wire, dict(desktop=False, profiles=["a","b"]), ":memory:", local)
        self.addCleanup(b.db.close)
        b.bind(root, "room", signature(wire.get(root)), False)
        b.recheck(wire.get(msg), root, msg, "room", ["a","b"], "P1 kriterium Test jetzt 0123456789",
                  False, lambda body: None)
        self.assertEqual(json.loads(b.one("SELECT jobs FROM pending")), ["check"])

    def test_coverage_before_and_after_deciding(self):
        wire = Wire()
        first = dict(turn=1, coverage=dict(checked="Beleg", not_checked="nothing"),
                     coverage_text="Checked: Beleg\nNot checked: nothing")
        second = dict(turn=2, coverage={}, coverage_text="no coverage stated")
        view = dict(id="room", phase="open", jobs=[first,second])
        def local(*args):
            if args[0]=="waiting":
                return dict(items=[],coverage=view["jobs"])
            self.assertEqual(args, ("why","room"))
            return ("Coverage · Turn 1\n    Checked: Beleg\n    Not checked: nothing\n"
                    "Coverage · Turn 2\n    no coverage stated\n    Checked: Original\n"
                    "\nAssignment state · held\n")
        b = Bridge(wire, dict(desktop=False), ":memory:", local)
        self.addCleanup(b.db.close)
        root = wire.post("!glad waiting")
        stamp = bridge_module.signature(wire.get(root))
        b.point_card(root,"room",root,stamp)
        b.finding("why","",view,root,root,stamp,False,None)
        for body in (wire.out[0][1],wire.out[-1][1]):
            self.assertIn("Geprüft: Beleg",body)
            self.assertIn("Nicht geprüft: nichts",body)
            self.assertIn("Kein Prüfumfang angegeben",body)
        self.assertIn("Checked: Original",wire.out[-1][1])
        self.assertIn("Stand des Auftrags · angehalten",wire.out[-1][1])

    def test_recheck_finding_target(self):
        wire = Wire()
        calls = []
        def local(*args):
            calls.append(args)
            free = "--independent" in args
            return dict(approve="0123456789ab",reviewer="independent" if free else "b",independent=free,turns=1,
                        previous={},proposed={"commit":"abc"},changed=[],remaining=3,
                        previous_version=1,previous_status="open")
        b = Bridge(wire, dict(desktop=False, profiles=["a","b"]), ":memory:", local)
        self.addCleanup(b.db.close)
        for target,flag in [("B","--seat"),("frisch B","--client")]:
            replies = []
            text = f"P1 {target} kriterium Windows"
            b.recheck({}, "", "", "room", ["a","b"], text, False, replies.append)
            self.assertIn(flag,calls[-1])
            self.assertEqual("--independent" in calls[-1],target!="B")
            self.assertEqual(calls[-1][-2:],("--client","b"))
            self.assertIn(text,replies[0])
            self.assertIn("abc",replies[0])

    def test_shared_session_assignment(self):
        wire=Wire()
        room="a"*36
        cfg=dict(conversation=True,url="https://chat.invalid",channel=wire.channel,
                 projects={"app":dict(path=str(Path.cwd()),revision="b"*40)})
        plan=dict(ticket="original",delegated=True,writer="codex:fixture:low",reviewer="claude:fixture:high")
        def local(*args):
            if args[0]=="chat-preview":
                return dict(room=room,scope=b.scope,destination=b.destination,channel=wire.channel,
                            digest="shown",header="Übergabe",messages=[dict(job="j",text="Auftrag")],
                            project=dict(name="app",revision="b"*40),assignment="original")
            if args[0]=="show":
                return dict(mattermost=b.scope)
            if args[0]=="work":
                self.assertEqual(args,("work",room,"status"))
                return dict(state="complete",plan=plan)
            self.assertEqual(args,("bind-chat",room,b.scope))
        b=Bridge(wire,cfg,":memory:",local)
        self.addCleanup(b.db.close)
        with tempfile.TemporaryDirectory() as home:
            bridge_module.write_catalog(Path(home),b,cfg)
            request=Path(home)/f"share-{room}.request"
            asked=json.dumps(dict(digest="shown",scope=b.scope,expires=time.time()+50))
            for call,error in (("check",Blocked("Mattermost HTTP 502")),("post_thread",Blocked("Mattermost HTTP 429"))):
                request.write_text(asked)
                with patch.object(wire,call,side_effect=error):
                    b.export_desktop()
                self.assertEqual(request.with_suffix(".status").read_text(),"changed")
            request.write_text(asked)
            b.export_desktop()
            self.assertEqual(request.with_suffix(".status").read_text(),"linked")
        root=b.one("SELECT root FROM work_threads WHERE room=?",room)
        self.assertTrue(root)
        import assignment
        replies=[]
        def status():
            post=wire.get(wire.post("!glad work",root))
            assignment.request(b,room,root,post,"work","",bridge_module.signature,replies.append)
            return replies[-1]
        self.assertIn("Übergebener Auftrag · geprüft",status())
        self.assertIn("!glad work accept",replies[-1])
        plan["ticket"]="different"
        self.assertIn("anderen Verlauf",status())

    def test_assignment_answer(self):
        wire=Wire()
        root=wire.post("Review")
        elsewhere=wire.post("Anderer Auftrag")
        actions=[]
        question=dict(role="writer",verdict="question",finding="Welche Datei?",asked_at=now()//1000)
        result=dict(awaiting_answer=True,answer_stamp="current",history=[question])
        order=dict(state="held",plan=dict(ticket="t"),result=result,stamp="plan")
        def local(*args):
            if args==("work","room","status"):
                return order
            actions.append(args)
            if args[-1]=="zu spät":
                error=Blocked("held")
                error.detail="Insufficient budget for the writer and review"
                raise error
            return dict(state="queued")
        b=Bridge(wire,dict(desktop=False),":memory:",local)
        self.addCleanup(b.db.close)
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(root,"room",bridge_module.signature(wire.get(root))))
        b.db.execute("INSERT INTO links VALUES(?,?,?)",(elsewhere,root,bridge_module.signature(wire.get(elsewhere))))
        b.db.execute("INSERT INTO work_threads VALUES('room',?,'t')",(root,))
        def send(text,thread=root,**changes):
            post=wire.get(wire.post("!glad work answer "+text,thread))
            post.update(changes)
            b.incoming(post)
            return post
        send("falsch",user_id="reader")
        send("falsch",elsewhere)
        send("falsch",create_at=now()-5000)
        send("")
        self.assertFalse(actions)
        send("zu spät")
        self.assertIn("Aufrufe reichen nicht",wire.out[-1][1])
        post=send("Änderung | nur hier")
        self.assertIn("Antwort gespeichert",wire.out[-1][1])
        self.assertEqual(actions[-1],("work","room","answer","--expected","current","--","Änderung | nur hier"))
        b.incoming(post)
        order["state"]="cancelled"
        send("wiederholt")
        self.assertIn("Keine passende Rückfrage",wire.out[-1][1])
        self.assertEqual(len(actions),2)

    def test_assignment_acceptance(self):
        import assignment
        from bridge import signature
        wire=Wire()
        root=wire.post("Review")
        elsewhere=wire.post("Same room")
        plan=dict(ticket="t",transport="native",base="a"*40,reviewer="claude:fixture:low",
                  budget=4,minutes=30,fixes=1)
        result=dict(reviewed="b"*40,history=[dict(role="writer",tests="passed: cargo test"),
                    dict(role="reviewer",verdict="pass",finding="x"*900+" Ende @here ```")])
        delta="+ä @channel `````\n"+"+漢字\n"*3000
        diff=dict(text=delta,lines=len(delta.splitlines()),files=[dict(path="Größe",added=3001,removed=2)])
        order=dict(state="complete",plan=plan,result=result,stamp="original",diff=diff,
                   criterion_table="Criterion | B\nC1 | not met · Größe\nOwner note: A reviewer gave pass with an unmet criterion.",
                   limits=[dict(provider="claude",step=2,status="warning",window="five_hour")])
        actions=[]
        def local(*args):
            if args==("work","room","status"):
                return order
            actions.append(args)
            return dict(state="accepted" if args[2]=="accept" else "queued", plan=plan)
        b=Bridge(wire,dict(desktop=False),":memory:",local)
        self.addCleanup(b.db.close)
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(root,"room",signature(wire.get(root))))
        b.db.execute("INSERT INTO links VALUES(?,?,?)",(elsewhere,root,signature(wire.get(elsewhere))))
        b.db.execute("INSERT INTO work_threads VALUES('room',?,'t')",(root,))
        def send(thread=root):
            msg=wire.post("!glad work accept",thread)
            b.incoming(wire.get(msg))
            return msg,"work-"+msg
        def vote(key):
            wire.votes[key]=now()
            assignment.reactions(b,signature)

        for state,hint in (("draft","Entwurf"),("paused","resume"),("running","pause"),
                           ("rehearsed","Probelauf"),("accepted","adopt")):
            order["state"]=state
            send()
            self.assertIn(hint,wire.out[-1][1])
        order["state"]="complete"
        send(elsewhere)
        self.assertIn("ursprünglichen Thread",wire.out[-1][1])
        send("")
        self.assertIn("ursprünglichen Thread",wire.out[-1][1])
        self.assertFalse(b.one("SELECT 1 FROM work_cards"))
        self.assertFalse(actions)
        self.assertIn("!glad work accept",assignment.next_step(order))
        self.assertIn("!glad work stop",assignment.next_step(order))

        before=len(wire.out)
        msg,first=send()
        blocks=wire.out[before:-1]
        self.assertEqual(len(blocks),4)
        for n,(thread,body) in enumerate(blocks,1):
            self.assertEqual(thread,root)
            self.assertLessEqual(len(body),3500)
            self.assertTrue(body.startswith(f"Teil {n} von 4\n\n"))
            body=body.split("\n\n",1)[1]
            self.assertTrue(body.startswith("```diff\n") and body.endswith("\n```"))
            self.assertEqual(body.count("```"),2)
            self.assertNotIn("@channel",body)
        self.assertEqual("".join(body.split("\n\n",1)[1][8:-4] for _,body in blocks).replace("\u200b",""),delta)
        body=wire.get(first)["message"]
        for item in (plan["base"],result["reviewed"],"Größe","+3001","−2","cargo test","bestanden",
                     "Ende","Vorwarnung","10 Minuten","Kein Push oder Merge"):
            self.assertIn(item,body)
        self.assertNotIn("@here",body)
        self.assertIn("Auftragsplan",body)
        self.assertIn("C1 | nicht erfüllt · Größe",body)
        self.assertIn("Hinweis für dich",body)
        self.assertIn("Kein Prüfumfang angegeben",body)
        self.assertNotIn("Geänderte Testdateien",body)
        result["history"][0]["red_green"]="proven"
        diff["changed_tests"]=[dict(path="tests/a",status="deleted",added=0,removed=3,skip=False),
                               dict(path="tests/b",status="changed",added=1,removed=2,skip=True)]
        before=len(wire.out)
        _,tested=send()
        self.assertIn("gelöscht +0 −3  tests/a",wire.out[before][1])
        self.assertIn("geändert +1 −2  tests/b · neue Markierung zum Überspringen",wire.get(tested)["message"])
        self.assertIn("ohne die Änderung",wire.get(tested)["message"])
        diff["text"]="+"*15000
        diff["files"][0]["non_utf8"]=True
        result["history"][0]["red_green"]="could not run"
        _,large=send()
        self.assertIn("kein UTF-8",wire.get(large)["message"])
        self.assertIn("Gegenprobe konnte nicht ausgeführt werden",wire.get(large)["message"])
        self.assertIn("Geänderte Testdateien",wire.get(large)["message"])
        diff["text"]=delta
        del diff["changed_tests"],result["history"][0]["red_green"]
        result["history"][0]["summary"]="Änderung am Beispiel"
        result["history"][1]["coverage"]=dict(checked="Beispiel",not_checked="Tests fehlen")
        extra="codex:fixture:high"
        original=result["history"]
        result["history"]=[dict(role="writer",tests="alter Test"),dict(role="reviewer",verdict="fix",finding="veraltet"),
                           *original,dict(role="reviewer",profile=extra,paths=["core","scripts"],verdict="pass",finding="Geprüft")]
        _,multi=send()
        body=wire.get(multi)["message"]
        self.assertIn("Änderung am Beispiel",body)
        for item in (plan["reviewer"],extra,"core, scripts","Geprüft: Beispiel","Nicht geprüft: Tests fehlen","cargo test"):
            self.assertIn(item,body)
        self.assertEqual(body.count("Urteil von"),2)
        self.assertNotIn("veraltet",body)
        self.assertNotIn("alter Test",body)
        result["history"].extend(dict(role="reviewer",profile=f"claude:extra{i}:high",paths=["core"],
                                      verdict="pass",finding="x"*900) for i in range(7))
        _,many=send()
        body=wire.get(many)["message"]
        self.assertEqual(body.count("Urteil von"),9)
        self.assertLess(len(body),4000)
        self.assertIn("Begründungen siehe oben",body)
        result["history"]=original
        vote("diff-"+msg+"-0")
        plan.update(delegated=True,review_base="d"*40,writer="codex:fixture:low")
        _,handed=send()
        self.assertIn("Basis `"+"d"*40+"`",wire.get(handed)["message"])
        self.assertIn("Änderungen der übergebenden Sitzung",wire.get(handed)["message"])
        self.assertIn(plan["base"],wire.get(handed)["message"])
        send(elsewhere)
        self.assertIn("ursprünglichen Thread",wire.out[-1][1])
        self.assertFalse(actions)
        diff.update(text="+ü\n"*6000,lines=6000)
        before=len(wire.out)
        _,second=send()
        self.assertEqual(len(wire.out),before+1)
        for item in ("6000 Zeilen","nicht vollständig","Terminal","8","Größe","✅"):
            self.assertIn(item,wire.get(second)["message"])
        vote(first)
        self.assertFalse(actions)
        # A later status must never supply a different stamp or commit.
        order["stamp"]="new"
        result["reviewed"]="c"*40
        vote(second)
        vote(second)
        self.assertEqual(actions,[("work","room","accept","b"*40,"original")])
        self.assertIn("!glad work adopt",wire.out[-1][1])

        for change in ("command","card","expiry","room","thread","grant"):
            msg,key=send()
            if change=="command":
                wire.posts[msg]["message"]="!glad work"
            elif change=="card":
                wire.cards[key]["message"]+="!"
            elif change=="expiry":
                b.db.execute("UPDATE work_cards SET created=0")
            elif change=="thread":
                wire.cards[key]["root_id"]=elsewhere
            elif change=="grant":
                b.approvals.withdraw("mm:work:room")
            else:
                b.db.execute("UPDATE rooms SET room='other' WHERE root=?",(root,))
            vote(key)
            self.assertEqual(len(actions),1)
            b.db.execute("UPDATE rooms SET room='room' WHERE root=?",(root,))

        for reason,hint in (("checkout changed since review","Arbeitskopie"),
                            ("policy changed","Berechtigung"),
                            ("only the current reviewed revision can be accepted","Revision"),
                            ("The project test must pass","Projekttest"),
                            ("room, decision or approved scope changed","Beschluss")):
            _,key=send()
            error=Blocked()
            error.detail=reason
            with patch.object(b,"call",side_effect=error) as refused:
                vote(key)
                vote(key)
                refused.assert_called_once_with("work","room","accept","c"*40,"new")
            self.assertIn(hint,wire.out[-1][1])
            self.assertIn("nichts geändert",wire.out[-1][1])

        msg=wire.post("!glad work accept | Getestet: Größe stimmt",root)
        b.incoming(wire.get(msg))
        self.assertIn("Abnahmegrund: Getestet: Größe stimmt",wire.out[-1][1])
        vote("work-"+msg)
        self.assertEqual(actions[-1],("work","room","accept","c"*40,"new","--reason=Getestet: Größe stimmt"))

        # A start card can only approve the draft, even with a complete status.
        msg=wire.post("!glad work",root)
        assignment.card(b,"room",root,wire.get(msg),signature,"Entwurf","start")
        vote("work-"+msg)
        self.assertEqual(actions[-1],("work","room","approve","start"))

        msg=wire.post("!glad work accept",root)
        with patch.object(b,"call",side_effect=TimeoutError()):
            with self.assertRaises(TimeoutError):
                b.incoming(wire.get(msg))
        self.assertTrue(b.one("SELECT 1 FROM received WHERE id=?",msg))
        diff.update(text="+ok\n",lines=1)
        reply=wire.reply
        def lose_card(thread,body,key):
            if key=="work-"+msg:
                raise TimeoutError()
            return reply(thread,body,key)
        with patch.object(wire,"reply",side_effect=lose_card):
            with self.assertRaises(TimeoutError):
                b.incoming(wire.get(msg))
        b.incoming(wire.get(msg))
        self.assertFalse(b.one("SELECT 1 FROM work_cards"))
        _,key=send()
        with patch.object(b,"call",side_effect=TimeoutError()) as lost:
            with self.assertRaises(TimeoutError):
                vote(key)
            vote(key)
            lost.assert_called_once_with("work","room","accept","c"*40,"new")

    def test_diff_that_needs_five_posts_becomes_a_list(self):
        import assignment
        history = [dict(role="writer", tests="passed: test"), dict(role="reviewer", verdict="pass", finding="ok")]
        diff = dict(text="+"*139+"\n", lines=1, files=[dict(path="file", added=1, removed=0)])
        diff["text"] = (diff["text"]*100)[:13990]
        order = dict(state="complete", stamp="s", diff=diff, result=dict(reviewed="b"*40, history=history),
                     plan=dict(ticket="t", transport="native", base="a"*40, reviewer="r", budget=4, minutes=30, fixes=1))
        wire, b, root = self.linked(lambda *args: order)
        assignment.acceptance(b, "room", root, wire.get(root), bridge_module.signature, order, Mock(), "")
        self.assertEqual(len(wire.out), 1)
        self.assertIn("nicht vollständig", wire.out[0][1])

    def test_question_reasons_and_missing_sources(self):
        import assignment
        for reason,hint in (("requirements","Anforderung"),("permission","Erweitere die Freigabe"),
                            ("environment","Repariere die Umgebung"),("unknown","Sonstiges"),(None,"Sonstiges")):
            item=dict(verdict="question",reason=reason)
            self.assertIn(hint,assignment.judgment(dict(reviewer="A"),item))
        for source,label in (("specification","Spezifikation"),("written project rules","Projektregeln")):
            text=bridge_module.point_question(dict(missing_source=source))
            self.assertIn("nicht prüfbar",text)
            self.assertIn(label,text)

    def test_red_green_needs_project_test(self):
        wire=Wire()
        root=wire.post("Review")
        def local(*args):
            if args[:3]==("work","room","plan"):
                self.assertEqual(args[3:],("--direct","--red-green","--","Fehler beheben"))
                error=Blocked("held")
                error.detail="Red-green needs a configured project test"
                raise error
            return dict(id="room",jobs=[])
        b=Bridge(wire,dict(desktop=False),":memory:",local)
        self.addCleanup(b.db.close)
        b.projects={"app":{}}
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(root,"room",bridge_module.signature(wire.get(root))))
        b.incoming(wire.get(wire.post("!glad fix rot-grün Fehler beheben",root)))
        self.assertIn("Rot-Grün braucht einen eingerichteten Projekttest",wire.out[-1][1])
        self.assertFalse(b.one("SELECT 1 FROM work_cards"))

    def test_file_review_cards(self):
        import assignment
        wire=Wire()
        root=wire.post("Review")
        profile="codex:fixture:high"
        plan=dict(ticket="t",task="Hilfe",scope="Text",criteria="Lesbar",tests="diff-check",
                  base="a"*40,writer="codex:fixture:low",reviewer="claude:fixture:low",transport="native",
                  choices={},reference="direct",budget=2,minutes=30,fixes=1,follow_up=True,policy=dict(test=["check"],review_files=["core="+profile]))
        order=dict(plan=plan,state="draft",missing=[],stamp="s",possible_calls=6)
        requests=[]
        def local(*args):
            requests.append(args)
            return order
        b=Bridge(wire,dict(desktop=False),":memory:",local)
        self.addCleanup(b.db.close)
        b.db.execute("INSERT INTO work_threads VALUES('room',?,'t')",(root,))
        replies=[]
        def show(text):
            post=wire.get(wire.post("!glad work "+text,root))
            assignment.request(b,"room",root,post,"work",text,bridge_module.signature,replies.append,order)
        with patch.object(assignment,"seats",return_value={}):
            show("")
            show('--template "Kurze Hilfe" --criteria "Lesbar" Hilfe ergänzen')
            self.assertIn(("work","room","plan","--template","Kurze Hilfe","--criteria","Lesbar","--","Hilfe ergänzen"),requests)
            self.assertIn("Kriterien: Lesbar",wire.out[-1][1])
            plan["red_green"]=True
            show("rot-grün Hilfe ergänzen")
            self.assertIn(("work","room","plan","--red-green","--","Hilfe ergänzen"),requests)
            self.assertIn("Rot-Grün",wire.out[-1][1])
            show("rot-grün")
            self.assertIn("Beispiel",replies[-1])
            show('--template "Offen')
            self.assertIn("Beispiel",replies[-1])
        for text in ("Bei Änderungen an core prüft "+profile,"verbraucht das eine Korrektur","6 Aufrufe","2 Aufrufe","✅"):
            self.assertIn(text,wire.out[-1][1])
        order.update(state="held",result=dict(message="Insufficient budget for all required reviews"),
                     pending_reviews=[dict(profile=profile,paths=["core"])])
        show("")
        self.assertIn("reichen nicht",replies[-1])
        self.assertIn("noch kein Urteil",replies[-1])
        show("accept")
        self.assertIn("Keine Abnahme möglich",replies[-1])

    def test_missing_assignment(self):
        import assignment
        wire = Wire()
        root = wire.post("Review")
        def local(*args):
            self.assertEqual(args, ("work", "room", "status"))
            return dict(state="none")
        b = Bridge(wire, dict(desktop=False, profiles=["a","b"]), ":memory:", local)
        self.addCleanup(b.db.close)
        for action in ("stop", "pause", "resume", "accept"):
            post = wire.get(wire.post("!glad work "+action, root))
            replies = []
            assignment.request(b, "room", root, post, "work", action, bridge_module.signature, replies.append)
            self.assertIn("Kein Auftrag", replies[0])

    def test_opposing_paragraph(self):
        import addressing
        wire=Wire()
        root=wire.post("Room")
        post=wire.get(wire.post("!glad quote + 2.1",root))
        b=Bridge(wire,dict(desktop=False,profiles=["a","b"]),":memory:",lambda *args:None)
        self.addCleanup(b.db.close)
        view=dict(id="room",participants=[dict(seat="a",label="A")],
                  jobs=[dict(job=s,seat=s,answer=s,delivery_status="sent") for s in "ab"])
        pin=dict(answer=1,seat="a",question="",paragraph=1,of=1,excerpt="Ja",material="argument",
                 profile="example",against=dict(answer=2,source="b",paragraph=1,excerpt="Nein"),after="b")
        replies=[]
        with patch.object(addressing,"request",return_value=pin), patch.object(b,"call",return_value=pin):
            def preview():
                addressing.preview(b,root,view,"quote","+ 2.1",
                                   lambda body:replies.append(body) or True,post,bridge_module.signature)
            preview()
            self.assertIn("Gegenposition · Antwort 2",replies[-1])
            self.assertIn("> Nein",replies[-1])
            self.assertEqual(addressing.against(pin),["--against","b:1"])
            view["jobs"][1]["delivery_status"]="held"
            preview()
            self.assertIn("Nur bereits im Chat veröffentlichte",replies[-1])
            self.assertNotIn("Nein",replies[-1])
            # The last check was asked at the terminal.
            view["jobs"][1]["delivery_status"]="sent"
            pin["question"]="Local question"
            view["jobs"].append(dict(job="c",seat="a",answer="Checked"))
            pin["after"]="c"
            preview()
            self.assertIn("!glad quote A 2.1",replies[-1])
            self.assertNotIn("Local question",replies[-1])
            view["jobs"][2]["delivery_status"]="sent"
            preview()
            self.assertIn("Local question",replies[-1])

    def test_quote_requires_receipt(self):
        import addressing
        wire = Wire()
        root = wire.post("Room")
        post = wire.get(wire.post("!glad quote A 1.1", root))
        b = Bridge(wire, dict(desktop=False, profiles=["a","b"]), ":memory:", lambda *args: None)
        self.addCleanup(b.db.close)
        view = dict(id="room", participants=[dict(seat="a", label="A")],
                    jobs=[dict(job="turn", answer="Answer", seat="a", delivery_status="sent")])
        pin = dict(room="room", seat="a", answer=1, question="", paragraph=1, of=1, excerpt="Answer",
                   material="argument", profile="example", after="turn", origin=post["id"]+":"+bridge_module.signature(post))
        key = "notice-"+post["id"]
        def lose(*args):
            Wire.reply(wire, *args)
            raise TimeoutError("Lost receipt")
        with patch.object(b, "call", return_value=pin) as call:
            with patch.object(wire, "reply", side_effect=lose), self.assertRaises(TimeoutError):
                addressing.preview(b, root, view, "quote", "A 1.1",
                                   lambda body: b.send(root, key, body), post, bridge_module.signature)
            self.assertFalse(any(args[:2] == ("cite","drop") for args, _ in call.call_args_list))
            self.assertTrue(b.quoted(root))
            later = dict(create_at=wire.cards[key]["create_at"]+1)
            with patch.object(wire, "recover", side_effect=Blocked):
                self.assertIsNone(addressing.request(b, root, view, later))
            self.assertIs(addressing.request(b, root, view, later), pin)
            self.assertEqual(b.one("SELECT receipt FROM outbox WHERE id=?", key), key)
            self.assertEqual(len(wire.out), 1)

    def test_question_must_follow_quote(self):
        wire = Wire()
        view = dict(id="room", jobs=[dict(job="turn", state="done", answer="Answer",
                                         seat="a", delivery_status="sent")])
        def call(*args):
            self.assertEqual(args[0], "show")
            return view
        b = Bridge(wire, dict(desktop=False, conversation=True), ":memory:", call)
        self.addCleanup(b.db.close)
        root = wire.post("Room")
        b.handled(root)
        b.bind(root, "room", bridge_module.signature(wire.get(root)), False)
        b.since = 0
        reach = b.call
        for offset in (1, 0, None):
            post = wire.get(wire.post("!glad quote A 1.1", root))
            question = wire.get(wire.post("Question", root))
            pin = dict(room="room", seat="a", answer=1, question="", paragraph=1, of=1, excerpt="Answer",
                       material="argument", profile="example", source="turn", after="turn",
                       origin=post["id"]+":"+bridge_module.signature(post))
            def reply(*args):
                receipt = Wire.reply(wire, *args)
                wire.cards[receipt]["create_at"] = None if offset is None else question["create_at"] + offset
                return receipt
            with patch.object(b, "call", side_effect=lambda *a: pin if a[0] == "cite" else reach(*a)), \
                    patch.object(wire, "reply", side_effect=reply):
                b.tick()
            self.assertIn("Bitte erneut mit !glad quote", wire.out[-1][1])

    def test_mobile_draft(self):
        wire=Wire()
        jobs=[dict(job="1",seat="a",state="reserved",native=dict(state="started"),
                   discussion=dict(summary="D20   A 10 / B 9   ·   A then B")),
              dict(job="2",seat="b",state="waiting")]
        view=dict(id="room",jobs=jobs,phase="open",remaining=4,deadline=now()//1000+120)
        cfg=dict(desktop=False,profiles=["claude:test:low","codex:fixture:low"])
        calls=[]
        drafts={}
        def engine(*args):
            if args[0]=="correction":
                # Same rules as core/src/corrections.rs: bound to the last started answer.
                op,room=args[1],args[2]
                if op=="set":
                    drafts[room]=dict(text=args[-1],origin=args[args.index("--origin")+1],job=jobs[-1]["job"])
                elif op=="discard":
                    drafts.pop(room,None)
                elif room in drafts:
                    if drafts[room]["job"]!=jobs[-1]["job"]:
                        raise Blocked("earlier answer")
                    return drafts[room]
                return None
            if args[0]!="show":
                calls.append(args)
            return view
        b=Bridge(wire,cfg,":memory:",engine)
        self.addCleanup(b.db.close)
        root=wire.post("!glad chat order")
        b.tick()
        self.assertIn("W20   A 10 / B 9 · A → B",wire.out[0][1])
        self.assertIn("!glad correct",wire.out[0][1])
        draft=wire.post("!glad correct NEW DETAIL",root)
        b.tick()
        self.assertEqual(len(calls),1)
        self.assertEqual(b.correction("room",root,view),"NEW DETAIL")
        wire.post("!glad interrupt",root)
        b.tick()
        self.assertEqual(calls[-1],("interrupt","room","2"))
        self.assertFalse(b.one("SELECT count(*) FROM pending"))
        self.assertTrue(all("unvollständig" not in msg for _,msg in wire.out))
        self.assertIn("unterbrochen",wire.out[0][1])
        wire.posts[draft]["edit_at"]=now()
        self.assertRaises(Blocked,b.correction,"room",root,view)
        jobs[0].update(state="done",answer="one")
        jobs[1].update(state="done",answer="two")
        wire.post("!glad w20",root)
        b.tick()
        self.assertEqual(len(calls),2)
        wire.post("!glad correct FINAL DETAIL",root)
        wire.post("!glad w20",root)
        b.tick()
        self.assertEqual(len(calls),3)
        self.assertIn("d20",calls[-1])
        self.assertEqual(calls[-1][-1],"FINAL DETAIL")
        self.assertIsNone(b.correction("room",root,view))

    def test_publication_recovery(self):
        wire=Wire()
        b=Bridge(wire,dict(profiles=["a","b"]),":memory:")
        self.addCleanup(b.db.close)
        answer=("topic","room","job","receipt","answer")
        view=dict(jobs=[dict(job="job")])
        def lose(*args):
            Wire.reply(wire,*args)
            raise TimeoutError
        wire.reply=lose
        self.assertRaises(TimeoutError,b.publish_answer,*answer)
        self.assertIn("unklar",b.publication_status("topic","room",view))
        b.publish_answer(*answer)
        self.assertEqual("",b.publication_status("topic","room",view))
        wire.cards["receipt"]["delete_at"]=now()
        self.assertIn("fehlt Antwort 1",b.publication_status("topic","room",view))
        b.publish_answer(*answer)
        self.assertEqual(len(wire.out),1)

    def test_assignment_notice(self):
        wire=Wire()
        wire.api=lambda path: dict(username="owner")
        plan=dict(ticket="new",task="Prüfe @all ![Bild]",writer="Autor",reviewer="Erste",
                  project_test=True,passed=True,reason="",reviews=[
                      dict(profile="Erste",verdict="pass"),dict(profile="Zweite",paths=["core"],verdict="pass")])
        queue=[]
        receipts=[]
        def call(*args):
            if args[0]=="chat-queue":
                return list(queue)
            self.assertEqual(args[:2],("chat-receipt",b.scope))
            receipts.append(args[2:])
            if args[-1]!="sent":
                queue.pop(0)
        b=Bridge(wire,dict(profiles=["a","b"]),":memory:",call)
        self.addCleanup(b.db.close)
        root=wire.post("Review")
        stamp=bridge_module.signature(wire.get(root))
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(root,"room",stamp))
        b.db.execute("INSERT INTO desktop_origins VALUES(?,?,?)",("room",root,stamp))
        def publish(key,state):
            queue.append(dict(room="room",notice=key,state=state,assignment=plan))
            b.publish_desktop()
            b.publish_desktop()
        publish("one","complete")
        self.assertEqual(receipts,[("one","uncertain"),("one","sent")])
        self.assertEqual(b.one("SELECT ticket FROM work_threads WHERE root=?",root),"new")
        thread,body=wire.out[-1]
        self.assertEqual(thread,root)
        self.assertTrue(body.startswith("@owner **Auftrag · fertig zur Abnahme**"))
        for part in ("Prüfe @\u200ball ! [Bild]","Umsetzung: Autor","Erste · bestanden","Zweite · bestanden",
                     "Projekttest: bestanden","!glad work accept"):
            self.assertIn(part,body)
        # A separate assignment thread takes precedence over the room's first post.
        child=wire.post("Umsetzung")
        b.db.execute("INSERT INTO links VALUES(?,?,?)",(child,root,bridge_module.signature(wire.get(child))))
        b.db.execute("UPDATE work_threads SET root=?",(child,))
        plan.update(reason="Insufficient budget")
        plan["reviews"][1].pop("verdict")
        publish("two","held")
        self.assertEqual(wire.out[-1][0],child)
        for part in ("angehalten","Aufrufe reichen nicht","noch kein Urteil"):
            self.assertIn(part,wire.out[-1][1])
        plan.update(reason="Client receipt uncertain")
        publish("three","uncertain")
        self.assertIn("nicht bestätigt",wire.out[-1][1])
        plan.update(reason="Owner decision required",awaiting_answer=True,base_failed=True)
        plan["reviews"][1].update(verdict="question",finding="private")
        publish("question","held")
        self.assertIn("Zweite · Rückfrage",wire.out[-1][1])
        self.assertIn("Eine Rückfrage ist offen.",wire.out[-1][1])
        self.assertIn("!glad work answer Text",wire.out[-1][1])
        self.assertIn("bereits auf der Basis",wire.out[-1][1])
        self.assertNotIn("private",wire.out[-1][1])
        wire.posts[child]["message"]="changed"
        publish("four","held")
        wire.posts[child]["delete_at"]=now()
        publish("five","complete")
        self.assertEqual(receipts[-2:],[("four","held"),("five","held")])
        self.assertEqual(len(wire.out),4)

    def test_assignment_notice_waits_for_the_server(self):
        wire = Wire()
        plan = dict(ticket="t", task="Task", writer="w", reviewer="r", project_test=False, passed=None, reason="", reviews=[])
        receipts = []
        def call(*args):
            if args[0] == "chat-queue":
                return [] if receipts else [dict(room="room", notice="n", state="complete", assignment=plan)]
            receipts.append(args[2:])
        b = Bridge(wire, {}, ":memory:", call)
        self.addCleanup(b.db.close)
        root = wire.post("Room")
        stamp = bridge_module.signature(wire.get(root))
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)", (root, "room", stamp))
        b.db.execute("INSERT INTO desktop_origins VALUES(?,?,?)", ("room", root, stamp))
        with patch.object(wire, "check", side_effect=Blocked("Mattermost HTTP 502")):
            b.publish_desktop()
        self.assertFalse(receipts)
        b.publish_desktop()
        self.assertEqual(receipts, [("n", "uncertain"), ("n", "sent")])

    def test_local_assignment_notice(self):
        wire=Wire()
        wire.api=lambda path: dict(username="owner")
        queue=[dict(local="1234abcd",state="held",notice="work-1")]
        receipts=[]
        def call(*args):
            if args[0]=="chat-queue":
                return list(queue)
            self.assertEqual(args[:2],("chat-receipt",b.scope))
            receipts.append(args[2:])
            if args[-1]=="uncertain":
                queue.pop(0)
        b=Bridge(wire,dict(conversation=True,profiles=["a","b"]),":memory:",call)
        self.addCleanup(b.db.close)
        with tempfile.TemporaryDirectory() as home:
            bridge_module.write_catalog(Path(home),b,dict(url="https://chat.invalid",channel=wire.channel))
            b.publish_desktop()
            b.publish_desktop()
            self.assertEqual(len(wire.posts),1)
            root=next(iter(wire.posts))
            self.assertEqual(wire.get(root)["message"],
                "@owner **Auftrag am Rechner · angehalten** · Raum `1234abcd`\n"+bridge_module.assignment.local_notice())
            for text in ("Wie geht es weiter?","!glad chat Neues Thema"):
                msg=wire.post(text,root)
                wire.posts[msg]["create_at"]=b.since+1
                b.incoming(wire.get(msg))
                b.incoming(wire.get(msg))
                self.assertEqual(wire.out[-1],(root,bridge_module.assignment.local_notice()))
            self.assertEqual(len(wire.out),2)
            self.assertFalse(b.one("SELECT room FROM rooms"))
            queue.append(dict(local="abcd1234",state="uncertain",notice="work-2"))
            with patch.object(wire,"check",side_effect=TimeoutError),self.assertRaises(TimeoutError):
                b.publish_desktop()  # Nothing was posted yet, so the notice stays queued.
            with patch.object(wire,"post_thread",side_effect=TimeoutError),self.assertRaises(TimeoutError):
                b.publish_desktop()
            b.publish_desktop()
            self.assertEqual(receipts,[("work-1","uncertain"),("work-1","sent"),("work-2","uncertain")])
            self.assertEqual(len(wire.posts),3)

    def test_session_report(self):
        # What a session reports by itself reaches the thread and calls the owner, nobody else.
        wire=Wire()
        wire.api=lambda path: dict(username="owner") if path=="/users/"+wire.owner else None
        job=dict(job="r",seat="a",asked_by="a",state="done",answer="Done @all, see `x`",
                 question="Reported without being asked",delivery_status="queued")
        receipts=[]
        def call(*args):
            if args[0]=="chat-queue": return [dict(room="room",job="r")]
            if args[0]=="chat-receipt": return receipts.append(args[2:])
            return dict(id="room",jobs=[job],phase="open",mattermost=b.scope)
        b=Bridge(wire,dict(profiles=["a","b"]),":memory:",call)
        self.addCleanup(b.db.close)
        root=wire.post("!glad chat Work")
        from bridge import signature
        stamp=signature(wire.get(root))
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(root,"room",stamp))
        b.db.execute("INSERT INTO desktop_origins VALUES(?,?,?)",("room",root,stamp))
        b.publish_desktop()
        self.assertEqual(wire.out[-1],(root,"@owner **A meldet**\nDone @\u200ball, see `x`"))
        self.assertEqual(receipts,[("r","sent")])
        job["asked_by"]=None
        # B's question was asked again after a usage limit. The first turn no longer names who asked.
        first=dict(job="r",state="done",answer="@b port? @c host?",seat="a")
        old=dict(job="s",seat="b",state="uncertain",question="@b port? @c host?",repeated=True)
        turns=[dict(job=n,seat=s,asked_by="a",state="done",question="@b port? @c host?",answer=n)
               for n,s in (("t","c"),("u","b"))]
        self.assertEqual(Bridge.led_to({"jobs":[first,old,*turns]},[first]),turns)
        b.db.execute("DELETE FROM outbox")
        b.publish_desktop()
        self.assertIn("**Am Rechner**",wire.out[-1][1])
        self.assertNotIn("@owner",wire.out[-1][1])

    def test_desktop_answer_after_a_lost_receipt(self):
        for arrived in (True, False):
            with self.subTest(arrived=arrived):
                wire = Wire()
                job = dict(job="j", seat="a", state="done", answer="x"*4000+"END", question="Question",
                           delivery_status="queued")
                receipts = []
                def call(*args):
                    if args[0] == "chat-queue":
                        return [] if receipts else [dict(room="room", job="j")]
                    if args[0] == "chat-receipt":
                        return receipts.append(args[2:])
                    return dict(id="room", jobs=[job], phase="open", mattermost=b.scope)
                b = Bridge(wire, {}, ":memory:", call)
                self.addCleanup(b.db.close)
                root = wire.post("Room")
                stamp = bridge_module.signature(wire.get(root))
                b.db.execute("INSERT INTO rooms VALUES(?,?,?)", (root, "room", stamp))
                b.db.execute("INSERT INTO desktop_origins VALUES(?,?,?)", ("room", root, stamp))
                with patch.object(wire, "check", side_effect=Blocked("Mattermost HTTP 502")):
                    b.publish_desktop()
                def lose(*args):
                    if arrived:
                        Wire.reply(wire, *args)
                    raise Blocked("Mattermost response interrupted")
                with patch.object(wire, "reply", side_effect=lose) as reply:
                    b.publish_desktop()
                    self.assertEqual(reply.call_count, 1)
                self.assertFalse(receipts)
                b.publish_desktop()
                b.publish_desktop()
                self.assertEqual(receipts, [("j", "sent" if arrived else "uncertain")])
                self.assertEqual(len(wire.out), 4 if arrived else 0)
                self.assertEqual(len(set(wire.out)), len(wire.out))
                self.assertEqual(str(wire.out).count("END"), int(arrived))

    def test_desktop_answer_arrives_after_the_room_stopped(self):
        wire = Wire()
        jobs = [dict(job="j", seat="a", state="done", answer="Finished answer", question="Question", delivery_status="queued"),
                dict(job="k", seat="b", state="done", omission="missing", question="Question", delivery_status="queued")]
        receipts = {}
        def call(*args):
            if args[0] == "chat-queue":
                return [dict(room="room", job=j["job"]) for j in jobs if j["job"] not in receipts]
            if args[0] == "chat-receipt":
                return receipts.update({args[2]: args[3]})
            return dict(id="room", jobs=jobs, phase="stopped", mattermost=b.scope)
        b = Bridge(wire, {}, ":memory:", call)
        self.addCleanup(b.db.close)
        root = wire.post("Room")
        stamp = bridge_module.signature(wire.get(root))
        b.db.execute("INSERT INTO rooms VALUES(?,?,?)", (root, "room", stamp))
        b.db.execute("INSERT INTO desktop_origins VALUES(?,?,?)", ("room", root, stamp))
        for _ in range(3):
            b.publish_desktop()
        self.assertEqual(receipts, dict(j="sent", k="held"))
        self.assertIn("Finished answer", str(wire.out))

    def test_answer_between_participants(self):
        wire = Wire()
        jobs = [dict(job="first", seat="a", state="done", answer="@B? Which port?"),
                dict(job="asked", seat="b", asked_by="a", state="done", answer="Port 8065", question="Which @all port?",
                     delivery_status="queued")]
        receipts = []
        def call(*args):
            if args[0] == "chat-queue":
                return [] if receipts else [dict(room="room", job="asked")]
            if args[0] == "chat-receipt":
                return receipts.append(args[2:])
            return dict(id="room", jobs=jobs, phase="open", mattermost=b.scope)
        b = Bridge(wire, {}, ":memory:", call)
        self.addCleanup(b.db.close)
        root = wire.post("Room")
        stamp = bridge_module.signature(wire.get(root))
        b.bind(root, "room", stamp, False)
        b.db.execute("INSERT INTO desktop_origins VALUES(?,?,?)", ("room", root, stamp))
        b.handled(root)
        b.track(wire.get(root), root, jobs[:1], "publish")
        b.tick()
        b.tick()
        self.assertEqual(receipts, [("asked", "sent")])
        self.assertEqual(len(wire.out), 2)
        self.assertIn("Which port?", wire.out[0][1])
        self.assertEqual(wire.out[1][1], "**A fragt B** · Antwort 2 · Which @\u200ball port?\n\n**B**\nPort 8065")

    def test_answers_between_participants_follow_their_round(self):
        for case in ("channel", "edited", "outage", "command line", "report", "unstarted", "passed", "late"):
            with self.subTest(case=case):
                jobs, sent = [dict(job="old", seat="b", state="done", answer="Old")], []
                view = dict(id="room", phase="open", jobs=jobs, deadline=time.time()+60)
                def turn(job, seat, answer=None, **more):
                    jobs.append(dict(job=job, seat=seat, state="done" if answer else "reserved", answer=answer,
                                     **(dict(question="Question") | more)))
                def local(*args):
                    if args[0] == "--send-id":
                        sent.append(args)
                        turn(f"r{len(sent)}a", "a")
                        turn(f"r{len(sent)}b", "b")
                    return None if args[0] == "correction" else view
                wire, b, root = self.linked(local)
                b.db.execute("INSERT INTO desktop_origins VALUES('room',?,?)", (root, bridge_module.signature(wire.get(root))))
                msg = wire.post("And now?")
                b.tick()
                self.assertEqual(len(sent), 1)
                jobs[1].update(state="done", answer="@B? Which port?")
                if case == "report":
                    # The question came from a report that is not shown here.
                    jobs[1]["answer"] = "Done"
                    turn("report", "a", "@B? Which port?", asked_by="a")
                jobs[2].update(state="done", answer="Fine")
                turn("asked", "b", question="Which port?", asked_by="a")
                jobs[-1]["state"] = "ready" if case in ("unstarted", "passed") else "reserved"
                reply = wire.reply
                def outage(target, body, key):
                    if key.endswith("-r1a-0"):
                        raise Blocked("Mattermost HTTP 502")
                    return reply(target, body, key)
                if case == "outage":
                    jobs[-1].update(state="done", answer="Port 8065")
                if case == "outage":
                    with patch.object(wire, "reply", side_effect=outage):
                        b.tick()
                    self.assertNotIn("Port 8065", str(wire.out))
                    b.db.execute("DELETE FROM outbox WHERE receipt IS NULL")
                b.tick()
                if case == "unstarted":
                    b.tick()
                if case == "edited":
                    wire.posts[msg]["edit_at"] = 1
                if case in ("passed", "late"):
                    # The next message goes ahead. Only a finished answer comes before it.
                    jobs[-1].update(state="done", **(dict(omission="passed") if case == "passed" else dict(answer="Port 8065")))
                    b.incoming(wire.get(wire.post("Next question")))
                    self.assertEqual(len(sent), 2 if case == "passed" else 1)
                    b.tick()
                    self.assertEqual(len(sent), 2)
                    self.assertEqual(json.loads(b.one("SELECT jobs FROM pending")), ["r2a", "r2b"])
                    self.assertEqual("Port 8065" in str(wire.out), case == "late")
                    continue
                if case == "command line":
                    # A round this bridge never sent, whatever its identifier says.
                    jobs[-1].update(state="done", omission="passed")
                    turn("cli", "a", "@B? Which host?")
                    turn("other", "b", "Host x", question="Which host?", asked_by="a")
                else:
                    jobs[-1].update(state="done", answer="@A? Why?")
                    turn("back", "a", "Because", question="Why?", asked_by="b")
                for _ in range(3):
                    b.tick()
                text = str(wire.out)
                self.assertNotIn("Host x", text)
                shown = case in ("channel", "outage", "unstarted")
                self.assertEqual([text.count(part) for part in ("**A fragt B**", "**B fragt A**", "Because")], [shown]*3)
                if shown:
                    self.assertLess(text.index("Which port?"), text.index("**A fragt B**"))
                    self.assertLess(text.index("**A fragt B**"), text.index("**B fragt A**"))
                    self.assertEqual({target for target, body in wire.out if "fragt" in body}, {msg})
                self.assertFalse(b.one("SELECT 1 FROM pending"))

    def test_reply_waits_for_its_question_from_the_terminal(self):
        jobs = [dict(job="first", seat="a", state="done", answer="@B? Which port?", question="Start", delivery_status="queued"),
                dict(job="asked", seat="b", asked_by="a", state="done", answer="Port 8065", question="Which port?",
                     delivery_status="queued")]
        receipts = []
        def call(*args):
            if args[0] == "chat-queue":
                return [dict(room="room", job=j["job"]) for j in jobs if j["delivery_status"] == "queued"]
            if args[0] == "chat-receipt":
                receipts.append(args[2:])
                next(j for j in jobs if j["job"] == args[2])["delivery_status"] = args[3]
            return dict(id="room", jobs=jobs, phase="open", mattermost=b.scope)
        wire = Wire()
        b = Bridge(wire, {}, ":memory:", call)
        self.addCleanup(b.db.close)
        root = wire.post("Room")
        stamp = bridge_module.signature(wire.get(root))
        b.bind(root, "room", stamp, False)
        b.db.execute("INSERT INTO desktop_origins VALUES(?,?,?)", ("room", root, stamp))
        check, failed = wire.check_reply, []
        def outage(target):
            if not failed:
                failed.append(target)
                raise Blocked("Mattermost HTTP 502")
            return check(target)
        with patch.object(wire, "check_reply", side_effect=outage):
            b.publish_desktop()
            self.assertFalse(receipts)
            b.publish_desktop()
        self.assertEqual(receipts, [("first", "sent"), ("asked", "sent")])

    def test_running_additions(self):
        wire = Wire()
        jobs = [dict(job=s,seat=s,state="reserved",native=dict(state="started"),additions=[]) for s in "ab"]
        view = dict(id="room",jobs=jobs,phase="open")
        sends = []
        def call(*args):
            if args[0] == "--send-id" and args[2] == "add":
                sends.append(args)
                if args[-1] == "unclear":
                    raise Blocked()
                if args[-1] == "paused":
                    error = Blocked()
                    error.detail = "This room is paused. Resume it before adding text."
                    raise error
                added = []
                for job in jobs:
                    if "--seat" in args and job["seat"] != args[args.index("--seat")+1]:
                        continue
                    seq = 2*len(sends)+len(added)
                    added.append(seq)
                    job["additions"].append(dict(seq=seq,state="waiting",text=args[-1]))
                return dict(view,added=added)
            return view
        b = Bridge(wire,dict(desktop=False),":memory:",call)
        self.addCleanup(b.db.close)
        root = wire.post("!glad chat Thema")
        b.tick()
        for change in (dict(user_id="other"),dict(edit_at=now()),dict(props=dict(from_webhook=True))):
            wire.posts[wire.post("!glad add Text",root)].update(change)
        wire.post("!glad add Text")
        wire.post("!glad add B",root)
        b.tick()
        self.assertFalse(sends)
        msg = wire.post("!glad add B Ergänze das",root)
        b.tick()
        self.assertEqual(sends,[("--send-id","mm-"+msg,"add","room","--after","b","--seat","b","--","Ergänze das")])
        self.assertIn("wartet auf Bestätigung",wire.out[-1][1])
        jobs[1]["additions"][0]["state"] = "taken in"
        wire.post("!glad add Für beide",root)
        b.tick()
        self.assertNotIn("--seat",sends[-1])
        self.assertIn("aufgenommen",wire.updates[-1][0])
        self.assertIn("aufgenommen",wire.out[wire.positions["notice-"+msg]][1])
        jobs[0]["additions"][0]["state"] = "too late"
        b.tick()
        self.assertIn("zu spät · Für beide",wire.updates[-1][0])
        self.assertIn("!glad next",wire.updates[-1][0])
        wire.post("!glad add paused",root)
        b.tick()
        self.assertIn("!glad resume",wire.out[-1][1])
        wire.post("!glad add unclear",root)
        b.tick()
        self.assertIn("unbestätigt",wire.out[-1][1])
        b.db.execute("UPDATE cursor SET ts=0")
        b.tick()
        self.assertEqual(len(sends),4)

    def test_blind_progress(self):
        wire = Wire()
        jobs = [dict(job=s, seat=s, state="reserved", native=dict(state="started")) for s in "ab"]
        view = dict(id="room", jobs=jobs, phase="blind", deadline=now()//1000+120)
        b = Bridge(wire, {"desktop":False,"profiles":["a","b"]}, ":memory:", lambda *args: None if args[0]=="correction" else view)
        self.addCleanup(b.db.close)
        root = wire.post("!glad review together")
        b.tick()
        self.assertEqual(wire.updates[-1][1], {"a", "b"})
        jobs[0]["progress"] = dict(steps=3)
        jobs[1]["progress"] = dict(steps=2, last="rg `x`", partial="Hidden")
        b.tick()
        self.assertIn("arbeitet … · Schritt 3\n", wire.updates[-1][0])
        self.assertIn("Schritt 2", wire.updates[-1][0])
        self.assertNotIn("rg",wire.updates[-1][0])
        # A status answer stays in the thread, so the command of the moment is not in it.
        posts = len(wire.out)
        b.checkpoint = lambda data: ""
        wire.post("!glad status", root)
        b.tick()
        self.assertIn("arbeitet …", wire.out[-1][1])
        self.assertNotIn("rg", wire.out[-1][1])
        del wire.out[posts:]
        jobs[1].update(state="done", omission="passed")
        b.tick()
        self.assertIn("Keine Antwort", wire.updates[-1][0])
        del jobs[1]["omission"]
        jobs[1].update(state="done", answer="Hidden")
        b.tick()
        self.assertEqual(wire.updates[-1][1], {"a"})
        self.assertEqual(len(wire.out), 1)
        self.assertNotIn("Hidden", wire.out[0][1])
        wire.post("!glad stop", root)
        b.tick()
        self.assertEqual(wire.updates[-1][1], set())
        self.assertFalse(b.one("SELECT count(*) FROM pending"))

    def test_closing_and_answers(self):
        wire = Wire()
        starts = []
        view = dict(id="room", jobs=[], phase="open", deadline=now()//1000+120)
        def local(*args):
            if args[0] == "--send-id":
                starts.append(args[-1])
                view["jobs"].extend(dict(job=str(len(view["jobs"])),seat=s,state="reserved") for s in "ab")
            if args[0] == "correction":
                return None
            return view
        b = Bridge(wire, dict(desktop=False,conversation=True), ":memory:", local)
        self.addCleanup(b.db.close)
        time.sleep(.005)
        def post(text, root=""):
            key = wire.post(text, root)
            b.tick()
            return key
        post("Danke dir!")
        self.assertFalse(starts or wire.out)
        root = post("!glad chat Frage")
        def finish():
            for j in view["jobs"]:
                j.update(state="done",answer="Fertig.")
            b.tick()
        finish()
        reactions = []
        with patch.object(wire, "acknowledge", create=True, side_effect=Blocked("No reactions")):
            before = len(wire.out)
            post("Danke!",root)
            self.assertEqual(len(wire.out),before)
        wire.acknowledge = reactions.append
        thanks = post("👍",root)
        b.tick()
        self.assertEqual(reactions,[thanks])
        self.assertEqual(starts,["Frage"])
        view["jobs"][0]["native"]=dict(context=dict(percent=62,window=258000),compacted=True)
        b.checkpoint=lambda data:""
        post("!glad status",root)
        self.assertIn("A · Kontext 62 % von 258000 · Sitzung komprimiert",wire.out[-1][1])
        self.assertIn("B · Kontext –",wire.out[-1][1])
        for text,waiting in [("Danke, und was ist mit X?",False),("!glad next Danke",False),("passt",True)]:
            view["awaiting_answer"] = waiting
            post(text,root)
            self.assertEqual(starts[-1],text.removeprefix("!glad next "))
            finish()
        self.assertEqual(reactions,[thanks])
        view["awaiting_answer"] = False
        b.db.execute("INSERT INTO work_threads VALUES(?,?,'t')",(b.one("SELECT room FROM active_threads WHERE root=?",root),root))
        engine = b.call
        b.call = lambda *args: {"state":"complete"} if args[0]=="work" else engine(*args)
        post("passt",root)
        self.assertIn("nichts freigegeben oder abgenommen",wire.out[-1][1])
        self.assertIn("!glad work accept",wire.out[-1][1])
        self.assertEqual(reactions,[thanks])
        post("passt")
        self.assertIn("nichts freigegeben oder abgenommen",wire.out[-1][1])
        self.assertIn(wire.permalink(root),wire.out[-1][1])
        self.assertEqual(reactions,[thanks])

    def test_conversation(self):
        wire = Wire()
        calls = []
        views = {}

        def call(*args):
            if args[0] == "show":
                return views[args[1]]
            if args[0] in ("stop", "pause"):
                views[args[1]]["paused"] = True
                return
            room = args[args.index("discuss")+1] if "discuss" in args else args[1]
            calls.append((room, args[-1]))
            view = views.setdefault(room, dict(id=room, phase="open", remaining=12,
                                               jobs=[], deadline=now()//1000+120))
            for seat in "ab":
                view["jobs"].append(dict(job=str(len(view["jobs"])), seat=seat, state="reserved"))
            return view

        def finish(room):
            for job in views[room]["jobs"]:
                job.update(state="done", answer="reply")
            b.tick()

        cfg = {"desktop":False,"profiles":["a","b"]}
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/"state"
            b = Bridge(wire, cfg, path, call)
            first = wire.post("!glad chat original")
            b.tick()
            room = calls[0][0]
            finish(room)
            b.db.close()
            wire.post("earlier text")
            cfg["conversation"] = True
            with patch("bridge.now", return_value=now()+1):
                b = Bridge(wire, cfg, path, call)
                b.tick()
            self.assertEqual(len(calls), 1)
            time.sleep(.005)
            alias = wire.post("follow up")
            b.tick()
            self.assertEqual(calls[-1], (room, "follow up"))
            reactions = []
            wire.acknowledge = reactions.append
            thanks = wire.post("Super, danke! 👍", first)
            b.tick()
            self.assertEqual(reactions, [thanks])
            self.assertFalse(HELD[call])
            wire.post("queued", first)
            b.tick()
            self.assertIn("Rückfrage", wire.out[-1][1])
            b.db.close()
            b = Bridge(wire, cfg, path, call)
            with patch("bridge.now", return_value=now()+180000):
                finish(room)
            self.assertEqual(calls[-1], (room, "queued"))
            finish(room)
            wire.post("!glad chat different")
            b.tick()
            other = calls[-1][0]
            self.assertNotEqual(room, other)
            finish(other)
            wire.post("older topic", alias)
            wire.post("current topic")
            b.tick()
            self.assertEqual(calls[-2:], [(room, "older topic"), (other, "current topic")])
            edit = wire.post("change me", alias)
            wire.post("cancel me")
            b.tick()
            wire.posts[edit]["edit_at"] = now()
            wire.post("!glad stop")
            b.tick()
            finish(room)
            self.assertEqual(len(calls), 6)
            self.assertFalse(HELD[call])
            self.assertFalse(b.one("SELECT count(*) FROM pending"))
            b.db.close()

    def test_deleted_room(self):
        # A reply in the thread of a deleted room neither revives it nor lands in another room.
        wire = Wire()
        calls = []
        views = {}
        gone = set()

        def call(*args):
            room = args[args.index("discuss")+1] if "discuss" in args else args[1]
            if room in gone:
                error = Blocked("Check local engine and turn state")
                error.detail = "This room was deleted."
                raise error
            if args[0] == "show":
                return views[room]
            calls.append((room, args[-1]))
            view = views.setdefault(room, dict(id=room, phase="open", remaining=12,
                                               jobs=[], deadline=now()//1000+120))
            for seat in "ab":
                view["jobs"].append(dict(job=str(len(view["jobs"])), seat=seat, state="reserved"))
            return view

        def finish(room):
            for job in views[room]["jobs"]:
                job.update(state="done", answer="reply")
            b.tick()

        cfg = {"desktop":False,"profiles":["a","b"],"conversation":True}
        with tempfile.TemporaryDirectory() as tmp:
            b = Bridge(wire, cfg, Path(tmp)/"state", call)
            first = wire.post("!glad chat original")
            b.tick()
            room = calls[0][0]
            finish(room)
            wire.post("!glad chat different")
            b.tick()
            other = calls[-1][0]
            finish(other)
            gone.add(room)
            wire.post("late reply", first)
            b.tick()
            self.assertEqual(len(calls), 2)
            self.assertIn("gelöscht", wire.out[-1][1])
            wire.post("current topic")
            b.tick()
            self.assertEqual(calls[-1], (other, "current topic"))
            wire.post("again late", first)
            b.tick()
            self.assertEqual(len(calls), 3)
            b.db.close()

    def test_desktop_skips_deleted_room(self):
        wire = Wire()
        config = dict(desktop=False, profiles=["a","b"])
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/"state"
            b = Bridge(wire, config, path)
            for name in ("gone", "current"):
                root = wire.post(name)
                b.bind(root, name, bridge_module.signature(wire.get(root)), False)
            b.db.close()
            def local(*args):
                if args == ("show", "gone"):
                    error = Blocked()
                    error.detail = "This room was deleted."
                    raise error
                return dict(mattermost=b.scope)
            b = Bridge(wire, dict(config, desktop=True), path, local)
            self.assertEqual(b.db.execute("SELECT room FROM desktop_origins").fetchall(), [("current",)])
            b.db.close()

    def test_conversation_intake(self):
        wire = Wire()
        cfg = {"profiles":["a","b"], "conversation":"false"}
        self.assertRaises(Blocked, Bridge, wire, cfg, ":memory:")
        cfg["conversation"] = True
        b = Bridge(wire, cfg, ":memory:", lambda *args: self.fail("unexpected call"))
        self.addCleanup(b.db.close)
        b.since = 0
        for changes in (dict(user_id="b"*26), dict(edit_at=now()), dict(channel_id="d"*26),
                        dict(props={"from_webhook":True}), dict(delete_at=now()), dict(type="join")):
            key = wire.post("ignored")
            wire.posts[key].update(changes)
        wire.post("!gladd typo")
        wire.post("/other")
        b.tick()
        self.assertEqual(wire.out, [])

    def test_checkout_change_names_file(self):
        problem=dict(kind="changed",file="docs/file.txt",host="host",directory="/tmp/work")
        with tempfile.TemporaryDirectory() as tmp:
            b=Mock(state_file=Path(tmp)/"state")
            sources=bridge_module.sources
            (sources.jobs_dir(b)/"job.json").write_text(json.dumps(dict(v=1,workspace_problem=problem)))
            for text in (PreparationFailed(problem).describe(), sources.result(b,"job")[1]):
                self.assertIn("docs/file.txt",text)
                self.assertIn(".gitattributes",text)
                self.assertIn("weicht",text)

    @unittest.skipUnless(os.name=="posix", "uses executable Git fixture")
    def test_workspace_retry(self):
        # A synthetic size larger than half the free space, without filling a disk.
        import shlex
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            repo, work = root/"repo", root/"work"
            repo.mkdir()
            work.mkdir()
            (work/"existing").write_text("keep")
            git = shutil.which("git")

            def commit(content):
                (repo/"sample").write_text(content)
                sp.run([git,"add","sample"],cwd=repo,check=True)
                sp.run([git,"-c","user.name=Tester","-c","user.email=test@example.invalid",
                        "-c","commit.gpgSign=false","commit","-qm","fixture"],cwd=repo,check=True)
                return sp.check_output([git,"rev-parse","HEAD"],cwd=repo,text=True).strip()

            sp.run([git,"init","-q"],cwd=repo,check=True)
            revision = commit("review this")
            new = commit("later change")
            for name in ("claude","codex"):
                script = root/name
                shutil.copyfile(Path(__file__).resolve().parents[2]/"tests/fixtures/harness.py", script)
                script.chmod(0o700)
            stub = root/"git"
            stub.write_text("""#!/bin/sh
dir=$(dirname "$0")
mode=$(cat "$dir/mode")
case " $* " in
 *" count-objects "*)
    if [ "$mode" = unknown ]; then exit 1; fi
    if [ "$mode" = low ]; then
        echo "size: $(cat "$dir/size")"
        echo "size-pack: 0"
        exit 0
    fi;;
 *" checkout --detach "*)
    echo checkout >> "$dir/clones"
    if [ "$mode" = quota ] && [ "$(wc -l < "$dir/clones")" -eq 2 ]; then
        echo 'private-origin: Disk quota exceeded' >&2
        exit 1
    fi;;
esac
exec """ + shlex.quote(git) + ' "$@"\n')
            stub.chmod(0o700)
            mode=root/"mode"
            mode.write_text("low")
            (root/"size").write_text(str(shutil.disk_usage(work).free//2048))
            config = {"profiles":["claude:fixture:low","codex:fixture:low"],
                      "projects":{"sample":{"path":str(repo),"revision":revision}}}
            wire = Wire()
            db=root/"state"
            b=Bridge(wire,config,db)
            with patch.dict(os.environ, GLADSHEIM_HOME=str(root/"home"),GLADSHEIM_WORK=str(work),
                            CODEX_HOME=login(root),CALL_LOG=str(root/"calls"),PATH=tmp+os.pathsep+os.environ["PATH"]):
                with sp.Popen([os.environ.get("GLADSHEIM_BIN","gladsheim"),"engine","--enable-native"], cwd=tmp) as proc:
                    try:
                        for _ in range(100):
                            try:
                                engine("list")
                                break
                            except Blocked:
                                time.sleep(.05)
                        if os.getuid():
                            work.chmod(0o500)
                            try:
                                self.assertFalse(engine("doctor")["work_directory"])
                                with self.assertRaises(PreparationFailed) as err:
                                    engine("new","test","--repo",str(repo))
                                self.assertIn(str(work),err.exception.describe())
                            finally:
                                work.chmod(0o700)
                        self.assertTrue(engine("doctor")["work_directory"])
                        topic=wire.post("!glad project sample Review original")
                        b.tick()
                        self.assertIn("MiB frei",wire.out[-1][1])
                        self.assertIn("2 Kopien",wire.out[-1][1])
                        self.assertIn("!glad retry",wire.out[-1][1])
                        self.assertIn(os.uname().nodename,wire.out[-1][1])
                        self.assertFalse((root/"clones").exists())
                        b.db.close()
                        b=Bridge(wire,config,db)
                        config["projects"]["sample"]["revision"]=new
                        wire.post("!glad retry",topic)
                        b.tick()
                        self.assertIn("geändert",wire.out[-1][1])
                        config["projects"]["sample"]["revision"]=revision
                        mode.write_text("unknown")
                        wire.post("!glad retry",topic)
                        b.tick()
                        self.assertIn("unbekannt",wire.out[-1][1])
                        mode.write_text("quota")
                        wire.post("!glad retry",topic)
                        b.tick()
                        self.assertIn("Kopie 2 von 2",wire.out[-1][1])
                        self.assertNotIn("private-origin",wire.out[-1][1])
                        self.assertEqual(list(work.iterdir()),[work/"existing"])
                        self.assertEqual(engine("list"),[])
                        self.assertFalse((root/"calls").exists())
                        mode.write_text("ok")
                        wire.post("!glad retry",topic)
                        b.tick()
                        for _ in range(140):
                            b.tick()
                            if not b.one("SELECT count(*) FROM pending"):
                                break
                            time.sleep(.1)
                        self.assertIn("!glad reveal",wire.out[-1][1])
                        view=engine("show",b.one("SELECT room FROM rooms WHERE root=?",topic))
                        self.assertEqual(view["revision"],revision)
                        self.assertEqual(view["question"],"Review original")
                        self.assertEqual(len(view["jobs"]),2)
                        self.assertEqual((work/"existing").read_text(),"keep")
                        self.assertEqual(len(engine("list")),1)
                        local_source=wire.post("!glad source sample Local review")
                        b.tick()
                        self.assertIn(revision,wire.out[-1][1])
                        wire.post("!glad cancel",local_source)
                        b.tick()
                        self.assertIn("verworfen",wire.out[-1][1])
                        preview=wire.post("!glad link https://github.com/example/private Local review")
                        # The link is looked up in the background.
                        for _ in range(140):
                            b.tick()
                            if "example/private" in wire.out[-1][1]:
                                break
                            time.sleep(.1)
                        # The missing source is named; the question stays in the thread.
                        self.assertIn("example/private",wire.out[-1][1])
                        self.assertIn("bleibt hier",wire.out[-1][1])
                        b.db.close()
                        config["projects"]["sample"]["github_pinned"]="example/private"
                        b=Bridge(wire,config,db)
                        before=(root/"calls").read_bytes()
                        wire.post("!glad refresh",preview)
                        b.tick()
                        self.assertEqual(before,(root/"calls").read_bytes())
                        self.assertEqual(len(list(work.iterdir())),3)
                        self.assertIn(revision,wire.out[-1][1])
                        self.assertEqual(len(engine("list")),1)
                        wire.post(approve(wire.out[-1][1]),preview)
                        b.tick()
                        for _ in range(140):
                            b.tick()
                            if not b.one("SELECT count(*) FROM pending"):
                                break
                            time.sleep(.1)
                        self.assertIn("!glad reveal",wire.out[-1][1])
                        second=engine("show",b.one("SELECT room FROM rooms WHERE root=?",preview))
                        self.assertEqual(second["revision"],revision)
                        self.assertEqual(second["question"],"Local review")
                        def reply(text):
                            wire.post(text,preview)
                            b.tick()
                            return wire.out[-1][1]
                        reply("!glad reveal")
                        reply("!glad decide Add help | installer test | none | Help works | Installer only")
                        b.conversation=True
                        b.since=0
                        order=reply("Hey Codex, implementiere die Hilfe und Claude reviewt dann.")
                        self.assertIn("codex:fixture:low",order)
                        self.assertIn("claude:fixture:low",order)
                        self.assertIn("Add help",order)
                        self.assertIn("Help works",order)
                        self.assertIn("Installer only",order)
                        self.assertIn("Nur Probelauf",order)
                        self.assertIn("nur diesen Probelauf",order)
                        self.assertIn("✅",order)
                        body=reply("!glad adjust criteria help visible")
                        self.assertIn("✅",body)
                        card=b.one("SELECT card FROM work_cards")
                        status=engine("work",second["id"],"set","fixes","0")
                        wire.votes[card]=now()
                        b.tick()
                        self.assertIn("nicht bestätigt",wire.out[-1][1])
                        self.assertEqual(engine("work",second["id"],"status")["state"],"draft")
                        self.assertIn("Korrekturen (fixes) 0",reply("!glad work"))
                        wire.votes[b.one("SELECT card FROM work_cards")]=now()
                        b.tick()
                        b.tick()
                        self.assertEqual(engine("work",second["id"],"status")["state"],"rehearsed")
                        self.assertIn("Probelauf abgeschlossen",wire.out[-1][1])
                        result=reply("!glad work")
                        self.assertIn("Keine Modellaufrufe",result)
                        self.assertNotIn("!glad work pause",result)
                        self.assertEqual(len(list(work.iterdir())),5)  # Existing file plus four workspaces.

                    finally:
                        b.db.close()
                        proc.terminate()

    def test_pair(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in ("claude", "codex"):
                script = root/name
                shutil.copyfile(Path(__file__).resolve().parents[2]/"tests/fixtures/harness.py", script)
                script.chmod(0o700)
            with patch.dict(os.environ, GLADSHEIM_HOME=str(root/"home"), GLADSHEIM_WORK=tmp,
                            CODEX_HOME=login(root),CALL_LOG=str(root/"calls"), PATH=tmp+os.pathsep+os.environ["PATH"]):
                with sp.Popen([os.environ.get("GLADSHEIM_BIN","gladsheim"),"engine","--enable-native"], cwd=tmp) as proc:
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
        wire = Wire()
        config = {"profiles":["claude:fixture:low","codex:fixture:low"]}
        b = Bridge(wire, config, db)

        def finish():
            for _ in range(140):
                b.tick()
                if not b.one("SELECT count(*) FROM pending"):
                    return
                time.sleep(.1)
            self.fail("Round stalled")

        wire.post("@gladsheim hello")
        foreign = wire.post("!glad chat do not run")
        wire.posts[foreign]["user_id"] = "u"*26
        review = wire.post("!glad review first")
        chat = wire.post("!glad chat second")
        finish()
        self.assertEqual(len(engine("list")),2)
        self.assertEqual({r["question"] for r in engine("list")}, {"first", "second"})
        self.assertFalse(any("Claude fixture" in t or "Codex fixture" in t for r,t in wire.out if r == review))
        self.assertTrue(any("!glad reveal" in t for r,t in wire.out if r == review))
        self.assertTrue(any("Claude fixture" in t for r,t in wire.out if r == chat))
        wire.post("!glad tally 30")
        finish()
        report=wire.out[-1][1]
        self.assertIn("Beiträge je Profil",report)
        self.assertIn("|40|16|8|0,2500|",report)
        self.assertIn("|160|60|40|–|",report)
        self.assertNotIn("Claude fixture",report)
        b.db.close()
        b = Bridge(wire, config, db)
        before = len(wire.out)
        finish()
        self.assertEqual(before,len(wire.out))
        wire.post("!glad pause",review)
        finish()
        wire.post("!glad status",review)
        finish()
        self.assertIn("pausiert",wire.out[-1][1])
        wire.post("!glad reveal",review)
        finish()
        self.assertIn("Pausiert",wire.out[-1][1])
        wire.post("!glad resume",review)
        finish()
        wire.post("!glad reveal",chat)
        finish()
        self.assertFalse(any("Claude fixture" in t for _,t in wire.out[before:]))
        self.assertEqual(engine("show", b.one("SELECT room FROM rooms WHERE root=?", review))["phase"], "blind")
        wire.post("!glad reveal",review)
        finish()
        self.assertTrue(any("Claude fixture" in t for r,t in wire.out if r == review))
        wire.post("!glad next test-round",review)
        finish()
        self.assertTrue(any("checked" in t for r,t in wire.out if r == review))
        wire.post("!glad a mention-test-A",chat)
        finish()
        wire.post("!glad b mention-test-B",chat)
        finish()
        self.assertTrue(any("saw the bicycle" in t for r,t in wire.out if r == chat))
        wire.post("!glad d20 Another",chat)
        finish()
        # The switch: set once, it orders every later group question and shows in status.
        wire.post("!glad order reihum",chat)
        finish()
        self.assertIn("Reihenfolge · Reihum",wire.out[-1][1])
        room=b.one("SELECT room FROM rooms WHERE root=?", chat)
        self.assertEqual(engine("show",room)["order"],"round-robin")
        # Without sbx on the host the room keeps its setting.
        wire.post("!glad vm on",chat)
        finish()
        self.assertIn("Nichts geändert",wire.out[-1][1])
        wire.post("!glad vm",chat)
        finish()
        self.assertIn("arbeiten ohne VM",wire.out[-1][1])
        wire.post("!glad next in turn",chat)
        finish()
        self.assertTrue(engine("show",room)["jobs"][-1]["discussion"]["summary"].startswith("Round robin"))
        wire.post("!glad status",chat)
        finish()
        self.assertIn("Nächste Gruppenfrage · Reihum",wire.out[-1][1])
        wire.post("!glad order together",chat)
        finish()
        self.assertIn("Reihenfolge · Gleichzeitig",wire.out[-1][1])
        wire.post("!glad order rr",chat)
        finish()
        self.assertIn("Reihenfolge · Reihum",wire.out[-1][1])
        wire.post("!glad order quer",chat)
        finish()
        self.assertIn("!glad order reihum",wire.out[-1][1])
        self.assertEqual(len(engine("list")),2)
        wire.post("!glad stop",chat)
        finish()
        wire.allowed = False
        wire.post("!glad chat forbidden")
        b.tick()
        # Within two minutes it would still be sent, see test_retry_before_start.
        b.db.execute("UPDATE received SET created=created-180000")
        wire.allowed = True
        b.tick()
        self.assertEqual(len(engine("list")),2)
        wire.posts[review]["message"] = "!glad review changed"
        wire.post("!glad next stale",review)
        b.tick()
        self.assertEqual(len(engine("show", b.one("SELECT room FROM rooms WHERE root=?", review))["jobs"]),4)
        wire.post("!glad help")
        b.tick()
        self.assertIn("Gladsheim",wire.out[-1][1])
        self.assertEqual(len(engine("list")),2)
        # A change keeps this thread. Only the approved group sees the published history.
        wire.posts[review]["message"] = "!glad review first"
        source = b.one("SELECT room FROM rooms WHERE root=?", review)
        engine("save-lineup", source, "Team")
        wire.post("!glad wechsel Team", review)
        finish()
        preview = wire.out[-1][1]
        self.assertIn("Claude fixture", preview)
        confirm = re.search(r"!glad wechsel Team jetzt [a-f0-9]{10}", preview)[0]
        self.assertEqual(len(engine("list")),2)
        wire.post(confirm[:-1]+"xx", review)
        finish()
        self.assertEqual(len(engine("list")),2)
        wire.post(confirm, review)
        finish()
        changed = b.one("SELECT room FROM active_threads WHERE root=?", review)
        self.assertNotEqual(source, changed)
        self.assertEqual(engine("show",changed)["launch"]["source"], "Team")
        self.assertIn("Published conversation", str(engine("show",changed)["setup"]))
        wire.post(confirm, review)
        finish()
        self.assertEqual(len(engine("list")),3)
        b.db.close()


    def test_accepted_work_becomes_a_branch(self):
        """The thread only shows the core's preview and passes ✅ on. Nothing is decided here."""
        import assignment, sources
        wire=Wire()
        state=dict(state="accepted",plan=dict(ticket="t1"),summary="done")
        # Wording a channel would otherwise render or notify on: it must arrive as written.
        text="Branch accepted-0123abcd in app @here\n1. Run `git merge --no-ff accepted-0123abcd` **now**, mail a@b.c\nNo file changes."
        preview=dict(source="app",branch="accepted-0123abcd",approval="c0de",summary=text)
        plan=dict(summary="Prepared for a person.\n# Publish the branch\ngit push origin topic --title 'For @channel: *fix* `x`'")
        asked=[]
        def call(*args,**options):
            asked.append(args)
            if args[0]=="work":
                return dict(state,stamp="s",missing=["criteria"])
            if args[:2]==("source","list"):
                return dict(sources=[])
            if args[:2]==("source","switch"):
                return dict(preview=dict(summary=preview["summary"],approval="c0de"),switch=True)
            if args[:2]==("adopt","handover"):
                return dict(handover=plan)
            if "--source" in args and args[args.index("--source")+1]=="gone":
                error=Blocked("Check local engine and turn state")
                error.detail="No registered checkout is named gone"
                raise error
            return dict(preview=preview,adopt=True)
        b=Bridge(wire,dict(desktop=False,profiles=["claude:fixture:low","codex:fixture:low"]),":memory:",call)
        self.addCleanup(b.db.close)
        root=wire.post("thread")
        b.db.execute("INSERT INTO work_threads VALUES('room',?,'t1')",(root,))
        said=[]
        def send(text):
            post=wire.posts[wire.post("!glad work "+text,root)]
            assignment.request(b,"room",root,post,"work",text,lambda p:"sig",said.append)
            return post["id"]
        # The owner's commit message goes along unchanged and is part of the approval.
        note="fix: `x` | keep @all\n\n--approve is no option here"
        card="adopt-"+send("adopt app topic | "+note)
        self.assertEqual(asked[-1],("adopt","branch","room","--ticket","t1","--source","app","--branch","topic",
                                    "--message="+note))
        self.assertIn("`!glad work adopt app accepted-0123abcd | Nachricht`",wire.cards[card]["message"])
        self.assertIn("`--author`",wire.cards[card]["message"])
        started=[]
        def react(card):
            wire.votes[card]=now()
            with patch.object(sources,"start",lambda bridge,key,thread,args:started.append(args)):
                sources.reactions(b)
        react(card)
        self.assertEqual(started.pop(),["adopt","branch","room","--ticket","t1","--source","app",
                                        "--branch","accepted-0123abcd","--message="+note,"--approve","c0de"])
        # Nothing to remember: the core offers checkout and branch name.
        card="adopt-"+send("adopt")
        self.assertEqual(asked[-1],("adopt","branch","room","--ticket","t1"))
        self.assertIn("\n```\n"+text+"\n```\n",wire.cards[card]["message"])
        self.assertIn("Kein Push, kein Merge",wire.cards[card]["message"])
        self.assertEqual(started,[])
        react(card)
        self.assertEqual(started,[["adopt","branch","room","--ticket","t1","--source","app",
                                   "--branch","accepted-0123abcd","--approve","c0de"]])
        self.assertIn("Übernahme läuft",wire.out[-1][1])
        react(card)
        self.assertEqual(len(started),1)
        # An edited card starts nothing.
        card="adopt-"+send("adopt app topic")
        self.assertEqual(asked[-1][-4:],("--source","app","--branch","topic"))
        wire.cards[card]["edit_at"]=now()
        react(card)
        self.assertEqual(len(started),1)
        self.assertIn("Nichts geändert",wire.out[-1][1])
        # A newer preview in the thread withdraws the older one.
        old,new="adopt-"+send("adopt"),"adopt-"+send("adopt")
        react(old)
        self.assertEqual(len(started),1)
        self.assertIn("durch eine neuere ersetzt",wire.out[-1][1])
        react(new)
        self.assertEqual(len(started),2)
        # The core names the cause; the thread shows it and how to ask.
        send("adopt gone")
        self.assertIn("\n```\nNo registered checkout is named gone\n```\n",said[-1])
        self.assertIn("!glad work adopt [QUELLE [BRANCH]]",said[-1])
        send("handover")
        self.assertIn("\n```\n"+plan["summary"]+"\n```\n",said[-1])
        self.assertIn("Nichts wurde gesendet",said[-1])
        done=dict(message="Branch topic in app now names the accepted commit.",steps=["Review: `git log topic` @all"])
        adopted=["adopt","branch","room","--ticket","t1"]
        self.assertIn("\n```\n"+done["message"]+"\n"+done["steps"][0]+"\n```\n",sources.report(b,adopted,done,None))
        self.assertIn("Nicht ausgeführt: Work or target changed",
                      sources.report(b,adopted,None,"Work or target changed since the preview. Preview again"))

        # Nothing is shortened. What does not fit, or would leave its block, is not approvable
        # here: no card, no stored preview, and the command that shows all of it on the host.
        cards=lambda: (len(wire.cards),b.one("SELECT count(*) FROM source_previews"))
        before=cards()
        switched=[]
        for summary in ("Header\n"+"File with a human readable name\n"*123+"END OF SCOPE",
                        "Steps\n```\n@here\n```\nmore"):
            preview["summary"]=plan["summary"]=summary
            send("adopt")
            self.assertIn("nichts freigebbar",said[-1])
            self.assertIn("`gladsheim adopt branch room --source app --branch accepted-0123abcd`",said[-1])
            send("handover")
            self.assertIn("`gladsheim adopt handover room`",said[-1])
            sources.command(b,root,"switch app next",switched.append,lambda body: self.fail(body))
            self.assertIn("nichts freigebbar",switched[-1])
            self.assertIn("`gladsheim source switch app next`",switched[-1])
            late=sources.report(b,adopted,dict(message=summary,steps=[]),None)
            self.assertIn("`gladsheim work room status`",late)
            for shown in (said[-2],said[-1],switched[-1],late):
                self.assertNotIn("human readable",shown)
                self.assertNotIn("@here",shown)
        self.assertEqual(cards(),before)
        preview["summary"]=plan["summary"]=text
        posted=[]
        sources.command(b,root,"switch app next",self.fail,lambda body: posted.append(body) or "switch-card")
        self.assertIn("\n```\n"+text+"\n```\n",posted[0])

        # A mistyped or misplaced command is answered with the way and never becomes an assignment.
        def refused(words,*parts,thread=root,room="room"):
            count=len(asked)
            post=wire.posts[wire.post("!glad work "+words,thread)]
            assignment.request(b,room,thread,post,"work",words,lambda p:"sig",said.append)
            self.assertFalse([a for a in asked[count:] if a[0]!="work" or a[2]!="status"],words)
            for part in ("Kein Auftrag gestartet",*parts):
                self.assertIn(part,said[-1],words)
        refused("adopt --onto=main","gladsheim adopt branch room --onto BRANCH")
        refused("handover | text","gladsheim adopt handover room --remote NAME")
        refused("adpot app topic | Fix the parser for good","!glad work adopt [QUELLE [BRANCH]]")
        refused("handover origin","gladsheim adopt handover room --remote NAME")
        refused("adopt app topic extra","!glad work adopt [QUELLE [BRANCH]]")
        for typo in ("adpot","adopts app","Adopt --approve c0de","handovr","hanodver"):
            refused(typo,"!glad work adopt [QUELLE [BRANCH]]")
        refused("adopt","nur im Thread",room=None)
        refused("adopt","nur im Thread",thread="")
        other=wire.post("another thread")
        refused("handover","keine abgenommene Arbeit",thread=other)
        state["state"]="complete"
        refused("adopt","Erst nach der Abnahme","Stand: complete")
        refused("handover","Erst nach der Abnahme")
        state["state"]="none"
        state["plan"]=None
        refused("adopt","keine abgenommene Arbeit")
        # Ordinary assignment texts still reach the plan.
        state.update(state="accepted",plan=dict(ticket="t1"))
        send("adapt the new parser in every caller and review it")
        self.assertEqual(asked[-1][:3],("work","room","plan"))
        plain=wire.posts[wire.post("adopt the new parser, Codex, and Claude reviews",root)]
        assignment.request(b,"room",root,plain,"work",plain["message"],lambda p:"sig",said.append)
        self.assertEqual(asked[-1][:3],("work","room","plan"))

    def test_thread_card_creates_the_branch(self):
        """End to end with the real engine: accepted work, the card in its thread, ✅,
        and a branch in a local repository whose files and HEAD stay as they are."""
        import json
        from bridge import signature
        binary=os.environ.get("GLADSHEIM_BIN","gladsheim")
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            repo,work,home,scratch=(root/n for n in ("source","owned","home","scratch"))
            for folder in (repo,work,home,scratch):
                # The engine insists on a private home, whatever umask the test inherits.
                folder.mkdir(mode=0o700)
            def git(*args):
                return sp.run(["git","-c","user.name=T","-c","user.email=t@example.invalid","-c","commit.gpgSign=false",
                               *args],cwd=repo,text=True,capture_output=True).stdout.strip()
            git("init","-q")
            git("config","user.name","Olga")
            git("config","user.email","olga@example.org")
            (repo/"example").write_text("return 3")
            git("add","example")
            git("commit","-qm","seed")
            base=git("rev-parse","HEAD")
            (repo/"example").write_text("private change")
            for name in ("claude","codex"):
                shutil.copyfile(Path(__file__).resolve().parents[2]/"tests/fixtures/harness.py",root/name)
                (root/name).chmod(0o700)
            writer,reviewer="codex:fixture:low","claude:fixture:low"
            (home/"work-policy.json").write_text(json.dumps(dict(base=base,profiles=[writer,reviewer],
                                                                files=["example"],required_reviewer=reviewer)))
            env=dict(GLADSHEIM_HOME=str(home),GLADSHEIM_WORK=str(work),CODEX_HOME=login(root),CALL_LOG=str(root/"calls"),
                     TMPDIR=str(scratch),TMP=str(scratch),TEMP=str(scratch),PATH=tmp+os.pathsep+os.environ["PATH"])
            with patch.dict(os.environ,env),sp.Popen([binary,"engine","--enable-native"],cwd=repo) as proc:
                try:
                    def run(*args):
                        done=sp.run([binary,"--json",*args],cwd=repo,text=True,capture_output=True,timeout=20)
                        self.assertEqual(done.returncode,0,done.stderr)
                        return json.loads(done.stdout)["data"]
                    for _ in range(100):
                        try:
                            engine("list")
                            break
                        except Blocked:
                            time.sleep(.05)
                    view=run("new","Install help")
                    room=view["id"]
                    for job in view["jobs"]:
                        run("start",job["job"])
                        run("answer",job["job"],"evidence")
                    run("reveal",room)
                    run("decide",room,"Decision","proof")
                    run("work",room,"plan","Codex implement, Claude review")
                    for key,value in (("writer",writer),("reviewer",reviewer),("criteria","ok"),("budget","2"),("fixes","0")):
                        draft=run("work",room,"set",key,value)
                    run("work",room,"approve",draft["stamp"])
                    for _ in range(200):
                        status=run("work",room,"status")
                        if status["state"]!="running" and status["state"]!="queued":
                            break
                        time.sleep(.05)
                    self.assertEqual(status["state"],"complete",status["summary"])
                    revision=status["result"]["revision"]
                    run("source","local","proj",str(repo))
                    wire=Wire()
                    b=Bridge(wire,dict(desktop=False,profiles=[reviewer,writer]),root/"db")
                    self.addCleanup(b.db.close)
                    thread=wire.post("work thread")
                    b.db.execute("INSERT INTO rooms VALUES(?,?,?)",(thread,room,signature(wire.posts[thread])))
                    b.db.execute("INSERT INTO work_threads VALUES(?,?,?)",(room,thread,status["plan"]["ticket"]))
                    def send(text,root=thread):
                        key=wire.post(text,root)
                        b.tick()
                        return key,wire.out[-1][1]
                    def settle():
                        for _ in range(200):
                            b.tick()
                            if not b.one("SELECT count(*) FROM source_jobs WHERE NOT done"):
                                return wire.out[-1][1]
                            time.sleep(.05)
                        self.fail("adoption stalled")
                    branch="accepted-"+revision[:8]
                    made=lambda: git("rev-parse","--verify","-q","refs/heads/"+branch)
                    # Before acceptance there is no card, and no assignment starts from the words.
                    self.assertIn("Erst nach der Abnahme",send("!glad work adopt")[1])
                    self.assertEqual(run("work",room,"status")["state"],"complete")
                    msg,card=send("!glad work accept")
                    self.assertIn(revision,card)
                    self.assertIn("+new text",wire.out[-2][1])
                    path=Path(status["result"]["checkout"])/"example"
                    path.write_text("changed")
                    wire.votes["work-"+msg]=now()
                    b.tick()
                    self.assertIn("Arbeitskopie",wire.out[-1][1])
                    self.assertEqual(run("work",room,"status")["state"],"complete")
                    path.write_text("new text\n")
                    msg,card=send("!glad work accept")
                    wire.votes["work-"+msg]=now()
                    b.tick()
                    self.assertIn("!glad work adopt",wire.out[-1][1])
                    self.assertEqual(run("work",room,"history")[0]["accepted"],revision)
                    self.assertFalse(made())
                    summary=run("adopt","branch",room)["preview"]["summary"]
                    # The card carries the core's preview word for word.
                    msg,card=send("!glad work adopt")
                    self.assertIn("\n```\n"+summary+"\n```\n",card)
                    self.assertIn(revision,card)
                    # Expired: nothing happens.
                    b.db.execute("UPDATE source_previews SET created=0")
                    wire.votes["adopt-"+msg]=now()
                    b.tick()
                    self.assertIn("abgelaufen",wire.out[-1][1])
                    # The target moved after the preview: the core refuses the old approval.
                    msg,card=send("!glad work adopt")
                    git("commit","-q","--allow-empty","-m","moved on")
                    wire.votes["adopt-"+msg]=now()
                    self.assertIn("Work or target changed since the preview. Preview again",settle())
                    # A newer preview withdraws the older card.
                    old,_=send("!glad work adopt")
                    new,card=send("!glad work adopt | fix: `example` | keep\n\nAsked by @all")
                    self.assertIn("message   fix: `example` | keep\n          \n          Asked by @all\n",card)
                    self.assertIn("author    Olga <olga@example.org>",card)
                    self.assertIn("moved on",git("log","--format=%s","-1"))
                    wire.votes["adopt-"+old]=now()
                    b.tick()
                    self.assertIn("durch eine neuere ersetzt",wire.out[-1][1])
                    # Another thread cannot use this work, and nothing was created so far.
                    elsewhere=wire.post("another thread")
                    self.assertIn("nur im Thread",send("!glad work adopt",elsewhere)[1])
                    self.assertEqual(made(),"")
                    before=(git("rev-parse","HEAD"),git("status","--porcelain"),git("for-each-ref"))
                    wire.votes["adopt-"+new]=now()
                    done=settle()
                    self.assertIn("Übernommen",done)
                    commit=made()
                    self.assertIn("now names commit "+commit+" by Olga <olga@example.org>",done)
                    self.assertIn("reviewed commit "+revision,done)
                    self.assertEqual(git("show","-s","--format=%an <%ae>|%cn <%ce>|%P|%B",commit),
                                     "Olga <olga@example.org>|Olga <olga@example.org>|"+base+
                                     "|fix: `example` | keep\n\nAsked by @all")
                    # Same content as the reviewed commit in the private checkout.
                    trees=[sp.check_output(["git","rev-parse",sha+"^{tree}"],cwd=where)
                           for sha,where in ((commit,repo),(revision,status["result"]["checkout"]))]
                    self.assertEqual(*trees)
                    self.assertEqual((git("rev-parse","HEAD"),git("status","--porcelain")),before[:2])
                    self.assertEqual(set(git("for-each-ref").splitlines())-set(before[2].splitlines()),
                                     {commit+" commit\trefs/heads/"+branch})
                    self.assertEqual((repo/"example").read_text(),"private change")
                    # Used once.
                    count=len(wire.out)
                    b.tick()
                    self.assertEqual(len(wire.out),count)
                    plan=send("!glad work handover")[1]
                    self.assertIn("git rev-parse refs/heads/"+branch,plan)
                    self.assertIn("Nichts wurde gesendet",plan)
                    self.assertIn(branch,run("work",room,"status")["summary"])
                finally:
                    proc.terminate()

    def test_inventory_updates_catalog(self):
        wire = Wire()
        config = dict(desktop=True, profiles=["a","b"], url="https://chat.invalid", channel=wire.channel)
        with tempfile.TemporaryDirectory() as tmp:
            b = Bridge(wire, config, ":memory:", lambda *args: None)
            self.addCleanup(b.db.close)
            bridge_module.write_catalog(Path(tmp), b, config)
            source = dict(name="new", path=tmp, revision="a"*40, remote=None, pinned=None,
                          head="a"*40, branch="main", newer=False)
            with patch("sources.run", return_value=(dict(sources=[source]), None)):
                b.incoming(wire.get(wire.post("!glad repos")))
            self.assertIn("new", b.projects)
            self.assertTrue(b.current_catalog())

    def test_local_source_refused_before_lookup(self):
        import sources
        for path in ("/repo", "file:///repo", "../origin.git", "C:/repo"):
            with patch("sources.run") as run:
                sources.command(None, "root", "add local "+path, lambda message: None, None)
                run.assert_not_called()

    def test_saved_local_source_refused(self):
        import sources
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: None)
        self.addCleanup(b.db.close)
        root = wire.post("!glad repo add local file:///repo")
        post = wire.reply(root, "Vorschau", "card")
        sources.remember(b, post, root, ["add", "local", "file:///repo", "--approve", "code"])
        wire.votes[post] = now()
        with patch("sources.start") as start:
            sources.reactions(b)
            start.assert_not_called()
        self.assertIn("HTTPS- oder SSH-Adressen", wire.out[-1][1])

    def test_download_timeout_while_readers_changed(self):
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args: None)
        self.addCleanup(b.db.close)
        b.db.execute("INSERT INTO source_jobs VALUES(?,?,?,?,0,0,'token','source')",
                     ("job", "root", '["add","x"]', 42))
        wire.members = lambda: {"x"*26}
        with patch("sources.running", return_value=True), patch("sources.stop", return_value=True) as stop:
            b.tick()
            stop.assert_called_once_with(b, "job", 42, "token")
        self.assertFalse(wire.out)
        self.assertEqual(b.one("SELECT done FROM source_jobs"), 0)

    def test_a_timeout_keeps_its_cause_until_the_readers_are_known(self):
        import sources
        wire = Wire()
        b = Bridge(wire, dict(desktop=False), ":memory:", lambda *args, **options: dict(sources=[]))
        self.addCleanup(b.db.close)
        root = wire.post("!glad repo update app")
        b.db.execute("INSERT INTO source_jobs VALUES('job',?,?,42,0,0,'token','source')", (root, '["update","app"]'))
        with patch("sources.running", return_value=True), patch("sources.stop", return_value=True), \
                patch.object(wire, "check", side_effect=Blocked("Readers changed")):
            sources.poll(b)
        self.assertFalse(wire.out)
        with patch("sources.running", return_value=False):
            sources.poll(b)
        self.assertIn("15 Minuten", wire.out[0][1])

    def test_repository_result_survives_a_failed_post(self):
        import sources
        for case in ("before", "lost", "missing", "removed"):
            with self.subTest(case=case), tempfile.TemporaryDirectory() as tmp:
                wire = Wire()
                view = dict(name="app", revision="b"*40, path="/app", remote=None, pinned=None, branch="main", newer=False)
                b = Bridge(wire, dict(desktop=False), Path(tmp)/"state", lambda *args, **options: dict(sources=[view]))
                self.addCleanup(b.db.close)
                root = wire.post("!glad repo update app")
                out = sources.jobs_dir(b)/"job.json"
                out.write_text(json.dumps(dict(v=1, data=dict(source=view, result="updated"))))
                b.db.execute("INSERT INTO source_jobs VALUES('job',?,?,42,0,0,'token','source')", (root, '["update","app"]'))
                def lose(*args):
                    if case == "lost":
                        Wire.reply(wire, *args)
                    raise Blocked("Mattermost HTTP 502")
                broken = (patch.object(wire, "check_reply", side_effect=Blocked("Mattermost HTTP 502")) if case == "before"
                          else patch.object(wire, "check_reply", side_effect=InvalidPost("Post removed")) if case == "removed"
                          else patch.object(wire, "reply", side_effect=lose))
                with patch("sources.running", return_value=False):
                    with broken:
                        sources.poll(b)
                    self.assertEqual(b.one("SELECT done FROM source_jobs"), int(case == "removed"))
                    self.assertEqual(out.exists(), case != "removed")
                    sources.poll(b)
                    sources.poll(b)
                self.assertEqual(b.one("SELECT done FROM source_jobs"), 1)
                self.assertFalse(out.exists())
                self.assertEqual(sum("Aktualisiert" in body for _, body in wire.out), int(case in ("before", "lost")))

    def test_repository_timeout_is_reported_once(self):
        import sources
        for lost in ("reply", "check_reply"):
            with self.subTest(lost=lost), tempfile.TemporaryDirectory() as tmp:
                wire = Wire()
                b = Bridge(wire, dict(desktop=False), Path(tmp)/"state", lambda *args, **options: dict(sources=[]))
                self.addCleanup(b.db.close)
                root = wire.post("!glad repo update app")
                b.db.execute("INSERT INTO source_jobs VALUES('job',?,?,42,0,0,'token','source')", (root, '["update","app"]'))
                def lose(*args):
                    if lost == "reply":
                        Wire.reply(wire, *args)
                    raise Blocked("Mattermost HTTP 502")
                with patch("sources.running", return_value=True), patch("sources.stop", return_value=True), \
                        patch.object(wire, lost, side_effect=lose):
                    sources.poll(b)
                with patch("sources.running", return_value=False):
                    sources.poll(b)
                    sources.poll(b)
                self.assertEqual(len(wire.out), 1)
                self.assertIn("Minuten", wire.out[0][1])
                self.assertEqual(b.one("SELECT done FROM source_jobs"), 1)

    def test_source_process_after_restart(self):
        import sources as src
        from types import SimpleNamespace
        # A restarted bridge has no Popen handle. A PID alone is never enough.
        bridge = SimpleNamespace()
        pid = os.getpid()
        token = src.ident(pid)
        self.assertIsNone(src.running(bridge, "job", pid, ""))
        self.assertFalse(src.running(bridge, "job", pid, "stale"))
        if Path("/proc/self/stat").is_file():
            self.assertTrue(token)
            self.assertTrue(src.running(bridge, "job", pid, token))
        with patch.object(src, "ident", return_value=""):
            self.assertIsNone(src.running(bridge, "job", pid, "old"))
        with patch("sys.platform", "darwin"), patch("os.kill"), \
                patch("subprocess.check_output", return_value="S Tue Dec 1 11:00:00 2026"):
            self.assertTrue(src.running(bridge, "job", pid, "Tue Dec 1 11:00:00 2026"))

    def test_unknown_download_survives_poll_and_cancel(self):
        import sources
        with tempfile.TemporaryDirectory() as tmp:
            b = Bridge(Wire(), dict(desktop=False, profiles=["a","b"]), Path(tmp)/"state")
            self.addCleanup(b.db.close)
            b.db.execute("INSERT INTO source_jobs VALUES(?,?,?,?,0,0,'','source')",
                         ("job", "root", '["add","x"]', os.getpid()))
            out = sources.jobs_dir(b)/"job.json"
            out.write_text("{")
            with patch("sources.ident", return_value=""), patch("os.killpg", create=True) as kill:
                sources.poll(b)
                sources.cancel(b, "root")
                kill.assert_not_called()
            self.assertEqual(out.read_text(), "{")
            self.assertEqual(b.one("SELECT done FROM source_jobs"), 0)

    def test_windows_download_cancel(self):
        import sources
        from types import SimpleNamespace
        with patch("sys.platform", "win32"), patch("sources.ident", side_effect=["start", None]), \
                patch("subprocess.run") as run, patch("os.killpg", create=True) as kill:
            self.assertTrue(sources.stop(SimpleNamespace(), "job", 42, "start"))
            self.assertEqual(run.call_args.args[0], ["taskkill", "/PID", "42", "/T", "/F"])
            kill.assert_not_called()

    def test_repo_management(self):
        """AP41: add a remote, update, pin, unpin and remove from the channel."""
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            work=root/"work"
            work.mkdir()
            bare=root/"origin.git"
            def git(*args,cwd=work):
                return sp.check_output(["git","-c","user.name=T","-c","user.email=t@example.invalid",
                                        "-c","commit.gpgSign=false",*args],cwd=cwd,text=True).strip()
            def commit(text):
                (work/"f").write_text(text)
                git("add","f")
                git("commit","-qm",text)
                git("push","-q",str(bare),"trunk")
                return git("rev-parse","HEAD")
            git("init","-q","--bare","-b","trunk",str(bare),cwd=root)
            git("init","-q","-b","trunk")
            first=commit("one")
            git("config", "--file", str(root/".gitconfig"), "url."+bare.as_uri()+".insteadOf",
                "https://git.invalid/origin.git")
            wire=Wire()
            cfg=dict(desktop=False,profiles=["claude:fixture:low","codex:fixture:low"])
            env=dict(GLADSHEIM_HOME=str(root/"home"),GLADSHEIM_WORK=tmp, HOME=tmp)
            with patch.dict(os.environ,env),sp.Popen([os.environ.get("GLADSHEIM_BIN","gladsheim"),"engine"],cwd=tmp) as proc:
                try:
                    for _ in range(100):
                        try:
                            engine("list")
                            break
                        except Blocked:
                            time.sleep(.05)
                    b=Bridge(wire,cfg,root/"db")
                    # Approvals are decided by the engine: once, same scope and content.
                    code=b.approvals.grant("mm:t","content")
                    for scope,content in (("mm:other","content"),("mm:t","changed")):
                        with self.assertRaises(Blocked):
                            b.approvals.redeem(code,scope,content)
                    b.approvals.redeem(code,"mm:t","content")
                    with self.assertRaises(Blocked):
                        b.approvals.redeem(code,"mm:t","content")
                    late=b.approvals.grant("mm:t","x")
                    b.approvals.withdraw("mm:t")
                    with self.assertRaises(Blocked):
                        b.approvals.redeem(late,"mm:t","x")
                    def settle():
                        for _ in range(200):
                            b.tick()
                            if not b.one("SELECT count(*) FROM source_jobs WHERE NOT done"):
                                return wire.out[-1][1]
                            time.sleep(.05)
                        self.fail("source job stalled")
                    def send(text):
                        key=wire.post(text)
                        b.tick()
                        return key,settle()
                    url="https://git.invalid/origin.git"
                    msg,card=send("!glad repo add gl "+url)
                    self.assertIn("Neue Quelle prüfen",card)
                    self.assertIn(first,card)
                    self.assertIn("`trunk`",card)
                    self.assertFalse((root/"home-sources/gl").exists())
                    self.assertNotIn("gl",b.projects)
                    wire.votes["source-"+msg]=now()
                    b.tick()
                    self.assertIn("Herunterladen läuft",[o[1] for o in wire.out][-2]+wire.out[-1][1])
                    self.assertIn("Heruntergeladen",settle())
                    self.assertEqual(b.projects["gl"]["revision"],first)
                    self.assertIn("folgt `trunk`",send("!glad repos")[1])
                    second=commit("two")
                    self.assertIn("Aktualisiert",send("!glad repo update gl")[1])
                    self.assertEqual(b.projects["gl"]["revision"],second)
                    self.assertIn("Unverändert",send("!glad repo update gl")[1])
                    self.assertIn("Angeheftet",send("!glad repo pin gl "+first)[1])
                    third=commit("three")
                    send("!glad repo update gl")
                    listing=send("!glad repos")[1]
                    self.assertIn("angeheftet `"+first[:8],listing)
                    self.assertIn("neuer verfügbar `"+third[:8],listing)
                    self.assertEqual(b.projects["gl"]["revision"],first)
                    send("!glad repo unpin gl")
                    self.assertEqual(b.projects["gl"]["revision"],third)
                    self.assertIn("Nicht ausgeführt: No access to",send("!glad repo add x "+url+"-missing")[1])
                    self.assertIn("Quellen verwalten",send("!glad repo add --upload-pack=x y")[1])
                    self.assertIn("Quellen verwalten",send("!glad repo local mine "+str(work))[1])
                    msg,card=send("!glad repo add late "+url)
                    b.db.execute("UPDATE source_previews SET created=0 WHERE post=?",("source-"+msg,))
                    wire.votes["source-"+msg]=now()
                    self.assertIn("abgelaufen",settle())
                    self.assertNotIn("late",b.projects)
                    # A hanging clone neither blocks the channel nor survives its limit.
                    hang=sp.Popen(["sleep","60"],start_new_session=True)
                    self.addCleanup(hang.wait, timeout=5)
                    self.addCleanup(hang.kill)
                    import sources as src
                    # Keep the live handle just as sources.start does, including on macOS.
                    b.source_processes["hang"]=hang
                    b.db.execute("INSERT INTO source_jobs(key,root,args,pid,started,ident) VALUES('hang','',?,?,?,?)",
                                 ('["add","x"]',hang.pid,time.time(),src.ident(hang.pid)))
                    wire.post("!glad repos")
                    b.tick()
                    self.assertIn("Freigegebene Repositories",wire.out[-1][1])
                    b.db.execute("UPDATE source_jobs SET started=0 WHERE key='hang'")
                    b.tick()
                    self.assertIn("Abgebrochen nach",wire.out[-1][1])
                    hang.wait(timeout=5)
                    # Branch switch: preview, ✅, and a preview that a new remote state makes invalid.
                    def side(text):
                        (work/"f").write_text(text)
                        git("commit","-qam",text)
                        git("push","-q",str(bare),"HEAD:next")
                        return git("rev-parse","HEAD")
                    git("checkout","-qb","next")
                    fourth=side("four")
                    self.assertIn("Nicht ausgeführt",send("!glad repo switch gl absent")[1])
                    self.assertIn("Quellen verwalten",send("!glad repo switch gl")[1])
                    msg,card=send("!glad repo switch gl next")
                    self.assertIn("Branch wechseln",card)
                    self.assertIn(fourth[:12],card)
                    self.assertEqual(b.projects["gl"]["revision"],third)
                    fifth=side("five")
                    wire.votes["source-"+msg]=now()
                    self.assertIn("Nicht ausgeführt: Source or remote changed. Preview again",settle())
                    self.assertEqual(b.projects["gl"]["revision"],third)
                    msg,card=send("!glad repo switch gl next")
                    wire.votes["source-"+msg]=now()
                    self.assertIn("Branch gewechselt von `trunk`",settle())
                    self.assertEqual(b.projects["gl"]["revision"],fifth)
                    self.assertIn("folgt `next`",send("!glad repos")[1])
                    msg,card=send("!glad repo remove gl")
                    self.assertIn("Kopie wird gelöscht",card)
                    self.assertTrue((root/"home-sources/gl").is_dir())
                    wire.votes["source-"+msg]=now()
                    self.assertIn("Kopie gelöscht",settle())
                    self.assertFalse((root/"home-sources/gl").exists())
                    self.assertNotIn("gl",b.projects)
                finally:
                    proc.terminate()


    def test_link_becomes_source(self):
        """AP04: an unknown GitHub link in the conversation is offered as a source."""
        # A local folder stands in for GitHub here.
        local=patch("sources.REMOTE",re.compile(".+"))
        local.start()
        self.addCleanup(local.stop)
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            work=root/"work"
            work.mkdir()
            bare=root/"tool.git"
            def git(*args,cwd=work):
                return sp.check_output(["git","-c","user.name=T","-c","user.email=t@example.invalid",
                                        "-c","commit.gpgSign=false",*args],cwd=cwd,text=True).strip()
            git("init","-q","--bare","-b","main",str(bare),cwd=root)
            git("init","-q","-b","main")
            (work/"f").write_text("one")
            git("add","f")
            git("commit","-qm","one")
            git("push","-q",str(bare),"main")
            first=git("rev-parse","HEAD")
            wire=Wire()
            cfg=dict(desktop=False,conversation=True,profiles=["claude:fixture:low","codex:fixture:low"])
            (root/"gh/org").mkdir(parents=True)
            (root/"gh/org/tool.git").symlink_to(bare)
            env=dict(GLADSHEIM_HOME=str(root/"home"),GLADSHEIM_WORK=tmp,GLADSHEIM_TEST_GITHUB=str(root/"gh"))
            with patch.dict(os.environ,env),\
                    sp.Popen([os.environ.get("GLADSHEIM_BIN","gladsheim"),"engine"],cwd=tmp) as proc:
                try:
                    for _ in range(100):
                        try:
                            engine("list")
                            break
                        except Blocked:
                            time.sleep(.05)
                    b=Bridge(wire,cfg,root/"db")
                    b.since=0
                    def settle():
                        for _ in range(200):
                            b.tick()
                            if not b.one("SELECT count(*) FROM source_jobs WHERE NOT done"):
                                return wire.out[-1][1]
                            time.sleep(.05)
                        self.fail("source job stalled")
                    def cards():
                        return {k:c["message"] for k,c in wire.cards.items() if "ist noch keine Quelle" in c["message"]}
                    # Two links, one to a pull request: one card, one named missing source.
                    msg=wire.post("Prüft bitte https://github.com/org/tool/pull/3 und https://github.com/org/missing")
                    b.tick()
                    settle()
                    posts=[o[1] for o in wire.out]
                    self.assertIn("org/missing",next(t for t in posts if "nicht publicly" in t or "not publicly" in t))
                    (first_card,text),=cards().items()
                    self.assertIn(first,text)
                    self.assertFalse((root/"home-sources").exists() and any((root/"home-sources").iterdir()))
                    # A commit lands before the check mark: nothing unseen is downloaded.
                    (work/"f").write_text("two")
                    git("commit","-qam","two")
                    git("push","-q",str(bare),"main")
                    second=git("rev-parse","HEAD")
                    wire.votes[first_card]=now()
                    self.assertIn("the remote changed",settle())
                    self.assertNotIn("tool",b.projects)
                    # Offer again in the thread without pasting the URL: a new card, the old stays used.
                    wire.post("!glad link",msg)
                    b.tick()
                    settle()
                    new={k:t for k,t in cards().items() if k!=first_card}
                    (card,text),=new.items()
                    self.assertIn(second,text)
                    self.assertEqual(b.one("SELECT consumed FROM source_previews WHERE post=?",first_card),1)
                    # N19: a card that can no longer be read starts nothing and is reported.
                    gone=wire.cards.pop(card)
                    wire.votes[card]=now()
                    self.assertIn("nicht mehr verfügbar",settle())
                    self.assertNotIn("tool",b.projects)
                    wire.post("!glad link",msg)
                    b.tick()
                    settle()
                    (card,text),={k:t for k,t in cards().items() if k not in (first_card,)}.items()
                    # H10: an edited card starts nothing, even with a check mark.
                    wire.cards[card]["edit_at"]=now()
                    wire.votes[card]=now()
                    self.assertIn("Vorschau geändert",settle())
                    self.assertNotIn("tool",b.projects)
                    wire.post("!glad link",msg)
                    b.tick()
                    settle()
                    (card,text),={k:t for k,t in cards().items() if k not in (first_card,card)}.items()
                    # R20: an unreadable reaction list neither stops the tick nor uses the card.
                    from unittest.mock import patch as mock
                    def broken(key):
                        raise Blocked("reactions unavailable")
                    with mock.object(wire,"approval",broken):
                        b.tick()
                    self.assertIn("Häkchen", wire.out[-1][1])
                    self.assertEqual(b.one("SELECT consumed FROM source_previews WHERE post=?",card),0)
                    wire.votes[card]=now()
                    done=settle()
                    self.assertIn("Heruntergeladen",done)
                    self.assertIn("!glad refresh",done)
                    self.assertEqual(b.projects["tool"]["github_pinned"],"org/tool")
                    self.assertEqual(b.projects["tool"]["revision"],second)
                    # A commit after the download does not change the proposed review.
                    (work/"f").write_text("three")
                    git("commit","-qam","three")
                    git("push","-q",str(bare),"main")
                    wire.post("!glad refresh",msg)
                    b.tick()
                    self.assertIn(second[:12],wire.out[-1][1])
                    # Cancel before the check mark: no clone.
                    other=wire.post("Und https://github.com/org/third bitte")
                    (root/"gh/org/third.git").symlink_to(bare)
                    b.tick()
                    settle()
                    (third,_),=[(k,t) for k,t in cards().items() if "org/third" in t]
                    wire.post("!glad cancel",other)
                    b.tick()
                    wire.votes[third]=now()
                    settle()
                    self.assertNotIn("third",b.projects)
                    self.assertFalse((root/"home-sources/third").exists())
                finally:
                    proc.terminate()


if __name__ == "__main__":
    unittest.main()
