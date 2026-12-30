use super::*;
fn study(db: &mut sqlite::Sqlite, id: &str) -> Value {
    let mut c = card();
    c["id"] = json!(id);
    c["url"] = json!(format!(
        "https://estore.gz-spb.ru/electronicshop/procedure/form/view/{id}/"
    ));
    handle(db, "card_save", c).unwrap();
    handle(db, "research_enqueue", json!({"profile":"office","id":id})).unwrap()
}
fn get(db: &mut sqlite::Sqlite) -> Value {
    handle(db, "research_get", json!({"profile":"office","id":"123"})).unwrap()
}
fn line() -> Value {
    json!({"profile":"office","id":"123","line":"a4","revision":0,"title":"Бумага","unit":"кг","quantity":"1.25","unit_kopecks":2000})
}
fn decide(db: &mut sqlite::Sqlite, action: &str) -> anyhow::Result<Value> {
    let r = get(db);
    handle(
        db,
        "tender_decide",
        json!({"profile":"office","id":"123","revision":r["revision"],"action":action,"reason":"Проверено"}),
    )
}

#[test]
fn negative_recommendation_keeps_the_tender_and_plan_active_until_the_owner_decides() {
    let mut db = db();
    study(&mut db, "123");
    let mut item = line();
    item["unit_kopecks"] = Value::Null;
    handle(&mut db, "tender_item", item).unwrap();
    let mut report = json!({"profile":"office","id":"123","revision":2,"phase":"not_recommended",
        "note":"Не участвовать. Срок доставки длиннее срока поставки.",
        "next_action":"Пересмотреть при переносе срока поставки.",
        "estimate":{"total":1,"priced":0,"bid_kopecks":6000,"cost_kopecks":100,"overhead_included":false}});
    assert!(handle_from(&mut db, "research_update", report.clone(), "mcp").is_err());
    report["risks"] = json!("Просрочка поставки");
    handle_from(&mut db, "research_update", report.clone(), "mcp").unwrap();
    assert!(handle_from(&mut db, "research_update", report, "mcp").is_err());
    let r = get(&mut db);
    assert_eq!(r["phase"], "not_recommended");
    assert_eq!(r["history"][0]["actor"]["kind"], "mcp");
    assert_eq!(r["history"][0]["risks"], "Просрочка поставки");
    assert_eq!(r["stage_change"]["stage"], "review");
    assert!(r["forecast"].is_null());
    assert_eq!(r["archived"], false);
    assert_eq!(r["waiting"], false);
    assert_eq!(r["personal_tasks"], json!([]));
    assert_eq!(r["related_purchases"][0]["plan"]["status"], "planned");
    let board = handle(&mut db, "research_board", json!({})).unwrap();
    assert_eq!(board["items"][0]["phase"], "not_recommended");
    assert_eq!(board["items"][0]["in_research"], true);
    assert_eq!(board["items"][0]["open_tasks"], 0);
    assert!(decide(&mut db, "approved").is_err());
    assert_eq!(decide(&mut db, "rejected").unwrap()["archived"], true);
    decide(&mut db, "restore").unwrap();
    assert_eq!(get(&mut db)["phase"], "checking");
    assert_eq!(
        get(&mut db)["related_purchases"][0]["plan"]["status"],
        "planned"
    );
}

#[test]
fn owner_can_override_negative_advice_only_with_a_complete_costed_plan() {
    let mut db = db();
    study(&mut db, "123");
    handle(&mut db, "tender_item", line()).unwrap();
    let mut report = json!({"profile":"office","id":"123","revision":2,"phase":"not_recommended",
        "note":"Слишком низкая рентабельность","risks":"Любая замена даст убыток",
        "next_action":"Пересмотреть при снижении цены",
        "estimate":{"total":1,"priced":1,"bid_kopecks":3020,"cost_kopecks":3000,"overhead_included":false}});
    handle(&mut db, "research_update", report.clone()).unwrap();
    assert!(decide(&mut db, "approved").is_err());
    report["revision"] = json!(3);
    report["estimate"]["overhead_included"] = json!(true);
    handle(&mut db, "research_update", report).unwrap();
    let r = decide(&mut db, "approved").unwrap();
    assert_eq!(r["workflow"], "approved");
    assert_eq!(r["history"][1]["phase"], "not_recommended");
    assert_eq!(r["followup"], "package");
}

