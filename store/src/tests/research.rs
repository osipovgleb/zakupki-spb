use super::*;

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
fn feed_keeps_last_snapshot_and_config_during_outage() {
    let mut db = db();
    let mut config = json!({"revision":0,"minutes":0});
    assert!(handle(&mut db, "feed_configure", config.clone()).is_ok());
    assert!(handle(&mut db, "feed_configure", config.clone()).is_err());
    config["revision"] = json!(1);
    config["minutes"] = json!(1);
    assert!(handle(&mut db, "feed_configure", config).is_err());
    let feed = json!({"total":1,"rows":[{"id":"123"}]});
    handle(&mut db, "feed_replace", feed.clone()).unwrap();
    handle(&mut db, "feed_failure", json!({"message":"Нет связи"})).unwrap();
    let cached = handle(&mut db, "feed_read", json!({})).unwrap();
    assert_eq!(cached["data"], feed);
    assert_eq!(cached["due"], 0);
    assert_eq!(cached["warning"], "Нет связи");
    assert!(cached.get("rules").is_none());
    assert_eq!(cached["minutes"], 0);
}

#[test]
fn active_feed_exposes_only_current_board_targets_by_public_id() {
    let mut db = db();
    let mut item = card();
    item["url"] = json!("http://estore.gz-spb.ru/electronicshop/procedure/form/view/987/");
    handle(&mut db, "card_save", item).unwrap();
    handle(
        &mut db,
        "link",
        json!({"profile":"office","id":"123","task":4}),
    )
    .unwrap();
    handle(
        &mut db,
        "purchase_board_add",
        json!({"profile":"office","id":"123","project":"pens"}),
    )
    .unwrap();
    let targets = |db: &mut sqlite::Sqlite| {
        handle(db, "purchase_groups", json!({"feed":true})).unwrap()["items"].clone()
    };
    assert_eq!(targets(&mut db), json!([]));
    handle(
        &mut db,
        "feed_replace",
        json!({"total":2,"rows":[{"id":"987"},{"id":"123"}]}),
    )
    .unwrap();
    let saved = targets(&mut db);
    assert_eq!(saved.as_array().unwrap().len(), 1);
    assert!(
        saved[0]["projects"]
            .as_array()
            .unwrap()
            .contains(&json!("pens"))
    );
    handle(
        &mut db,
        "purchase_board_remove",
        json!({"task":4,"project":"pens"}),
    )
    .unwrap();
    assert_eq!(
        targets(&mut db),
        json!([{"source_key":"estore:987","task":4,"projects":["zakupki"]}])
    );
}

#[test]
fn first_page_cannot_replace_complete_feed_and_offer_cannot_exceed_ceiling() {
    let mut db = db();
    let full = json!({"total":2,"rows":[{"id":"123"},{"id":"456"}]});
    handle(&mut db, "feed_replace", full.clone()).unwrap();
    handle(
        &mut db,
        "feed_preview",
        json!({"total":4,"rows":[{"id":"789"}]}),
    )
    .unwrap();
    assert_eq!(
        handle(&mut db, "feed_read", json!({})).unwrap()["data"],
        full
    );
    handle(&mut db, "card_save", card()).unwrap();
    handle(
        &mut db,
        "research_enqueue",
        json!({"profile":"office","id":"123","max_sum":"100.50"}),
    )
    .unwrap();
    let mut change = json!({"profile":"office","id":"123","phase":"ready","revision":1,"note":"Проверено","estimate":{"total":1,"priced":1,"bid_kopecks":10051,"cost_kopecks":10100,"overhead_included":true}});
    assert!(handle(&mut db, "research_update", change.clone()).is_err());
    change["estimate"]["bid_kopecks"] = json!(10050);
    assert_eq!(
        handle(&mut db, "research_update", change).unwrap()["forecast"]["profit_kopecks"],
        -50
    );
}

#[test]
fn research_replies_resume_once_and_preserve_the_estimate() {
    let mut db = db();
    handle(&mut db, "card_save", card()).unwrap();
    handle(
        &mut db,
        "link",
        json!({"profile":"office","id":"123","task":3}),
    )
    .unwrap();
    let key = json!({"profile":"office","id":"123"});
    handle(&mut db, "research_enqueue", key.clone()).unwrap();
    let note = handle(
        &mut db,
        "note_save",
        json!({"revision":0,"text":"Включить сборку","state":"inbox"}),
    )
    .unwrap();
    let update = json!({"profile":"office","id":"123","revision":1,"phase":"ready","note":"Сверил","risks":"Тара",
        "used_notes":[note["note"]],"estimate":{"total":1,"priced":1,"bid_kopecks":300,"cost_kopecks":180,"overhead_included":true}});
    let ready = handle(&mut db, "research_update", update).unwrap();
    assert_eq!(ready["used_notes"], json!([note["note"]]));
    let mut reply =
        json!({"profile":"office","id":"123","task":9,"comment":5,"text":"Пересчитать доставку"});
    assert!(handle(&mut db, "research_reply", reply.clone()).is_err());
    reply["task"] = json!(3);
    let resumed = handle(&mut db, "research_reply", reply.clone()).unwrap();
    assert_eq!(resumed["phase"], "checking");
    assert_eq!(resumed["revision"], 3);
    assert_eq!(resumed["estimate"], ready["estimate"]);
    assert_eq!(resumed["risks"], ready["risks"]);
    assert_eq!(resumed["note"], reply["text"]);
    assert_eq!(
        handle(&mut db, "research_reply", reply).unwrap()["duplicate"],
        true
    );
    assert_eq!(
        handle(&mut db, "research_get", key.clone()).unwrap()["history"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        handle(&mut db, "card_history", key).unwrap()["items"][0]["stage"],
        "review"
    );
}
