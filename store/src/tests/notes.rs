use super::*;

#[test]
fn knowledge_entries_have_unique_latin_names_and_revision_checks() {
    let mut db = db();
    let base = json!({"revision":0,"title":" Бумага А4 ","description":" Доставка утром "});
    let saved = handle(&mut db, "knowledge_save", base.clone()).unwrap();
    assert_eq!(saved["code"], "bumaga-a4");
    assert_eq!(saved["title"], "Бумага А4");
    assert_eq!(saved["description"], "Доставка утром");
    let second = handle(&mut db, "knowledge_save", base).unwrap();
    assert_eq!(second["code"], "bumaga-a4-2");
    assert_ne!(saved["knowledge"], second["knowledge"]);

    let filtered = handle(&mut db, "knowledge_get", json!({"code":"BUMAGA-A4"})).unwrap();
    assert_eq!(filtered["items"], json!([saved]));
    let duplicate =
        json!({"revision":0,"code":"BUMAGA A4","title":"Бумага","description":"Доставка"});
    assert!(handle(&mut db, "knowledge_save", duplicate).is_err());
    let mut edit = saved.clone();
    edit["code"] = json!("Paper_A4");
    edit["description"] = json!("Приёмка утром");
    let renamed = handle(&mut db, "knowledge_save", edit.clone()).unwrap();
    assert_eq!(renamed["code"], "paper_a4");
    assert_eq!(renamed["knowledge"], saved["knowledge"]);
    assert_eq!(renamed["revision"], 2);
    assert!(handle(&mut db, "knowledge_save", edit).is_err());
    let old = handle(&mut db, "knowledge_get", json!({"code":"bumaga-a4"})).unwrap();
    assert_eq!(old["items"], json!([]));
    for i in 0..31 {
        handle(
            &mut db,
            "knowledge_save",
            json!({"revision":0,"title":format!("Расходники {i}"),"description":"Доставка"}),
        )
        .unwrap();
    }
    let matched = handle(
        &mut db,
        "knowledge_get",
        json!({"query":"БУМАГА paper_a4 ПРИЕМКА"}),
    )
    .unwrap();
    assert_eq!(matched["items"], json!([renamed]));
    assert!(matched["next_offset"].is_null());
    let first = handle(&mut db, "knowledge_get", json!({"query":"расходники"})).unwrap();
    assert_eq!(first["items"].as_array().unwrap().len(), 30);
    assert_eq!(first["next_offset"], 30);
    let last = handle(
        &mut db,
        "knowledge_get",
        json!({"query":"расходники","offset":30}),
    )
    .unwrap();
    assert_eq!(last["items"].as_array().unwrap().len(), 1);
    assert!(last["next_offset"].is_null());
}

