"""Exercise the room contract using opaque synthetic inputs."""
from uuid import uuid4


def check_rooms(sql, race):
    room, alice, bob = [str(uuid4()) for _ in range(3)]
    sql(f"""INSERT INTO reviews(id,revision,budget,deadline)
            VALUES ('{room}',repeat('0',40),10,now()+interval '1 hour');
            INSERT INTO room_heads(review) VALUES ('{room}');""")

    def send(actor):
        return (f"SELECT append_post('{room}','{actor}','{uuid4()}',0,"
                "decode(repeat('aa',32),'hex'));")

    a, b = send(alice), send(bob)
    results = race(a, b)
    assert sorted(results) == ["", "1"]
    winner = [a, b][results.index("1")]
    assert sql(winner) == "1"
    assert sql(winner.replace("'aa'", "'bb'")) == ""
    assert sql(f"SELECT count(*) FROM room_posts WHERE review='{room}'") == "1"
    assert sql(f"SELECT spent FROM reviews WHERE id='{room}'") == "0"
    print("Room order, replay and conflicting submissions checked.")
    return room, alice, bob


def check_members(sql, room, alice, bob):
    sql(f"""INSERT INTO room_identities(provider,tenant,subject,person) VALUES
           ('local','pilot','alice','{alice}'),('local','pilot','bob','{bob}'),
           ('local','other','alice',gen_random_uuid());
        INSERT INTO room_members VALUES ('{room}','{alice}','owner'),('{room}','{bob}','read');""")
    read = f"SELECT count(*) FROM read_posts('{room}','local','pilot','bob',0);"
    write = (f"SELECT submit_post('{room}','local','pilot','alice','{uuid4()}',"
             "1,decode(repeat('aa',32),'hex'));")
    assert sql(read) == "1"
    assert sql(read.replace("bob", "nobody")) == "0"
    assert sql(write.replace("pilot", "other")) == ""
    assert sql(write.replace("alice", "bob")) == ""
    assert sql(write) == "2"
    assert sql(read) == "2"
    sql("UPDATE room_identities SET active=false WHERE subject='bob'")
    assert sql(read) == "0"
    print("Room membership, tenant boundaries, read-only access and disabled identities checked.")
