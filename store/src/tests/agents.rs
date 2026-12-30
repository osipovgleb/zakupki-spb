use super::*;

#[test]
fn agent_instructions_are_private_and_revision_checked() {
    let mut db = db();
    let agent = json!({"name":"Эксперт","revision":0,"prompt":"Проверь сроки",
        "model":"test","options":{"effort":"high"}});
    let saved = handle(&mut db, "agent_save", agent.clone()).unwrap();
    assert_eq!(saved["revision"], 1);
    assert!(handle(&mut db, "agent_save", agent).is_err());
    assert!(handle(&mut db, "agent_get", json!({"name":"Эксперт","revision":2})).is_err());
    let list = handle(&mut db, "agents", json!({})).unwrap();
    let items = list["items"].as_array().unwrap();
    assert!(items.iter().any(|a| a["name"] == "Эксперт"));
    assert!(items.iter().all(|a| a.get("prompt").is_none()));
    let read = handle(&mut db, "agent_get", json!({"name":"Эксперт","revision":1})).unwrap();
    assert_eq!(read, saved);
    assert_eq!(read["options"], json!({"effort":"high","speed":""}));
    for field in ["role", "skills", "knowledge"] {
        let mut invalid = read.clone();
        invalid[field] = json!("obsolete");
        assert!(handle(&mut db, "agent_save", invalid).is_err());
    }
    let mut invalid = read;
    invalid["options"]["web"] = json!(true);
    assert!(handle(&mut db, "agent_save", invalid).is_err());
}