#[test]
fn notes_support_search_scope_and_revisions() {
    let mut db = db();
    handle(&mut db, "card_save", card()).unwrap();
    handle(
        &mut db,
        "research_enqueue",
        json!({"profile":"office","id":"123"}),
    )
    .unwrap();
    let mut note =
        json!({"revision":0,"text":"Зелёная бумага","state":"later","reminder":"2028-02-29T12:30"});
    let timed = handle(&mut db, "note_save", note.clone()).unwrap();
    note["reminder"] = json!("2027-02-29T12:30");
    assert!(handle(&mut db, "note_save", note.clone()).is_err());
    note["reminder"] = Value::Null;
    let global = handle(&mut db, "note_save", note.clone()).unwrap();
    note["profile"] = json!("office");
    note["id"] = json!("123");
    let linked = handle(&mut db, "note_save", note.clone()).unwrap();

    let list = |db: &mut sqlite::Sqlite, op: &str, q: Value| {
        handle(db, op, q).unwrap()["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["note"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(list(&mut db, "notes_board", json!({})).len(), 3);
    assert_eq!(
        list(
            &mut db,
            "notes_search",
            json!({"query":"БУМАГА зелен","profile":"office","id":"123"})
        ),
        [
            linked["note"].clone(),
            global["note"].clone(),
            timed["note"].clone()
        ]
    );
    for q in [
        json!({"profile":"other","id":"123"}),
        json!({"profile":"office","id":"456"}),
    ] {
        assert_eq!(
            list(&mut db, "notes_search", q),
            [global["note"].clone(), timed["note"].clone()]
        );
    }
    assert!(handle(&mut db, "notes_search", json!({"private":true})).is_err());
    let mut event = json!({"profile":"office","id":"123","revision":1,"phase":"specs","note":"Состав","next_action":"Цены","used_notes":[999]});
    assert!(handle(&mut db, "research_update", event.clone()).is_err());
    event["used_notes"] = json!([timed["note"], linked["note"]]);
    handle(&mut db, "research_update", event).unwrap();
    note["note"] = linked["note"].clone();
    note["revision"] = linked["revision"].clone();
    note["state"] = json!("done");
    let moved = handle(&mut db, "note_save", note.clone()).unwrap();
    assert!(handle(&mut db, "note_save", note).is_err());
    assert!(handle(&mut db, "note_delete", linked).is_err());
    handle(&mut db, "note_delete", moved).unwrap();
    assert_eq!(
        list(&mut db, "notes_search", json!({})),
        [global["note"].clone(), timed["note"].clone()]
    );
}

#[test]
fn notes_can_be_reordered_and_moved_together_without_overwriting_edits() {
    let mut db = db();
    let reminder = "2028-03-01T17:00";
    let mut create = |text: &str, state: &str| {
        handle(
            &mut db,
            "note_save",
            json!({
                "revision":0,"text":text,"state":state,
                "reminder":(state=="later").then_some(reminder)
            }),
        )
        .unwrap()["note"]
            .as_i64()
            .unwrap()
    };
    let first = create("Первая", "later");
    let second = create("Вторая", "later");
    let third = create("Третья", "inbox");
    let move_one = |db: &mut sqlite::Sqlite, note, revision, before| {
        handle(
            db,
            "note_move",
            json!({
                "items":[{"note":note,"revision":revision}], "state":"later","before":before
            }),
        )
    };
    move_one(&mut db, first, 1, second).unwrap();
    move_one(&mut db, third, 1, second).unwrap();
    let all = handle(&mut db, "notes_board", json!({})).unwrap();
    let notes = all["items"].as_array().unwrap();
    assert_eq!(
        notes
            .iter()
            .map(|n| n["note"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        [first, third, second]
    );
    assert_eq!(notes[0]["reminder"], reminder);
    let items = json!([{"note":first,"revision":2},{"note":third,"revision":1}]);
    assert!(handle(&mut db, "note_move", json!({"items":items,"state":"inbox"})).is_err());
    assert_eq!(handle(&mut db, "notes_board", json!({})).unwrap(), all);
    let items = json!([{"note":first,"revision":2},{"note":third,"revision":2}]);
    handle(&mut db, "note_move", json!({"items":items,"state":"inbox"})).unwrap();
    let all = handle(&mut db, "notes_board", json!({})).unwrap();
    assert_eq!(all["items"][0]["state"], "inbox");
    assert!(all["items"][0]["reminder"].is_null());
}

#[test]
fn mcp_cannot_complete_or_remove_owner_questions_through_generic_note_commands() {
    let mut db = db();
    handle(&mut db, "card_save", card()).unwrap();
    let purchase = json!({"profile":"office", "id":"123"});
    handle(&mut db, "research_enqueue", purchase.clone()).unwrap();
    let question = handle_from(
        &mut db,
        "personal_task",
        json!({
            "profile":"office", "id":"123", "key":"qty", "text":"Количество?", "blocking":true
        }),
        "mcp",
    )
    .unwrap();
    let key = json!({"note":question["note"],"revision":1});
    let ordinary = handle_from(
        &mut db,
        "note_save",
        json!({"state":"inbox","revision":0,"text":"Рабочая заметка"}),
        "mcp",
    )
    .unwrap();
    for (op, args) in [
        (
            "note_save",
            json!({"note":key["note"],"state":"inbox","revision":1,"text":"Заменить"}),
        ),
        ("note_move", json!({"items":[ordinary,key],"state":"later"})),
        ("note_move", json!({"items":[ordinary],"state":"done"})),
        (
            "archive_note",
            json!({"note":key["note"],"revision":1,"archived":true}),
        ),
        ("note_delete", key.clone()),
    ] {
        assert!(handle_from(&mut db, op, args, "mcp").is_err(), "{op}");
    }
    assert_eq!(
        handle(&mut db, "research_get", purchase.clone()).unwrap()["waiting"],
        true
    );
    handle_from(
        &mut db,
        "note_move",
        json!({"items":[key],"state":"done"}),
        "ui",
    )
    .unwrap();
    assert_eq!(
        handle(&mut db, "research_get", purchase).unwrap()["waiting"],
        false
    );
    handle_from(&mut db, "note_delete", ordinary, "mcp").unwrap();
}
