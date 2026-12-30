use super::*;

#[test]
fn stale_updates_cannot_overwrite_results() {
    let mut db = db();
    let mut c = handle(&mut db, "card_save", card()).unwrap();
    assert_eq!(c["revision"], 1);
    let stale = c.clone();
    c["stage"] = json!("completed");
    assert!(handle(&mut db, "card_save", c.clone()).is_err());
    c["result"] = json!({"summary":"Доставлено","cost_kopecks":100,"revenue_kopecks":160});
    let mut completed = handle(&mut db, "card_save", c).unwrap();
    assert_eq!(completed["revision"], 2);
    completed["result"]["cost_kopecks"] = json!(110);
    handle(&mut db, "card_save", completed).unwrap();
    assert!(matches!(
        handle(&mut db, "card_save", stale)
            .unwrap_err()
            .downcast_ref::<Fault>(),
        Some(Fault::Conflict)
    ));
    let list = handle(
        &mut db,
        "board",
        json!({"profile":"office","stage":"completed"}),
    )
    .unwrap();
    assert_eq!(list["items"][0]["result"]["cost_kopecks"], 110);
    for query in [
        json!({"profile":"other"}),
        json!({"profile":"office","stage":"review"}),
    ] {
        assert_eq!(handle(&mut db, "board", query).unwrap()["items"], json!([]));
    }
    let hist = handle(
        &mut db,
        "card_history",
        json!({"id":"123","profile":"office"}),
    )
    .unwrap();
    assert_eq!(hist["items"].as_array().unwrap().len(), 3);
    assert_eq!(hist["items"][1]["result"]["cost_kopecks"], 100);
}

