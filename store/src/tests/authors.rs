use super::*;

#[test]
fn stage_author_survives_later_edits_and_legacy_history_stays_unknown() {
    let mut db = db();
    let key = json!({"profile":"office","id":"123"});
    let mut item = handle(&mut db, "card_save", card()).unwrap();
    item["stage"] = json!("skipped");
    let mut saved = handle_from(&mut db, "card_save", item.clone(), "ui").unwrap();
    assert!(handle_from(&mut db, "card_save", item, "mcp").is_err());
    saved["title"] = json!("Бумага А4");
    handle_from(&mut db, "card_save", saved, "mcp").unwrap();
    let history = handle(&mut db, "card_history", key.clone()).unwrap();
    let changes = &history["changes"];
    assert_eq!(changes.as_array().unwrap().len(), 3);
    assert_eq!(changes[0]["actor"]["kind"], "mcp");
    assert_eq!(changes[1]["actor"]["kind"], "ui");
    assert_eq!(changes[1]["previous_stage"], "review");
    assert_eq!(changes[1]["stage"], "skipped");
    assert_eq!(changes[1]["recorded_at"], history["items"][1]["recorded_at"]);
    assert!(changes[2]["actor"].is_null());
    assert!(history["items"][0].get("actor").is_none());
    handle_from(&mut db, "research_enqueue", key.clone(), "ui").unwrap();
    let board = handle(&mut db, "research_board", json!({})).unwrap();
    assert_eq!(board["items"][0]["stage_change"], changes[1]);
    let study = handle(&mut db, "research_get", key).unwrap();
    assert_eq!(study["stage_change"], changes[1]);
}

#[test]
fn only_a_live_turn_identifies_the_agent_and_the_reference_is_never_returned() {
    let mut db = db();
    let key = json!({"profile":"office","id":"123"});
    handle_from(&mut db, "card_save", card(), "ui").unwrap();
    handle_from(&mut db, "research_enqueue", key.clone(), "ui").unwrap();
    handle(&mut db, "chat", json!({"action":"start","thread":"a","writer":"run-a",
        "agent":"Сметчик","model":"test","revision":1,"message":"Сверить цены"})).unwrap();
    let update = |revision| json!({"profile":"office","id":"123","revision":revision,
        "phase":"pricing","note":"Оценка","next_action":"Проверка"});
    handle_from(&mut db, "research_update", update(1), "mcp/run-a").unwrap();
    handle(&mut db, "chat", json!({"action":"finish","thread":"a","phase":"ready"})).unwrap();
    handle(&mut db, "chat", json!({"action":"append","thread":"a","writer":"run-b",
        "role":"user","message":"Продолжить"})).unwrap();
    handle_from(&mut db, "research_update", update(2), "mcp/run-a").unwrap();
    handle_from(&mut db, "research_update", update(3), "mcp/run-b").unwrap();
    let study = handle(&mut db, "research_get", key).unwrap();
    let entries = &study["history"];
    assert_eq!(entries[0]["actor"], json!({"kind":"agent","name":"Сметчик"}));
    assert_eq!(entries[1]["actor"]["kind"], "mcp");
    assert_eq!(entries[2]["actor"], entries[0]["actor"]);
    assert_eq!(entries[3]["actor"]["kind"], "ui");
    assert!(!study.to_string().contains("run-"));
}