#[test]
fn changing_the_plan_reopens_a_negative_recommendation_even_without_an_estimate() {
    let mut db = db();
    study(&mut db, "123");
    handle(
        &mut db,
        "research_update",
        json!({"profile":"office","id":"123","revision":1,
        "phase":"not_recommended","note":"Товар снят с производства","risks":"Срыв поставки",
        "next_action":"Пересмотреть при наличии аналога"}),
    )
    .unwrap();
    handle(&mut db, "tender_item", line()).unwrap();
    let r = get(&mut db);
    assert_eq!(r["phase"], "pricing");
    assert_eq!(r["history"][1]["phase"], "not_recommended");
}

#[test]
fn agents_cannot_turn_research_into_a_refusal_or_a_task_to_close_it() {
    let mut db = db();
    study(&mut db, "123");
    for action in ["unviable", "rejected", "archived", "cancelled", "expired"] {
        let req = json!({"profile":"office","id":"123","revision":1,"action":action,"reason":"Нет в наличии"});
        assert!(
            handle_from(&mut db, "tender_decide", req, "mcp/writer").is_err(),
            "{action}"
        );
    }
    let mut task = json!({"profile":"office","id":"123","key":"check","blocking":true});
    for text in [
        "Оформите в «Исследованиях» отказ и архивируйте карточку",
        "До 12:00 закройте исследование как нецелесообразное",
        "Оформить отказ от участия",
        "Оформите в «Исследованиях» отказ по карточке",
        "Отменить задачу исследования",
        "Отказаться от участия в тендере",
        "Принять решение об участии",
        "Повторить research_decline вручную",
    ] {
        task["text"] = json!(text);
        assert!(
            handle_from(&mut db, "personal_task", task.clone(), "mcp").is_err(),
            "{text}"
        );
    }
    assert_eq!(get(&mut db)["waiting"], false);
    assert_eq!(get(&mut db)["events"], json!([]));
    task["text"] = json!("Связаться с заказчиком и уточнить размеры жилетов");
    task["reason"] = json!("Иначе возможен отказ в приёмке");
    handle_from(&mut db, "personal_task", task, "mcp").unwrap();
    assert_eq!(get(&mut db)["waiting"], true);
}

#[test]
fn practical_owner_actions_and_manual_tasks_stay_available() {
    let mut db = db();
    study(&mut db, "123");
    for (key, text) in [
        ("doc", "Дополнить документ и добавить его в архив заявки"),
        ("prices", "Проверить, не изменились ли цены"),
        ("links", "Собрать ссылки на закупку материалов"),
    ] {
        handle_from(
            &mut db,
            "personal_task",
            json!({"profile":"office","id":"123","key":key,"text":text}),
            "mcp",
        )
        .unwrap();
    }
    handle_from(
        &mut db,
        "personal_task",
        json!({"profile":"office","id":"123","key":"mine","text":"Закрыть исследование"}),
        "ui",
    )
    .unwrap();
    assert_eq!(get(&mut db)["open_tasks"], 4);
    assert_eq!(get(&mut db)["waiting"], false);
}

#[test]
fn declining_a_tender_attributes_the_card_and_decision_to_the_owner() {
    let mut db = db();
    let r = study(&mut db, "123");
    let rejected = handle_from(
        &mut db, "tender_decide",
        json!({"profile":"office","id":"123","revision":r["revision"],"action":"unviable","reason":"Превышен бюджет"}),
        "ui",
    ).unwrap();
    assert_eq!(rejected["stage_change"]["stage"], "skipped");
    assert_eq!(rejected["stage_change"]["actor"]["kind"], "ui");
    assert_eq!(
        rejected["history"][0]["actor"],
        rejected["stage_change"]["actor"]
    );
    assert_eq!(rejected["history"][0]["reason"], "Превышен бюджет");
}