#[test]
fn prices_and_feedback_use_the_workspace() {
    let mut db = db();
    let item =
        json!({"sku":"A","unit":"шт","unit_kopecks":10001,"as_of":"2026-06-30","name":"Ручка"});
    assert!(handle(&mut db, "price_upsert", json!({"items":[item,item]})).is_err());
    handle(&mut db, "price_upsert", json!({"items":[item]})).unwrap();
    handle(
        &mut db,
        "feedback_add",
        json!({"id":"123","decision":"skip","note":"Сроки"}),
    )
    .unwrap();
    for op in ["price_list", "feedback_list"] {
        assert_eq!(
            handle(&mut db, op, json!({})).unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
}

#[test]
fn links_are_data_only() {
    let mut db = db();
    for url in [
        "javascript:alert(1)",
        "file:///data/db",
        "https://user:pwd@example.org",
    ] {
        let mut c = card();
        c["url"] = json!(url);
        assert!(handle(&mut db, "card_save", c).is_err())
    }
}

#[test]
fn share_roles_and_link_one_card() {
    let mut db = db();
    let a = json!({"name":"Снабженец","prompt":"Сверь цены","revision":0});
    let mut saved = handle(&mut db, "role_save", a.clone()).unwrap();
    assert!(handle(&mut db, "role_save", a).is_err());
    saved["prompt"] = json!("Сверь сроки");
    assert_eq!(handle(&mut db, "role_save", saved).unwrap()["revision"], 2);
    assert_eq!(
        handle(&mut db, "roles", json!({})).unwrap()["items"][0]["prompt"],
        "Сверь сроки"
    );
    handle(
        &mut db,
        "view_save",
        json!({"name":"Проблемы","query":"tag:нет-цены","revision":0}),
    )
    .unwrap();
    handle(&mut db, "card_save", card()).unwrap();
    let link = json!({"task":8,"id":"123","profile":"office"});
    handle(&mut db, "link", link.clone()).unwrap();
    assert!(handle(&mut db, "link", link.clone()).is_err());
    handle(&mut db, "run_record", json!({"task":8,"output":"Тест"})).unwrap();
    let v = handle(&mut db, "task_context", json!({"task":8})).unwrap();
    assert_eq!(v["runs"][0]["output"], "Тест");
    assert_eq!(v["card"]["id"], "123");
    assert_eq!(v["card"]["revision"], 1);
}

#[test]
fn fresh_workspace_only_has_the_main_agent_and_rejects_other_schemas() {
    let path = std::env::temp_dir().join(format!("zakaz-fresh-{}.sqlite", std::process::id()));
    for _ in 0..2 {
        let mut db = sqlite::Sqlite::open(path.to_str().unwrap()).unwrap();
        assert_eq!(
            handle(&mut db, "board", json!({})).unwrap()["items"],
            json!([])
        );
        assert!(
            db.inventory().unwrap()["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|area| area["count"].as_i64().unwrap_or_default()
                    == i64::from(area["key"] == "agents"))
        );
        assert!(handle(&mut db, "feed_read", json!({})).unwrap()["data"].is_null());
    }
    for version in [0, 10, 15, 16, 18] {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", version).unwrap();
        drop(conn);
        assert!(sqlite::Sqlite::open(path.to_str().unwrap()).is_err());
        let conn = rusqlite::Connection::open(&path).unwrap();
        assert_eq!(
            conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))
                .unwrap(),
            version
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_standalone_purchase_can_be_linked_and_detached_without_changing_the_journal() {
    let mut db = db();
    handle(&mut db, "card_save", card()).unwrap();
    let research = json!({"profile":"office","id":"123"});
    handle(&mut db, "research_enqueue", research.clone()).unwrap();
    let standalone = json!({"profile":"office","id":"manual-paper","title":"Бумага со склада","url":"",
        "stage":"planned","revision":0,"decision":"Забрать со склада","price_kopecks":17950,"delivery_date":"2027-01-15"});
    let mut saved = handle(&mut db, "card_save", standalone).unwrap();
    let search = handle(
        &mut db,
        "workspace_search",
        json!({"kind":"purchases","on_purchases_board":true}),
    )
    .unwrap();
    assert_eq!(search["purchases"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(search["purchases"]["items"][0]["id"], "manual-paper");
    let link = json!({"profile":"office","id":"123","related":"manual-paper","linked":true});
    for _ in 0..2 {
        handle(&mut db, "research_link", link.clone()).unwrap();
    }
    assert!(
        handle(
            &mut db,
            "research_link",
            json!({"profile":"office","id":"123","related":"123","linked":true})
        )
        .is_err()
    );
    saved["price_kopecks"] = json!(19000);
    handle(&mut db, "card_save", saved).unwrap();
    let updated = handle(&mut db, "research_get", research.clone()).unwrap();
    assert_eq!(updated["history"].as_array().unwrap().len(), 1);
    assert_eq!(updated["related_purchases"].as_array().unwrap().len(), 1);
    assert_eq!(updated["related_purchases"][0]["price_kopecks"], 19000);
    let board = handle(&mut db, "research_board", json!({})).unwrap();
    let row = &board["items"][0];
    assert_eq!(row["related_count"], 1);
    assert_eq!(row["purchase_revision"], 1);
    assert_eq!(
        row["has_decision"],
        !card()["decision"].as_str().unwrap_or("").is_empty()
    );
    assert!(updated.get("purchase_revision").is_none());
    assert_eq!(
        updated["related_purchases"][0]["delivery_date"],
        "2027-01-15"
    );
    let mut unlink = link;
    unlink["linked"] = json!(false);
    handle(&mut db, "research_link", unlink).unwrap();
    let board = handle(&mut db, "research_board", json!({})).unwrap();
    assert_eq!(board["items"][0]["related_count"], 0);
    assert_eq!(
        handle(&mut db, "research_get", research).unwrap()["related_purchases"],
        json!([])
    );
    assert_eq!(
        handle(
            &mut db,
            "card_history",
            json!({"profile":"office","id":"manual-paper"})
        )
        .unwrap()["items"][0]["revision"],
        2
    );
}

#[test]
fn multiple_boards_and_suppliers_share_one_task_with_separate_results() {
    let mut db = db();
    handle(&mut db, "card_save", card()).unwrap();
    let key = json!({"profile":"office","id":"123"});
    let mut alternate = card();
    alternate["profile"] = json!("other");
    alternate["decision"] = json!("Другой результат");
    handle(&mut db, "card_save", alternate).unwrap();
    let other = json!({"profile":"other","id":"123"});
    handle(
        &mut db,
        "link",
        json!({"profile":"office","id":"123","task":3}),
    )
    .unwrap();
    for project in ["pens", "district"] {
        let r = handle(
            &mut db,
            "purchase_board_add",
            json!({"profile":"other","id":"123","project":project}),
        )
        .unwrap();
        assert_eq!(r["task"], 3);
    }
    assert_eq!(handle(&mut db, "link", other.clone()).unwrap()["task"], 3);
    let groups = handle(&mut db, "purchase_groups", other.clone()).unwrap();
    assert_eq!(groups["items"][0]["purchase"]["id"], "123");
    assert_eq!(groups["items"][0]["links"].as_array().unwrap().len(), 3);
    handle(
        &mut db,
        "purchase_board_remove",
        json!({"task":3,"project":"district"}),
    )
    .unwrap();
    let ignored = handle(
        &mut db,
        "purchase_board_add",
        json!({"profile":"other","id":"123","project":"district","automatic":true}),
    );
    assert!(ignored.is_err());
    let group = handle(&mut db, "purchase_groups", key.clone()).unwrap();
    assert_eq!(group["items"][0]["excluded_projects"], json!(["district"]));
    let purchases = handle(
        &mut db,
        "workspace_search",
        json!({"unique_purchases":true}),
    )
    .unwrap();
    assert_eq!(purchases["purchases"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(purchases["purchases"]["items"][0]["task"], 3);
    let queue = handle(&mut db, "research_enqueue", key.clone()).unwrap();
    assert_eq!(queue["links"].as_array().unwrap().len(), 2);
    assert!(
        queue["links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|link| link["task"] == 3)
    );
    let mut update = json!({"profile":"office","id":"123","phase":"pricing","revision":1,"note":"Проверено 6","next_action":"Остальные позиции","risks":"Упаковка","estimate":{"total":62,"priced":6,"bid_kopecks":10800000,"cost_kopecks":2000000,"overhead_included":false}});
    let partial = handle(&mut db, "research_update", update.clone()).unwrap();
    assert!(partial["forecast"].is_null());
    assert!(handle(&mut db, "research_update", update.clone()).is_err());
    update["revision"] = json!(2);
    update["phase"] = json!("ready");
    assert!(handle(&mut db, "research_update", update.clone()).is_err());
    update["estimate"]["priced"] = json!(62);
    assert!(handle(&mut db, "research_update", update.clone()).is_err());
    update["estimate"]["overhead_included"] = json!(true);
    update["estimate"]["cost_kopecks"] = json!(9000000);
    update["note"] = json!("Проверено всё");
    let ready = handle(&mut db, "research_update", update).unwrap();
    assert_eq!(ready["forecast"]["roi"], 20.0);
    assert_eq!(ready["forecast"]["profit_kopecks"], 1800000);
    assert_eq!(ready["forecast"].as_object().unwrap().len(), 2);
    handle(&mut db, "feed_replace", json!({"rows":[],"total":0})).unwrap();
    assert_eq!(
        handle(&mut db, "research_enqueue", key.clone()).unwrap()["phase"],
        "ready"
    );
    let item = handle(&mut db, "research_get", key.clone()).unwrap();
    assert_eq!(item["history"].as_array().unwrap().len(), 3);
    assert_eq!(item["history"][1]["risks"], "Упаковка");
    assert_eq!(
        handle(&mut db, "card_history", key).unwrap()["items"][0]["stage"],
        "review"
    );
    assert!(
        handle(
            &mut db,
            "research_get",
            json!({"profile":"other","id":"123"})
        )
        .is_err()
    );
}
