#![forbid(unsafe_code)]
use anyhow::Result;
use gladsheim_core::{Action, apply, check_actor, open};
use serde_json::json;

#[test]
fn tally_follows_the_original_turn() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = open(&dir.path().join("home"))?;
    db.execute_batch(r#"
        INSERT INTO reviews(id,question,revision,phase,remaining,deadline) VALUES
          ('original','private','1','superseded',0,0),('next','private','2','superseded',0,0),
          ('latest','private','3','open',0,0),('hidden','private','4','blind',0,0),
          ('end','private','5','stopped',0,0),('erase','private','6','open',0,0);
        INSERT INTO purposes VALUES('erase','chat');
        INSERT INTO participants VALUES ('original','a','a','A','local-owner'),
          ('original','b','b','B','local-owner'),('latest','a','c','A','session:0');
        INSERT INTO jobs(job,review,seat,state,answer,path) VALUES
          ('a','original','a','done','private',''),('b','original','b','done','private',''),
          ('c','latest','a','done','private',''),('d','hidden','a','done','private',''),
          ('e','end','a','uncertain',NULL,''),('f','erase','a','done','private',''),
          ('g','latest','b','done','private','');
        INSERT INTO native_runs(job,provider,model,effort,usage) VALUES
          ('a','claude','one','high','{"input_tokens":10,"cache_creation_input_tokens":3,"cache_read_input_tokens":5,"output_tokens":7,"total_cost_usd":0.25}'),
          ('b','codex','two','low','{"total":{"inputTokens":18,"cachedInputTokens":5,"outputTokens":7},"last":{"inputTokens":2}}'),
          ('d','codex','two','low',NULL),('e','codex','two','high','{"total":{"outputTokens":9}}'),
          ('f','claude','gone','low',NULL),('g','codex','two','low','{"total":{"inputTokens":30,"cachedInputTokens":9,"outputTokens":10}}');
        -- g resumed the session of b, so its totals include b.
        UPDATE native_runs SET session='s' WHERE job IN ('b','g');
        INSERT INTO tool_issues VALUES('e');
        INSERT INTO events(review,job,kind) SELECT review,job,'reserved' FROM jobs;
        UPDATE events SET at=unixepoch()-172800 WHERE job='a';
        INSERT INTO kept_points VALUES
          ('original',1,'{"finding":true,"source":"a","paragraph":1,"excerpt":"FINDING high file:1 private"}'),
          ('original',2,'{"finding":true,"source":"b","paragraph":1,"excerpt":"FINDING low file:1 private"}'),
          ('original',3,'{"finding":true,"source":"a","paragraph":2,"excerpt":"FINDING high file:6 private"}'),
          ('original',4,'{"finding":true,"source":"b","paragraph":2,"excerpt":"FINDING low file:3 private"}'),
          ('original',5,'{"finding":true,"source":"a","paragraph":3,"excerpt":"FINDING medium file:2 private"}'),
          ('next',3,'{"finding":true,"source":"a","paragraph":2,"excerpt":"FINDING high file:6 private","past":[{}]}'),
          ('latest',3,'{"finding":true,"source":"a","paragraph":2,"excerpt":"FINDING high file:6 private","past":[{},{}]}'),
          ('latest',6,'{"finding":true,"source":"c","paragraph":1,"excerpt":"FINDING medium private"}'),
          ('hidden',1,'{"finding":true,"source":"d","paragraph":1,"excerpt":"FINDING high private"}'),
          ('hidden',3,'{"finding":true,"source":"a","paragraph":2,"excerpt":"FINDING high file:6 private","past":[{},{},{}]}');
        INSERT INTO points VALUES('original',6,'a',4,'owner','private','d');
        INSERT INTO point_decisions(review,num,verdict,evidence) VALUES
          ('original',1,'confirmed',''),('original',2,'confirmed',''),('original',3,'confirmed',''),
          ('original',4,'rejected',''),('original',5,'confirmed',''),('original',6,'confirmed',''),
          ('next',3,'deferred',''),('latest',3,'fixed',''),('latest',6,'deferred','');
        INSERT INTO reassessments VALUES('g','original',5,2,1,'{}');
        INSERT INTO work_orders(ticket,review,state,plan,stamp,result) VALUES
          ('order','latest','complete','{"minutes":10}','s',
          '{"history":[{"role":"writer"},{"role":"reviewer","verdict":"fix"},{"role":"writer"},{"role":"reviewer","verdict":"pass"}]}');
        INSERT INTO work_steps(job,ticket,seq,role,profile,path,base,deadline,outcome,usage,tool_issue) VALUES
          ('w','order',1,'writer','claude:one:high','','',unixepoch()+600,'queued','{"input_tokens":2}',0),
          ('r','order',2,'reviewer','codex:two:low','','',unixepoch()+600,'queued','{"total":{"outputTokens":8}}',1),
          ('x','order',3,'writer','claude:one:high','','',unixepoch()+600,'queued',NULL,0),
          ('y','order',4,'reviewer','codex:two:low','','',unixepoch()+600,'complete',NULL,0);
    "#)?;
    let all = Action::Tally { days: None };
    assert!(check_actor(Some("a"), &all).is_err());
    assert!(apply(&mut db, Action::Tally { days: Some(0) }).is_err());
    assert!(
        apply(&mut db, Action::Tally { days: None })?
            .to_string()
            .contains("gone")
    );
    db.pragma_update(None, "secure_delete", "OFF")?;
    apply(&mut db, Action::Delete { id: "erase".into() })?;
    let secure: bool = db.pragma_query_value(None, "secure_delete", |r| r.get(0))?;
    assert!(secure);
    let before = db.total_changes();
    let data = apply(&mut db, all)?;
    assert_eq!(db.total_changes(), before);
    assert!(!data.to_string().contains("private"));
    let rows = data["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    let a = &rows[0];
    assert_eq!(
        a,
        &json!({"profile":"claude:one:high","turns":1,"writer":2,"reviewer":0,
        "findings":3,"confirmed":2,"fixed":1,"alone":1,"rejected":0,"open":1,"deferred":0,"not_checkable":0,"no_location":0,
        "input":20,"cached":5,"output":7,"reported_usd":0.25,"pass":0,"fix":0,"question":0,"unanswered":0,"tool_issues":0})
    );
    assert_eq!(rows[1]["unanswered"], 1);
    assert_eq!(rows[1]["output"], 9);
    assert_eq!(rows[1]["tool_issues"], 1);
    let b = &rows[2];
    assert_eq!(
        b,
        &json!({"profile":"codex:two:low","turns":3,"writer":0,"reviewer":2,
        "findings":2,"confirmed":1,"fixed":0,"alone":0,"rejected":1,"open":0,"deferred":0,"not_checkable":0,"no_location":0,
        "input":30,"cached":9,"output":18,"reported_usd":null,"pass":1,"fix":1,"question":0,"unanswered":0,"tool_issues":1})
    );
    assert_eq!(rows[3]["profile"], "running session");
    assert_eq!(rows[3]["no_location"], 1);
    assert_eq!(rows[3]["deferred"], 1);
    let day = apply(&mut db, Action::Tally { days: Some(1) })?;
    assert_eq!(day["rows"][0]["findings"], 0);
    assert_eq!(day["rows"][0]["input"], 2);
    assert_eq!(day["rows"][2]["alone"], 0);
    // P5 reopens at line 2. Even a rejected report at line 3 rules out "alone".
    db.execute_batch(
        r#"
        INSERT INTO point_decisions(review,num,verdict,evidence,objection) VALUES('original',5,'confirmed','checked',NULL);
        UPDATE kept_points SET body=json_set(body,'$.excerpt','FINDING high other:1 private')
          WHERE review='original' AND num=2;
        UPDATE work_orders SET result=json_set(result,'$.history[3].verdict','question');
    "#,
    )?;
    let updated = apply(&mut db, Action::Tally { days: None })?;
    assert_eq!(updated["rows"][0]["confirmed"], 3);
    assert_eq!(updated["rows"][0]["alone"], 2);
    assert_eq!(updated["rows"][2]["question"], 1);
    assert_eq!(updated["rows"][2]["pass"], 0);
    Ok(())
}

#[test]
fn assignment_steps_keep_their_verdict_and_start() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut db = open(&dir.path().join("home"))?;
    db.execute_batch(
        r#"
        INSERT INTO reviews(id,question,revision,phase,remaining,deadline) VALUES('r','q','1','open',0,0);
        INSERT INTO work_orders(ticket,review,state,plan,stamp,result) VALUES
          ('t','r','complete','{"minutes":10}','s','{"history":[{"role":"writer"},{"role":"reviewer","verdict":"pass"}]}');
        INSERT INTO work_steps(job,ticket,seq,role,profile,path,base,deadline,outcome) VALUES
          ('limited','t',1,'writer','claude:one:high','','',unixepoch()-172800,'held'),
          ('w','t',2,'writer','claude:one:high','','',unixepoch()-172800,'queued'),
          ('refused','t',3,'reviewer','codex:two:low','','',unixepoch()-172800,'held'),
          ('r','t',4,'reviewer','codex:two:low','','',unixepoch()+600,'complete');
        INSERT INTO provider_limits(review,job,provider,window,status) VALUES
          ('r','limited','claude','usage','rejected'),('r','refused','codex','usage','rejected');
    "#,
    )?;
    let rows = apply(&mut db, Action::Tally { days: None })?["rows"].take();
    assert_eq!(
        (&rows[0]["writer"], &rows[0]["unanswered"]),
        (&json!(2), &json!(1))
    );
    assert_eq!(
        (&rows[1]["pass"], &rows[1]["unanswered"]),
        (&json!(1), &json!(1))
    );
    // The later deadline includes the wait for the owner's answer.
    assert_eq!(
        apply(&mut db, Action::Tally { days: Some(1) })?["rows"],
        json!([])
    );
    assert_eq!(
        apply(&mut db, Action::Tally { days: Some(3) })?["rows"],
        rows
    );
    Ok(())
}