#[test]
fn chat_history_survives_restart_compaction_and_pagination() {
    let path = std::env::temp_dir().join(format!("zakaz-chat-{}.sqlite", std::process::id()));
    let mut db = sqlite::Sqlite::open(path.to_str().unwrap()).unwrap();
    let chat = json!({"action":"start","thread":"thread-1","agent":"Проверка","revision":2,"task":9,"model":"default","options":{"effort":"high"},"message":"Проверь договор"});
    handle(&mut db, "chat", chat.clone()).unwrap();
    assert!(handle(&mut db, "chat", chat).is_err());
    for n in 0..50 {
        handle(&mut db,"chat",json!({"action":"append","thread":"thread-1","role":"assistant","speaker":"Закупщик","message":format!("Ответ {n}")})).unwrap();
    }
    handle(
        &mut db,
        "chat",
        json!({"action":"append","thread":"thread-1","role":"event","message":"Контекст сжат"}),
    )
    .unwrap();
    drop(db);
    let mut db = sqlite::Sqlite::open(path.to_str().unwrap()).unwrap();
    assert_eq!(
        handle(&mut db, "chat", json!({"action":"list","task":8})).unwrap()["items"],
        json!([])
    );
    let list = handle(&mut db, "chat", json!({"action":"list","task":9})).unwrap();
    assert_eq!(list["items"][0]["thread"], "thread-1");
    let page = handle(&mut db, "chat", json!({"action":"get","thread":"thread-1"})).unwrap();
    assert_eq!(page["more"], true);
    assert_eq!(page["options"], json!({"effort":"high","speed":""}));
    assert_eq!(page["messages"][48]["speaker"], "Закупщик");
    assert_eq!(page["messages"][49]["speaker"], Value::Null);
    assert_eq!(page["messages"][49]["role"], "event");
    let first = handle(
        &mut db,
        "chat",
        json!({"action":"get","thread":"thread-1","before":page["messages"][0]["seq"]}),
    )
    .unwrap();
    assert_eq!(first["messages"][0]["text"], "Проверь договор");
    assert_eq!(first["messages"][1]["text"], "Ответ 0");
    assert_eq!(first["more"], false);
    assert!(handle(&mut db, "chat", json!({"action":"get","thread":"not-ours"})).is_err());
    drop(db);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn schedule_claim_is_once_and_pauses_are_persistent() {
    let mut db = db();
    let save = json!({"action":"schedule_save","plan":{"name":"По утрам","version":0,"agent":"Проверка","revision":1,"model":"model","options":{"speed":"priority"},"cron":"* * * * *","prompt":"Проверка с инструкциями","request":"Проверка"}});
    let run = |db: &mut sqlite::Sqlite, data| handle(db, "schedule", data).unwrap();
    run(&mut db, save.clone());
    assert!(handle(&mut db, "schedule", save).is_err());
    let list = run(&mut db, json!({"action":"schedules"}));
    assert!(list["items"][0].get("prompt").is_none());
    let claim = json!({"action":"schedule_claim","minute":100000000});
    let first = run(&mut db, claim.clone());
    assert_eq!(first["items"][0]["options"]["speed"], "priority");
    assert_eq!(run(&mut db, claim)["items"], json!([]));
    run(
        &mut db,
        json!({"action":"schedule_toggle","name":"По утрам","version":1,"enabled":false}),
    );
    assert_eq!(
        run(
            &mut db,
            json!({"action":"schedule_claim","minute":100000001})
        )["items"],
        json!([])
    );
    run(
        &mut db,
        json!({"action":"schedule_delete","name":"По утрам","version":2}),
    );
    assert_eq!(
        run(&mut db, json!({"action":"schedules"}))["items"],
        json!([])
    );
}

#[test]
fn work_board_moves_are_versioned_and_chat_state_is_private() {
    let mut db = db();
    let movement = json!({"key":"task:3","state":"pass","revision":0});
    handle(&mut db, "work_move", movement.clone()).unwrap();
    assert!(handle(&mut db, "work_move", movement).is_err());
    assert!(
        handle(
            &mut db,
            "work_move",
            json!({"key":"task:3","state":"deleted","revision":1})
        )
        .is_err()
    );
    handle(&mut db,"chat",json!({"action":"start","thread":"t","task":3,"agent":"Логист","revision":1,"model":"x","message":"Private subject"})).unwrap();
    for phase in ["working", "question", "ready", "error"] {
        if phase != "working" {
            handle(
                &mut db,
                "chat",
                json!({"action":"finish","thread":"t","phase":phase}),
            )
            .unwrap();
        }
        let overview = handle(&mut db, "chat", json!({"action":"overview"})).unwrap();
        assert_eq!(overview["items"][0]["phase"], phase);
        let public = handle(&mut db, "work_board", json!({})).unwrap();
        assert_eq!(public["moves"][0]["state"], "pass");
        assert!(!public.to_string().contains("Private"));
    }
}

#[test]
fn star_selects_one_saved_agent_and_survives_edits_and_restart() -> Result<()> {
    let path = std::env::temp_dir().join(format!("zakaz-star-{}.sqlite", std::process::id()));
    let mut db = sqlite::Sqlite::open(path.to_str().unwrap())?;
    let list = handle(&mut db, "agents", json!({}))?;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["name"], "Главный");
    assert_eq!(list["items"][0]["main"], true);
    let main = json!({"name":"Главный","revision":1,"prompt":"Мои инструкции","model":"old"});
    let saved = handle(&mut db, "agent_save", main)?;
    db.0.execute("DROP TABLE main_agent", [])?;
    drop(db);
    let mut db = sqlite::Sqlite::open(path.to_str().unwrap())?;
    assert_eq!(
        handle(&mut db, "agent_get", json!({"name":"Главный"}))?,
        saved
    );
    let other =
        json!({"name":"Эксперт","revision":0,"prompt":"Проверь ТЗ","options":{"effort":"high"}});
    let mut other = handle(&mut db, "agent_save", other)?;
    for key in [
        json!({"name":"Эксперт","revision":0}),
        json!({"name":"Нет","revision":1}),
    ] {
        assert!(handle(&mut db, "agent_main", key).is_err());
    }
    handle(
        &mut db,
        "agent_main",
        json!({"name":"Эксперт","revision":1}),
    )?;
    other["prompt"] = json!("Новые инструкции");
    handle(&mut db, "agent_save", other)?;
    drop(db);
    let mut db = sqlite::Sqlite::open(path.to_str().unwrap())?;
    let list = handle(&mut db, "agents", json!({}))?;
    let selected: Vec<_> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["main"] == true)
        .collect();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0]["name"], "Эксперт");
    assert_eq!(selected[0]["options"]["effort"], "high");
    assert_eq!(selected[0]["revision"], 2);
    assert!(selected[0].get("prompt").is_none());
    drop(db);
    std::fs::remove_file(path)?;
    Ok(())
}
