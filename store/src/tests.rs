use super::*;
fn db() -> sqlite::Sqlite {
    let mut db = sqlite::Sqlite::open(":memory:").unwrap();
    for profile in ["office", "other"] {
        handle(&mut db,"profile_save",json!({"profile":profile,"revision":0,"name":"Компания","selection":{"terms":["ручки"]}})).unwrap();
    }
    db
}
fn card() -> Value {
    json!({"profile":"office","id":"123","title":"Бумага","url":"https://example.org/p/123","revision":0,"decision":"Посчитать доставку","stage":"review"})
}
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
fn profiles_prices_and_feedback_are_separate() {
    let mut db = db();
    let mut p = db.profile("office").unwrap();
    p["preferences"] = json!("Без монтажа");
    handle(&mut db, "profile_save", p.clone()).unwrap();
    assert!(handle(&mut db, "profile_save", p).is_err());
    let item =
        json!({"sku":"A","unit":"шт","unit_kopecks":10001,"as_of":"2026-06-30","name":"Ручка"});
    assert!(
        handle(
            &mut db,
            "price_upsert",
            json!({"profile":"office","items":[item,item]})
        )
        .is_err()
    );
    handle(
        &mut db,
        "price_upsert",
        json!({"profile":"office","items":[item]}),
    )
    .unwrap();
    handle(
        &mut db,
        "feedback_add",
        json!({"profile":"office","id":"123","decision":"skip","note":"Сроки"}),
    )
    .unwrap();
    for op in ["price_list", "feedback_list"] {
        assert_eq!(
            handle(&mut db, op, json!({"profile":"office"})).unwrap()["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            handle(&mut db, op, json!({"profile":"other"})).unwrap()["items"],
            json!([])
        );
    }
}
#[test]
fn snapshots_skip_unchanged_results_and_private_terms() {
    let mut db = db();
    for n in [1, 1, 2, 1] {
        handle(
            &mut db,
            "observe",
            json!({"kind":"summary","observed_at":"2026-12-01T00:00:00Z",
            "rows":[{"id":"321","matched_by":[{"keywords":"private"}],"offer_count":n}]}),
        )
        .unwrap();
    }
    let h = handle(&mut db, "history", json!({"id":"321"})).unwrap();
    assert!(!h.to_string().contains("private"));
    assert_eq!(h["items"].as_array().unwrap().len(), 3);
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
    let a = json!({"name":"Снабженец","model":"local","prompt":"Сверь цены","revision":0});
    let mut saved = handle(&mut db, "role_save", a.clone()).unwrap();
    assert!(handle(&mut db, "role_save", a).is_err());
    saved["model"] = json!("another");
    assert_eq!(handle(&mut db, "role_save", saved).unwrap()["revision"], 2);
    assert_eq!(
        handle(&mut db, "roles", json!({})).unwrap()["items"][0]["model"],
        "another"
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
fn migration_preserves_first_version() {
    let path = std::env::temp_dir().join(format!("zakaz-migration-{}.sqlite", std::process::id()));
    let first = rusqlite::Connection::open(&path).unwrap();
    first
        .execute_batch(include_str!("../migrations/001.sql"))
        .unwrap();
    first
        .execute(
            "INSERT INTO profiles VALUES ('before',1,'{\"profile\":\"before\"}')",
            [],
        )
        .unwrap();
    drop(first);
    for _ in 0..2 {
        let db = sqlite::Sqlite::open(path.to_str().unwrap()).unwrap();
        assert_eq!(db.profile("before").unwrap()["profile"], "before");
        assert_eq!(db.settings("view").unwrap()["items"], json!([]));
    }
    std::fs::remove_file(path).unwrap();
}