#[test]
fn workflow_owner_approval_cost_changes_and_order_gate() {
    let mut db = db();
    study(&mut db, "123");
    let saved = handle(&mut db, "tender_item", line()).unwrap();
    assert_eq!(saved["price_kopecks"], 2500);
    assert!(handle(&mut db, "tender_item", line()).is_err());
    assert_eq!(
        get(&mut db)["related_purchases"].as_array().unwrap().len(),
        1
    );
    assert!(decide(&mut db, "approved").is_err());
    let mut update = json!({"profile":"office","id":"123","revision":get(&mut db)["revision"],"phase":"ready","note":"Смета","estimate":{"total":1,"priced":1,"bid_kopecks":6000,"cost_kopecks":3000,"overhead_included":true}});
    let r = handle(&mut db, "research_update", update.clone()).unwrap();
    assert_eq!(r["forecast"]["roi"], 100.0);
    let mut edit = line();
    edit["revision"] = json!(1);
    edit["unit_kopecks"] = json!(4400);
    handle(&mut db, "tender_item", edit.clone()).unwrap();
    let revised = get(&mut db);
    assert_eq!(revised["forecast"]["profit_kopecks"], 0);
    assert!(
        handle(
            &mut db,
            "tender_decide",
            json!({"profile":"office","id":"123","revision":r["revision"],"action":"approved"})
        )
        .is_err()
    );
    let mut fake = card();
    fake["revision"] = json!(1);
    fake["stage"] = json!("won");
    assert!(handle(&mut db, "card_save", fake).is_err());
    let mut order = json!({"profile":"office","id":"123","related":saved["id"],"revision":2,"status":"ordered"});
    assert!(handle(&mut db, "order_status", order.clone()).is_err());
    decide(&mut db, "approved").unwrap();
    assert!(handle(&mut db, "order_status", order.clone()).is_err());
    assert!(decide(&mut db, "won").is_err());
    decide(&mut db, "submitted").unwrap();
    decide(&mut db, "won").unwrap();
    handle(&mut db, "order_status", order.clone()).unwrap();
    order["revision"] = json!(3);
    order["status"] = json!("received");
    handle(&mut db, "order_status", order).unwrap();
    assert_eq!(
        get(&mut db)["related_purchases"][0]["plan"]["status"],
        "received"
    );
    update["revision"] = get(&mut db)["revision"].clone();
    assert!(handle(&mut db, "research_update", update).is_err());
}

