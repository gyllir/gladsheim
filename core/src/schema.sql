CREATE TABLE IF NOT EXISTS reviews(id TEXT PRIMARY KEY,question TEXT NOT NULL,revision TEXT NOT NULL,
    phase TEXT DEFAULT 'blind',paused INTEGER DEFAULT 0,remaining INTEGER NOT NULL CHECK(remaining>=0),
    deadline INTEGER NOT NULL,decision TEXT,evidence TEXT);
    CREATE TABLE IF NOT EXISTS lineups(name TEXT PRIMARY KEY COLLATE NOCASE,settings TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS sent_messages(token TEXT PRIMARY KEY,digest TEXT NOT NULL,review TEXT REFERENCES reviews(id));
    CREATE TABLE IF NOT EXISTS jobs(job TEXT PRIMARY KEY,review TEXT REFERENCES reviews(id),seat TEXT,
    path TEXT,question TEXT, state TEXT DEFAULT 'ready',answer TEXT);
    CREATE TABLE IF NOT EXISTS point_decisions(review TEXT REFERENCES reviews(id),num INTEGER NOT NULL,
        verdict TEXT NOT NULL,evidence TEXT NOT NULL,objection TEXT);
    CREATE TABLE IF NOT EXISTS organization(review TEXT PRIMARY KEY REFERENCES reviews(id),title TEXT,favorite INTEGER DEFAULT 0,archived INTEGER DEFAULT 0);
    CREATE TABLE IF NOT EXISTS bookmarks(review TEXT PRIMARY KEY REFERENCES reviews(id),job TEXT NOT NULL REFERENCES jobs(job));
    CREATE TABLE IF NOT EXISTS carried_points(review TEXT PRIMARY KEY REFERENCES reviews(id),num INTEGER NOT NULL,body TEXT NOT NULL);
    -- Points without a check in this room: reported as findings or carried over.
    CREATE TABLE IF NOT EXISTS kept_points(review TEXT NOT NULL REFERENCES reviews(id),num INTEGER NOT NULL,body TEXT NOT NULL,PRIMARY KEY(review,num));
    INSERT OR IGNORE INTO kept_points SELECT review,num,body FROM carried_points;
    DROP TABLE carried_points;
    -- The commit a review is compared with.
    CREATE TABLE IF NOT EXISTS bases(review TEXT PRIMARY KEY REFERENCES reviews(id),sha TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS points(review TEXT REFERENCES reviews(id),num INTEGER NOT NULL,
        source TEXT NOT NULL REFERENCES jobs(job),paragraph INTEGER,excerpt TEXT NOT NULL,question TEXT NOT NULL,
        check_job TEXT UNIQUE NOT NULL REFERENCES jobs(job),PRIMARY KEY(review,num));
    CREATE TABLE IF NOT EXISTS room_settings(review TEXT REFERENCES reviews(id),offset INTEGER, body TEXT NOT NULL, PRIMARY KEY(review,offset));
    CREATE TABLE IF NOT EXISTS purposes(review TEXT PRIMARY KEY REFERENCES reviews(id), kind TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS direct_replies(job TEXT PRIMARY KEY REFERENCES jobs(job));
    CREATE TABLE IF NOT EXISTS room_replies(job TEXT PRIMARY KEY REFERENCES direct_replies(job));
    CREATE TABLE IF NOT EXISTS discussions(first_job TEXT PRIMARY KEY REFERENCES jobs(job),
        second_job TEXT UNIQUE NOT NULL REFERENCES jobs(job), summary TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS participants(review TEXT REFERENCES reviews(id),seat TEXT,identity TEXT UNIQUE NOT NULL,label TEXT NOT NULL,owner TEXT NOT NULL,PRIMARY KEY(review,seat));
    CREATE TABLE IF NOT EXISTS omissions(job TEXT PRIMARY KEY REFERENCES jobs(job),reason TEXT CHECK(reason IN ('passed','missing')));
    CREATE TABLE IF NOT EXISTS round_turns(job TEXT PRIMARY KEY REFERENCES jobs(job), first_job TEXT NOT NULL REFERENCES jobs(job), position INTEGER NOT NULL,summary TEXT NOT NULL,UNIQUE(first_job,position));
    CREATE TABLE IF NOT EXISTS amendments(job TEXT PRIMARY KEY REFERENCES jobs(job), review TEXT REFERENCES reviews(id), version INTEGER NOT NULL, UNIQUE(review,version));
    CREATE TABLE IF NOT EXISTS modes(review TEXT PRIMARY KEY REFERENCES reviews(id), mode TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS notes(seq INTEGER PRIMARY KEY,review TEXT REFERENCES reviews(id),job TEXT REFERENCES jobs(job),kind TEXT,body TEXT,at INTEGER DEFAULT(unixepoch()));
    CREATE TABLE IF NOT EXISTS tool_issues(job TEXT PRIMARY KEY REFERENCES jobs(job));
    CREATE TABLE IF NOT EXISTS native_runs(job TEXT PRIMARY KEY REFERENCES jobs(job),provider TEXT,model TEXT,effort TEXT,session TEXT,usage TEXT);
    CREATE TABLE IF NOT EXISTS local_workers(job TEXT PRIMARY KEY REFERENCES jobs(job),
        status TEXT NOT NULL CHECK(status IN ('active','finished','unknown')));
    CREATE TABLE IF NOT EXISTS deliveries(job TEXT PRIMARY KEY REFERENCES jobs(job),adapter TEXT NOT NULL,revision TEXT NOT NULL,state TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS attribution(review TEXT PRIMARY KEY REFERENCES reviews(id),a TEXT,b TEXT,details TEXT);
    CREATE TABLE IF NOT EXISTS lineage(review TEXT PRIMARY KEY REFERENCES reviews(id),previous TEXT UNIQUE REFERENCES reviews(id));
    CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY,review TEXT,kind TEXT,job TEXT,at INTEGER DEFAULT(unixepoch()));
    CREATE TABLE IF NOT EXISTS event_origins(seq INTEGER PRIMARY KEY REFERENCES events(seq),
        actor TEXT NOT NULL CHECK(actor IN ('owner','adapter','engine')),version INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS events_for_review ON events(review,seq);
    CREATE INDEX IF NOT EXISTS events_for_job ON events(job,seq);
INSERT OR IGNORE INTO participants
        SELECT review,seat,lower(hex(randomblob(16))),coalesce((SELECT CASE seat WHEN 'a' THEN a ELSE b END FROM attribution a WHERE a.review=j.review),upper(seat)),'local-owner'
        FROM jobs j WHERE seat GLOB '[a-h]' AND NOT EXISTS(SELECT 1 FROM participants p WHERE p.review=j.review AND p.seat=j.seat) GROUP BY review,seat;
        INSERT OR IGNORE INTO round_turns SELECT first_job,first_job,0,summary FROM discussions;
        INSERT OR IGNORE INTO round_turns SELECT second_job,first_job,1,summary FROM discussions;
CREATE TABLE IF NOT EXISTS chat_origins(
    review TEXT PRIMARY KEY REFERENCES reviews(id), scope TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS chat_dispatch(
    job TEXT PRIMARY KEY REFERENCES jobs(job),
    status TEXT NOT NULL DEFAULT 'queued' CHECK(status IN ('queued','sent','held','uncertain')));
CREATE INDEX IF NOT EXISTS chat_queue ON chat_dispatch(status);

    CREATE TABLE IF NOT EXISTS check_material(
        job TEXT PRIMARY KEY REFERENCES jobs(job),
        kind TEXT NOT NULL CHECK(kind IN ('argument','original')),
        sha TEXT NOT NULL
    );
    CREATE VIEW IF NOT EXISTS job_inputs AS
        SELECT j.job,coalesce(m.sha,r.revision) AS input_sha
        FROM jobs j JOIN reviews r ON j.review=r.id LEFT JOIN check_material m ON j.job=m.job;

    CREATE INDEX IF NOT EXISTS job_seat ON jobs(review,seat);
    CREATE VIEW IF NOT EXISTS shared_turns AS
        SELECT j.job FROM jobs j WHERE
            EXISTS(SELECT 1 FROM round_turns WHERE job=j.job)
            OR EXISTS(SELECT 1 FROM room_replies WHERE job=j.job)
            OR (NOT EXISTS(SELECT 1 FROM direct_replies WHERE job=j.job)
                AND NOT EXISTS(SELECT 1 FROM jobs k WHERE k.review=j.review AND k.seat=j.seat AND k.rowid<j.rowid));

    CREATE TABLE IF NOT EXISTS reassessments(
        job TEXT PRIMARY KEY REFERENCES jobs(job), review TEXT NOT NULL REFERENCES reviews(id),
        num INTEGER NOT NULL, version INTEGER NOT NULL, offset INTEGER NOT NULL,
        body TEXT NOT NULL, UNIQUE(review,num,version));

-- Local exchange rights never travel with a copied room or saved group.
CREATE TABLE IF NOT EXISTS note_grants(
    review TEXT REFERENCES reviews(id), seat TEXT, profile TEXT, note TEXT,
    permission TEXT NOT NULL, scope TEXT NOT NULL, generation TEXT NOT NULL,
    PRIMARY KEY(review,seat,profile,note));
CREATE TABLE IF NOT EXISTS note_changes(
    ticket TEXT PRIMARY KEY, job TEXT REFERENCES jobs(job), note TEXT,
    generation TEXT NOT NULL, original TEXT NOT NULL, body TEXT NOT NULL, status TEXT NOT NULL,
    UNIQUE(job,note));
CREATE TABLE IF NOT EXISTS note_sessions(job TEXT PRIMARY KEY REFERENCES jobs(job), rights TEXT NOT NULL);

CREATE TABLE IF NOT EXISTS point_requests(
    review TEXT NOT NULL REFERENCES reviews(id), num INTEGER NOT NULL,
    version INTEGER NOT NULL, kind TEXT NOT NULL, reason TEXT NOT NULL,
    UNIQUE(review,num,version,kind,reason));

-- A versioned assignment has its own budget after the discussion ends.
CREATE TABLE IF NOT EXISTS work_orders(
    ticket TEXT PRIMARY KEY, review TEXT NOT NULL REFERENCES reviews(id),
    state TEXT NOT NULL, plan TEXT NOT NULL, stamp TEXT NOT NULL,
    changed INTEGER NOT NULL DEFAULT (unixepoch()), result TEXT
);
CREATE INDEX IF NOT EXISTS work_history ON work_orders(review);

CREATE TABLE IF NOT EXISTS work_steps(
    job TEXT PRIMARY KEY, ticket TEXT NOT NULL REFERENCES work_orders(ticket),
    seq INTEGER NOT NULL, role TEXT NOT NULL, profile TEXT NOT NULL, path TEXT NOT NULL,
    base TEXT NOT NULL, deadline INTEGER NOT NULL, outcome TEXT NOT NULL,
    session TEXT, usage TEXT, tool_issue INTEGER NOT NULL DEFAULT 0,
    UNIQUE(ticket,seq)
);

-- No inference from revision for old rooms. Never store source paths here.
CREATE TABLE IF NOT EXISTS review_sources(
    review TEXT PRIMARY KEY REFERENCES reviews(id) ON DELETE CASCADE,
    root_key TEXT NOT NULL CHECK(length(root_key)=64)
);
-- Schema 10: owner-managed Git sources. Entries are JSON, history is append-only.
CREATE TABLE IF NOT EXISTS sources(name TEXT PRIMARY KEY COLLATE NOCASE, entry TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS source_events(seq INTEGER PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL, entry TEXT, at INTEGER DEFAULT(unixepoch()));
CREATE TABLE IF NOT EXISTS approvals(code TEXT PRIMARY KEY, scope TEXT NOT NULL, binding TEXT NOT NULL,
    created INTEGER NOT NULL DEFAULT(unixepoch()), expires INTEGER NOT NULL,
    state TEXT NOT NULL DEFAULT 'open' CHECK(state IN ('open','used','withdrawn','expired')));
CREATE TABLE IF NOT EXISTS corrections(room TEXT PRIMARY KEY, text TEXT NOT NULL,
    job TEXT NOT NULL, origin TEXT NOT NULL DEFAULT '', created INTEGER NOT NULL DEFAULT(unixepoch()));
-- Schema 13: a commissioned voice answers one turn and holds no seat. Its
-- jobs.seat is a display name such as forseti1, never a participant. `kind`
-- carries no CHECK: later kinds arrive without rebuilding the table.
CREATE TABLE IF NOT EXISTS voices(
    job TEXT PRIMARY KEY REFERENCES jobs(job),
    kind TEXT NOT NULL,
    profile TEXT NOT NULL, template TEXT, role TEXT);
-- The send receipt links a successor to its room in the same transaction.
CREATE TABLE IF NOT EXISTS successors(token TEXT PRIMARY KEY,
    origin TEXT NOT NULL REFERENCES reviews(id), request TEXT NOT NULL,
    binding TEXT NOT NULL, record TEXT NOT NULL, created INTEGER NOT NULL DEFAULT(unixepoch()),
    surface TEXT NOT NULL, expires INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS successors_of ON successors(origin);

-- Owner-facing provider notices. Keep no account identifier, diagnostic or balance.
CREATE TABLE IF NOT EXISTS provider_limits(
    review TEXT NOT NULL REFERENCES reviews(id) ON DELETE CASCADE,
    job TEXT NOT NULL,
    provider TEXT NOT NULL CHECK(provider IN ('claude','codex')),
    window TEXT NOT NULL CHECK(window IN ('five_hour','seven_day','seven_day_opus','seven_day_sonnet',
        'seven_day_overage_included','other_primary','other_secondary','credits','usage')),
    status TEXT NOT NULL CHECK(status IN ('warning','exhausted','rejected')),
    resets_at INTEGER,
    PRIMARY KEY(job,window)
);
CREATE INDEX IF NOT EXISTS provider_limit_rooms ON provider_limits(review);

-- Schema 15: what a room was opened with, and one question behind a running round.
CREATE TABLE IF NOT EXISTS launches(
    room TEXT PRIMARY KEY REFERENCES reviews(id) ON DELETE CASCADE, settings TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS queued(
    room TEXT PRIMARY KEY REFERENCES reviews(id) ON DELETE CASCADE,
    origin TEXT NOT NULL, job TEXT NOT NULL, dropped INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS citations(
    thread TEXT PRIMARY KEY, room TEXT NOT NULL REFERENCES reviews(id) ON DELETE CASCADE,
    pin TEXT NOT NULL, expires INTEGER NOT NULL);
