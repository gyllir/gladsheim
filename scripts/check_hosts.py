"""Private two-host room exercise. Only synthetic digests cross SSH."""
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import json
import re
import shlex
import subprocess as sp
import sys
from uuid import UUID, uuid4

# Stateless client, sent as source so that the second host needs only Python.
# The same request id can be supplied again after a lost acknowledgement.
CLIENT = """
import hashlib, json, sys, uuid
history, message, request = json.load(sys.stdin)
for pos, item in enumerate(history, 1):
    if item[0] != pos or len(bytes.fromhex(item[1])) != 32:
        sys.exit('incomplete history')
print(json.dumps([len(history), str(uuid.UUID(request)) if request else str(uuid.uuid4()),
                  hashlib.sha256(message.encode()).hexdigest(),
                  hashlib.sha256(json.dumps(history).encode()).hexdigest()]))
"""


def check_hosts(host, sql, race, room, alice, bob):
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9._-]*", host):
        raise ValueError("use a configured SSH host alias")
    local = [sys.executable, "-c", CLIENT]
    other = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "--",
             host, shlex.join(["python3", "-c", CLIENT])]
    sql(f"""UPDATE room_identities SET active=true WHERE person='{bob}';
            UPDATE room_members SET ability='write' WHERE review='{room}' AND person='{bob}';""")

    def snapshot(person):
        data = sql(f"SELECT position,encode(digest,'hex') FROM "
                   f"read_posts('{room}','local','pilot','{person}',0) ORDER BY position")
        return [[int(pos), value] for pos, value in
                (line.split("|") for line in data.splitlines())]

    def prepare(person, message, previous=None, history=None):
        # The coordinator binds a process to its own principal. Never accept
        # a sender, room, SQL expression or client-selected history from it.
        history = snapshot(person) if history is None else history
        raw = sp.check_output(other if person == "bob" else local,
                              input=json.dumps([history, message, previous]),
                              text=True, timeout=20)
        count, request, digest, seen = json.loads(raw)
        assert count == len(history)
        assert digest == sha256(message.encode()).hexdigest()
        assert seen == sha256(json.dumps(history).encode()).hexdigest()
        token = UUID(request)
        return (f"SELECT submit_post('{room}','local','pilot','{person}','{token}',"
                f"{len(history)},decode('{digest}','hex'));"), str(token)

    people = ("alice", "bob")
    messages = ("Local question", "Remote observation")
    initial = snapshot("alice")
    assert len(initial) == 2 and initial == snapshot("bob")
    with ThreadPoolExecutor(2) as pool:
        first, second = pool.map(prepare, people, messages)
    result = race(first[0], second[0])
    assert sorted(result) == ["", "3"]
    losing = result.index("")
    retry, _ = prepare(people[losing], messages[losing])
    assert sql(retry) == "4"
    assert snapshot("alice") == snapshot("bob")
    before = snapshot("bob")
    post, request = prepare("bob", "After reconnect")
    assert sql(post) == "5"
    resend, _ = prepare("bob", "After reconnect", request, before)
    assert sql(resend) == "5"
    assert len(snapshot("bob")) == 5
    pending, _ = prepare("bob", "Pending")
    sql(f"DELETE FROM room_members WHERE review='{room}' AND person='{bob}'")
    assert not snapshot("bob") and sql(pending) == ""
    assert len(snapshot("alice")) == 5
    print("Two hosts reconciled room history, lost receipt, concurrent writes and removal.")