#[test]
fn workflow_archive_cancels_only_exclusive_work_and_blocks_late_writes() {
    let mut db = db();
    study(&mut db, "123");
    study(&mut db, "456");
    let saved = handle(&mut db, "tender_item", line()).unwrap();
    let task = json!({"profile":"office","id":"123","key":"check","text":"Уточнить цену","priority":"high","blocking":true});
    let first = handle(&mut db, "personal_task", task.clone()).unwrap();
    assert_eq!(
        handle(&mut db, "personal_task", task.clone()).unwrap()["note"],
        first["note"]
    );
    handle(&mut db,"note_save",json!({"revision":0,"text":"Общая задача","state":"inbox","purchases":[{"id":"123","profile":"office"},{"id":"456","profile":"office"}]})).unwrap();
    decide(&mut db, "rejected").unwrap();
    let r = get(&mut db);
    assert_eq!(r["archived"], true);
    assert_eq!(r["related_purchases"][0]["plan"]["status"], "cancelled");
    assert_eq!(
        handle(&mut db, "notes_board", json!({})).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        handle(
            &mut db,
            "workspace_search",
            json!({"kind":"purchases","on_purchases_board":true})
        )
        .unwrap()["purchases"]["items"],
        json!([])
    );
    assert!(handle(&mut db, "personal_task", task).is_err());
    assert!(
        handle(
            &mut db,
            "research_enqueue",
            json!({"profile":"office","id":"123"})
        )
        .is_err()
    );
    assert!(handle(&mut db,"research_update",json!({"profile":"office","id":"123","revision":r["revision"],"phase":"pricing","note":"Поздний ответ","next_action":"Проверить"})).is_err());
    decide(&mut db, "restore").unwrap();
    assert_eq!(get(&mut db)["related_purchases"][0]["id"], saved["id"]);
    assert_eq!(
        handle(&mut db, "notes_board", json!({})).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn independently_archived_work_survives_parent_restore() {
    let mut db = db();
    study(&mut db, "123");
    handle(
        &mut db,
        "link",
        json!({"task":8,"profile":"office","id":"123"}),
    )
    .unwrap();
    handle(
        &mut db,
        "purchase_board_add",
        json!({"profile":"office","id":"123","project":"pens"}),
    )
    .unwrap();
    let mut plan = line();
    plan["title"] = json!("Картридж");
    let saved = handle(&mut db, "tender_item", plan).unwrap();
    handle(
        &mut db,
        "link",
        json!({"task":9,"profile":"office","id":saved["id"]}),
    )
    .unwrap();
    for q in ["№123", "Бумага"] {
        let hits = handle(
            &mut db,
            "workspace_search",
            json!({"kind":"purchases","query":q,"on_purchases_board":true}),
        )
        .unwrap();
        assert_eq!(hits["purchases"]["items"][0]["id"], saved["id"]);
    }
    let n=handle(&mut db,"personal_task",json!({"profile":"office","id":"123","key":"check","text":"Получить ответ","blocking":true})).unwrap();
    assert_eq!(get(&mut db)["waiting"], true);
    handle(
        &mut db,
        "archive_note",
        json!({"note":n["note"],"revision":1,"archived":true}),
    )
    .unwrap();
    for (task, board) in [(9, "zakupki"), (8, "pens")] {
        handle(
            &mut db,
            "archive_task",
            json!({"task":task,"project":board,"title":"Задача","archived":true}),
        )
        .unwrap();
    }
    for step in ["before", "archived", "restore"] {
        if step != "before" {
            decide(&mut db, step).unwrap();
        }
        let r = get(&mut db);
        assert_eq!(r["archived"], step == "archived");
        assert_eq!(r["waiting"], false);
        assert_eq!(r["personal_tasks"][0]["archived"], 1);
        assert_eq!(r["placements"][0]["archived"], 1);
        assert_eq!(r["related_purchases"][0]["archived"], true);
        assert_eq!(r["related_purchases"][0]["price_kopecks"], 2500);
        assert_eq!(
            handle(&mut db, "archive_list", json!({})).unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
    assert_eq!(get(&mut db)["links"][0]["task"], 8);
    handle(
        &mut db,
        "archive_task",
        json!({"task":9,"project":"zakupki","archived":false}),
    )
    .unwrap();
    assert_eq!(get(&mut db)["related_purchases"][0]["archived"], false);
}
#[test]
fn only_last_blocking_answer_wakes_a_study_once() {
    let mut db = db();
    study(&mut db, "123");
    handle(
        &mut db,
        "link",
        json!({"task":8,"profile":"office","id":"123"}),
    )
    .unwrap();
    let mut ids = vec![];
    for key in ["one", "two"] {
        let n = handle(
            &mut db,
            "personal_task",
            json!({"profile":"office","id":"123","key":key,"text":"Уточнить срок","blocking":true}),
        )
        .unwrap();
        ids.push(n["note"].clone());
    }
    for (i, id) in ids.into_iter().enumerate() {
        handle(
            &mut db,
            "note_move",
            json!({"items":[{"note":id,"revision":1}],"state":"done"}),
        )
        .unwrap();
        let jobs = handle(&mut db, "tender_followups", json!({})).unwrap();
        assert_eq!(jobs["items"].as_array().unwrap().len(), i);
        if i == 1 {
            assert_eq!(jobs["items"][0]["task"], 8);
            handle(
                &mut db,
                "tender_followups",
                json!({"serial":jobs["items"][0]["serial"]}),
            )
            .unwrap();
        }
    }
    assert_eq!(
        handle(&mut db, "tender_followups", json!({})).unwrap()["items"],
        json!([])
    );
}

#[test]
fn owner_approval_schedules_a_package_and_keeps_the_same_task_after_transfer() {
    let mut db = db();
    study(&mut db, "123");
    handle(
        &mut db,
        "link",
        json!({"task":8,"profile":"office","id":"123"}),
    )
    .unwrap();
    handle(&mut db, "tender_item", line()).unwrap();
    let request = json!({"profile":"office","id":"123","revision":2,"phase":"ready","note":"Смета","estimate":{"total":1,"priced":1,"bid_kopecks":6000,"cost_kopecks":3000,"overhead_included":true}});
    handle(&mut db, "research_update", request).unwrap();
    let mut pack = json!({"profile":"office","id":"123","revision":3,"draft":"Черновик оферты","documents":[]});
    assert!(handle(&mut db, "bid_package", pack.clone()).is_err());
    let approved = decide(&mut db, "approved").unwrap();
    assert_eq!(
        handle(&mut db, "tender_followups", json!({})).unwrap()["items"][0]["reason"],
        "package"
    );
    assert_eq!(
        approved["related_purchases"][0]["plan"]["status"],
        "waiting"
    );
    let board = handle(
        &mut db,
        "workspace_search",
        json!({"kind":"purchases","on_purchases_board":true}),
    )
    .unwrap();
    assert_eq!(board["purchases"]["items"].as_array().unwrap().len(), 1);
    pack["revision"] = approved["revision"].clone();
    handle(&mut db, "bid_package", pack).unwrap();
    handle(
        &mut db,
        "purchase_board_add",
        json!({"profile":"office","id":"123","project":"pens","move_from_research":true}),
    )
    .unwrap();
    let transferred = get(&mut db);
    assert_eq!(transferred["events"][0]["kind"], "transfer");
    assert_eq!(transferred["events"][0]["detail"], "pens");
    assert_eq!(transferred["destination"], "pens");
    assert_eq!(transferred["placements"][0]["task"], 8);
    assert_eq!(transferred["package"]["draft"], "Черновик оферты");
    let recheck = decide(&mut db, "revisit").unwrap();
    assert!(recheck["destination"].is_null());
    assert!(recheck["package"].is_null());
    assert_eq!(recheck["phase"], "checking");
}
#[test]
fn experience_is_appended_once_and_only_related_chats_are_considered() {
    let mut db = db();
    study(&mut db, "123");
    study(&mut db, "456");
    handle(
        &mut db,
        "link",
        json!({"task":8,"profile":"office","id":"456"}),
    )
    .unwrap();
    handle(&mut db,"chat",json!({"action":"start","task":8,"agent":"Главный","revision":1,"model":"test","thread":"paper","message":"Бумага поставляется пачками"})).unwrap();
    let q = json!({"profile":"office","id":"123","query":"бумага"});
    let matches = handle(&mut db, "similar_chats", q).unwrap();
    assert_eq!(matches["items"][0]["id"], "456");
    assert!(
        handle(
            &mut db,
            "similar_chats",
            json!({"profile":"office","id":"123","query":"ремонт"})
        )
        .is_err()
    );
    let entry = json!({"profile":"office","id":"123","topic":"paper","title":"Бумага","text":"Проверять размер пачки"});
    for _ in 0..2 {
        handle(&mut db, "knowledge_append", entry.clone()).unwrap();
    }
    let data = handle(&mut db, "knowledge_get", json!({"code":"experience-paper"})).unwrap();
    assert_eq!(data.to_string().matches("размер пачки").count(), 1);
}

#[test]
fn legacy_skip_is_visible_in_archives_until_owner_reopens_it() {
    let mut db = db();
    let mut c = card();
    c["stage"] = json!("skipped");
    c["url"] = json!("https://estore.gz-spb.ru/electronicshop/procedure/form/view/867993/");
    handle(&mut db, "card_save", c).unwrap();
    handle(
        &mut db,
        "research_enqueue",
        json!({"profile":"office","id":"123"}),
    )
    .unwrap();
    assert_eq!(get(&mut db)["archived"], true);
    assert_eq!(get(&mut db)["workflow"], "rejected");
    assert_eq!(
        handle(&mut db, "feed_read", json!({})).unwrap()["excluded"][0]["id"],
        "867993"
    );
    let r = decide(&mut db, "restore").unwrap();
    assert_eq!(r["archived"], false);
    assert_eq!(r["workflow"], "research");
    assert_eq!(
        handle(&mut db, "feed_read", json!({})).unwrap()["excluded_count"],
        0
    );
}

#[test]
fn dragging_a_study_keeps_the_contract_and_restores_its_children() {
    let mut db = db();
    study(&mut db, "123");
    handle(&mut db, "tender_item", line()).unwrap();
    let n = handle(
        &mut db,
        "personal_task",
        json!({"profile":"office","id":"123","key":"check","text":"Уточнить детали"}),
    )
    .unwrap();
    let move_to = |db: &mut sqlite::Sqlite, column: &str| {
        let r = get(db);
        handle(
            db,
            "tender_decide",
            json!({"profile":"office","id":"123","revision":r["revision"],"action":"move","column":column}),
        )
    };
    let start = get(&mut db);
    for col in ["doing", "review", "transferred", "done", "todo"] {
        let r = move_to(&mut db, col).unwrap();
        assert_eq!(r["column"], col);
        assert_eq!(r["revision"], start["revision"]);
        assert_eq!(r["purchase_stage"], start["purchase_stage"]);
    }
    assert!(move_to(&mut db, "approved").is_err());
    let archived = decide(&mut db, "archived").unwrap();
    assert_eq!(archived["archived"], true);
    let note_move = json!({"items":[{"note":n["note"],"revision":1}],"state":"later"});
    assert!(handle(&mut db, "note_move", note_move.clone()).is_err());
    let r = move_to(&mut db, "doing").unwrap();
    assert_eq!(r["column"], "doing");
    assert_eq!(r["archived"], false);
    assert_eq!(r["related_purchases"][0]["archived"], false);
    assert_eq!(r["personal_tasks"][0]["archived"], 0);
    handle(
        &mut db,
        "archive_note",
        json!({"note":n["note"],"revision":1,"archived":true}),
    )
    .unwrap();
    let mut note_move = note_move;
    note_move["items"][0]["revision"] = json!(2);
    handle(&mut db, "note_move", note_move).unwrap();
    assert_eq!(get(&mut db)["personal_tasks"][0]["archived"], 0);
    let updated=handle(&mut db,"research_update",json!({"profile":"office","id":"123","revision":r["revision"],"phase":"checking","note":"Проверены сроки","next_action":"Уточнить цену"})).unwrap();
    assert!(updated["column"].is_null());
    assert!(get(&mut db)["column"].is_null());
}

#[test]
fn trace_keeps_the_question_answer_and_failed_restart_with_the_study() {
    let mut db = db();
    study(&mut db, "123");
    handle(
        &mut db,
        "link",
        json!({"task":8,"profile":"office","id":"123"}),
    )
    .unwrap();
    let question = json!({"profile":"office","id":"123","key":"clarify","text":"Уточнить срок","blocking":true});
    let n = handle(&mut db, "personal_task", question.clone()).unwrap();
    handle(&mut db, "personal_task", question).unwrap();
    assert_eq!(get(&mut db)["events"].as_array().unwrap().len(), 1);
    handle(
        &mut db,
        "note_move",
        json!({"items":[{"note":n["note"],"revision":1}],"state":"done"}),
    )
    .unwrap();
    assert_eq!(get(&mut db)["followup"], "answer");
    let job = handle(&mut db, "tender_followups", json!({})).unwrap();
    handle(
        &mut db,
        "tender_followups",
        json!({"serial":job["items"][0]["serial"],"error":"Нет агента"}),
    )
    .unwrap();
    let r = get(&mut db);
    assert_eq!(r["last_event"], r["events"][0]["seq"]);
    assert_eq!(r["events"][0]["detail"], "Нет агента");
    assert_eq!(r["events"][1]["kind"], "answer");
    assert_eq!(r["events"][2]["kind"], "question");
    assert_eq!(r["events"][2]["note"], n["note"]);
    assert_eq!(r["events"][2]["revision"], 1);
    assert_eq!(r["followup_error"], "Нет агента");
    assert!(r["followup"].is_null());
    study(&mut db, "124");
    let other = handle(
        &mut db,
        "research_get",
        json!({"profile":"office","id":"124"}),
    )
    .unwrap();
    assert_eq!(other["events"], json!([]));
}

#[test]
fn initial_start_error_is_visible_until_the_agent_retries() {
    let mut db = db();
    study(&mut db, "123");
    handle(
        &mut db,
        "link",
        json!({"task":8,"profile":"office","id":"123"}),
    )
    .unwrap();
    let failed =
        json!({"profile":"office","id":"123","revision":1,"error":"Выберите главного агента"});
    for _ in 0..2 {
        handle(&mut db, "tender_start_error", failed.clone()).unwrap();
    }
    assert_eq!(get(&mut db)["followup_error"], failed["error"]);
    assert_eq!(get(&mut db)["events"].as_array().unwrap().len(), 1);
    assert_eq!(
        handle(&mut db, "tender_followups", json!({})).unwrap()["items"],
        json!([])
    );
    handle(&mut db,"chat",json!({"action":"start","thread":"retry","task":8,"agent":"Главный","revision":1,"model":"test","message":"Проверить"})).unwrap();
    let r = get(&mut db);
    assert!(r["followup_error"].is_null());
    assert_eq!(r["events"][0]["kind"], "working");
    assert_eq!(r["events"][1]["kind"], "error");
}

#[test]
fn agent_can_reprice_a_specified_item_without_losing_owner_requirements() {
    let mut db = db();
    study(&mut db, "123");
    let mut input = line();
    input["parameters"] =
        json!([{"name":"Формат","value":"А4"},{"name":"Плотность","value":"80 г/м²"}]);
    input["spec_url"] = json!("https://example.org/spec");
    input["unit_kopecks"] = Value::Null;
    let first = handle(&mut db, "tender_item", input.clone()).unwrap();
    assert!(first["price_kopecks"].is_null());
    let mut offer = line();
    offer["revision"] = first["revision"].clone();
    offer["supplier"] = json!("Бумажник");
    offer["url"] = json!("https://example.org/product");
    let updated = handle_from(&mut db, "tender_item", offer, "mcp").unwrap();
    assert_eq!(updated["id"], first["id"]);
    let all = get(&mut db);
    let item = &all["related_purchases"][0];
    assert_eq!(all["related_purchases"].as_array().unwrap().len(), 1);
    assert_eq!(item["plan"]["parameters"], input["parameters"]);
    assert_eq!(item["plan"]["spec_url"], input["spec_url"]);
    assert_eq!(item["url"], "https://example.org/product");
    assert_eq!(item["price_kopecks"], 2500);
    let found = handle(
        &mut db,
        "workspace_search",
        json!({"profile":"office","query":"бумажник плотность 80","kind":"purchases"}),
    )
    .unwrap();
    assert_eq!(found["purchases"]["items"][0]["id"], first["id"]);
    input["revision"] = updated["revision"].clone();
    input["parameters"][0]["value"] = json!("  ");
    assert!(handle(&mut db, "tender_item", input.clone()).is_err());
    input["parameters"] = json!([]);
    input["spec_url"] = Value::Null;
    let cleared = handle(&mut db, "tender_item", input).unwrap();
    assert_eq!(cleared["plan"]["parameters"], json!([]));
    assert!(cleared["plan"]["spec_url"].is_null());
}

#[test]
fn independent_purchase_uses_the_same_quantity_rounding_as_the_plan() {
    let mut db = db();
    let mut input = card();
    input["stage"] = json!("planned");
    input["price_kopecks"] = json!(1000);
    input["product"] = json!({"quantity":"1,5","unit":"кг","unit_kopecks":101,
        "supplier":"Поставщик","parameters":[{"name":"Цвет","value":"Белый"}]});
    let saved = handle(&mut db, "card_save", input).unwrap();
    assert_eq!(saved["price_kopecks"], 152);
    let found = handle(
        &mut db,
        "workspace_search",
        json!({"profile":"office","query":"белый поставщик","kind":"purchases"}),
    )
    .unwrap();
    let item = &found["purchases"]["items"][0];
    assert_eq!(item["product"]["unit_kopecks"], 101);
    assert_eq!(item["price_kopecks"], 152);
}

#[test]
fn personal_task_explains_the_reason_and_tracks_only_its_own_specialist() {
    let mut db = db();
    study(&mut db, "123");
    study(&mut db, "456");
    handle(
        &mut db,
        "link",
        json!({"task":8,"profile":"office","id":"123"}),
    )
    .unwrap();
    handle(&mut db,"chat",json!({"action":"start","thread":"a","task":8,"agent":"Главный","revision":1,"model":"x","message":"Вопрос"})).unwrap();
    handle_from(&mut db,"personal_task",json!({"profile":"office","id":"123","key":"deadline","text":"Уточните срок","reason":"Поставка до пятницы"}),"mcp").unwrap();
    let list = handle(&mut db, "notes_board", json!({})).unwrap();
    let task = &list["items"][0];
    assert_eq!(task["reason"], "Поставка до пятницы");
    assert_eq!(task["tender_id"], "123");
    assert_eq!(task["actor"]["kind"], "mcp");
    assert_eq!(get(&mut db)["personal_tasks"][0]["reason"], task["reason"]);
    for (event, status) in [
        ("Поручение передано агенту «Закупщик»", "started"),
        (
            "Агент «Закупщик» передал результат. Главный проверяет выводы.",
            "returned",
        ),
    ] {
        handle(
            &mut db,
            "chat",
            json!({"action":"append","thread":"a","role":"event","message":event}),
        )
        .unwrap();
        let steps = get(&mut db)["specialists"].clone();
        assert_eq!(steps.as_array().unwrap().len(), 1);
        assert_eq!(steps[0]["name"], "Закупщик");
        assert_eq!(steps[0]["status"], status);
        assert_eq!(steps[0]["thread"], "a");
        assert!(steps[0].get("message").is_none());
    }
    let other = handle(
        &mut db,
        "research_get",
        json!({"profile":"office","id":"456"}),
    )
    .unwrap();
    assert_eq!(other["specialists"], json!([]));
}
