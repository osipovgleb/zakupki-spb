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