#[test]
fn released_session_keeps_only_its_revealed_findings() -> Result<()> {
    use Action::*;
    let dir = tempfile::tempdir()?;
    let mut db = open(&dir.path().join("home"))?;
    let view = apply(
        &mut db,
        Topic {
            question: "Review".into(),
            brief: "Proposal".into(),
            root: Some(dir.path().into()),
            budget: 2,
            seconds: 3600,
            setup: Some(Box::new(gladsheim_core::meeting::Setup {
                a: Some(gladsheim_core::meeting::Role {
                    name: "Requirements".into(),
                    brief: "FINDING medium No specification found. Requirements were not checked."
                        .into(),
                }),
                ..Default::default()
            })),
        },
    )?;
    let id = view["id"].as_str().unwrap().to_string();
    // Use the topic's temporary checkouts for an independent review.
    db.execute("UPDATE purposes SET kind='review' WHERE review=?", [&id])?;
    let seat = |release| Seat {
        id: id.clone(),
        seat: "a".into(),
        release,
        session: None,
    };
    // B was seated and left again before its answer. That one is the owner's.
    for release in [false, true] {
        let seat = Seat {
            id: id.clone(),
            seat: "b".into(),
            release,
            session: None,
        };
        apply(&mut db, seat)?;
    }
    apply(&mut db, seat(false))?;
    for j in view["jobs"].as_array().unwrap() {
        apply(
            &mut db,
            Respond {
                job: j["job"].as_str().unwrap().into(),
                text: "FINDING high Private text\n\nFINDING medium No specification found. Requirements were not checked.".into(),
            },
        )?;
    }
    assert_eq!(apply(&mut db, Tally { days: None })?["rows"], json!([]));
    let revealed = apply(&mut db, Reveal { id: id.clone() })?;
    assert_eq!(revealed["points"][1]["missing_source"], "specification");
    assert!(revealed["points"][3]["missing_source"].is_null());
    assert_eq!(revealed["unresolved"], json!([1, 2, 3, 4]));
    apply(&mut db, seat(true))?;
    apply(
        &mut db,
        Seat {
            id,
            seat: "b".into(),
            release: false,
            session: None,
        },
    )?;
    let result = apply(&mut db, Tally { days: Some(1) })?;
    assert_eq!(
        result["rows"],
        json!([{"profile":"running session","findings":1,"confirmed":0,
        "fixed":0,"open":1,"rejected":0,"deferred":0,"alone":0,"not_checkable":1,"no_location":1}])
    );
    Ok(())
}
