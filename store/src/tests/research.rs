use super::*;

#[test]
fn archived_tender_marks_its_research_and_restores_it_without_losing_the_journal() {
    let mut db = db();
    let mut item = card();
    item["url"] = json!("http://estore.gz-spb.ru/electronicshop/procedure/form/view/987/");
    handle(&mut db, "card_save", item).unwrap();
    let key = json!({"profile":"office","id":"123"});
    handle(&mut db, "research_enqueue", key.clone()).unwrap();
    handle(
        &mut db,
        "feed_replace",
        json!({"total":1,"rows":[{"id":"987"}]}),
    )
    .unwrap();
    let before = handle(&mut db, "research_get", key.clone()).unwrap();
    assert_eq!(before["archived"], false);
    handle(&mut db, "feed_exclude", json!({"id":"987","excluded":true})).unwrap();
    let archived = handle(&mut db, "research_get", key.clone()).unwrap();
    assert_eq!(archived["archived"], true);
    assert_eq!(archived["history"], before["history"]);
    assert_eq!(
        handle(&mut db, "research_board", json!({})).unwrap()["items"][0]["archived"],
        true
    );
    handle(
        &mut db,
        "feed_exclude",
        json!({"id":"987","excluded":false}),
    )
    .unwrap();
    let restored = handle(&mut db, "research_get", key).unwrap();
    assert_eq!(restored["archived"], false);
    assert_eq!(restored["history"], before["history"]);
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
    assert_eq!(
        handle(&mut db, "research_enqueue", key.clone()).unwrap()["created"],
        true
    );
    assert_eq!(
        handle(&mut db, "research_enqueue", key.clone()).unwrap()["created"],
        false
    );
    assert!(
        handle(&mut db, "research_get", key.clone())
            .unwrap()
            .get("created")
            .is_none()
    );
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

#[test]
fn taking_a_tender_keeps_one_identity_and_snapshot_across_boards() {
    let mut db = db();
    let row = json!({"id":"730012","number":"12345678","title":"Комплект для школы","customer":"Школа",
        "detail_url":"https://estore.gz-spb.ru/electronicshop/procedure/form/view/730012/","offer_count":1});
    handle(&mut db, "feed_replace", json!({"total":1,"rows":[row]})).unwrap();
    let key = json!({"id":"730012","profile":"office"});
    assert!(handle(&mut db, "card_history", key.clone()).is_err());
    for _ in 0..2 {
        let item = handle(&mut db, "feed_take", key.clone()).unwrap();
        assert_eq!(item["id"], "730012");
        assert_eq!(item["customer"], "Школа");
    }
    handle(
        &mut db,
        "link",
        json!({"id":"730012","profile":"office","task":21}),
    )
    .unwrap();
    handle(&mut db, "research_enqueue", key.clone()).unwrap();
    let board = handle(
        &mut db,
        "workspace_search",
        json!({"kind":"purchases","query":"школы","on_purchases_board":true}),
    )
    .unwrap();
    assert!(!board.to_string().contains("730012"));
    let before = handle(&mut db, "research_get", key.clone()).unwrap();
    assert_eq!(before["links"].as_array().unwrap().len(), 1);
    assert_eq!(before["tender"], row);
    assert!(before["destination"].is_null());
    handle(
        &mut db,
        "purchase_board_add",
        json!({"id":"730012","profile":"office","project":"pens","move_from_research":true}),
    )
    .unwrap();
    handle(&mut db, "feed_replace", json!({"total":0,"rows":[]})).unwrap();
    let research = handle(&mut db, "research_get", key.clone()).unwrap();
    assert_eq!(research["links"].as_array().unwrap().len(), 2);
    assert!(
        research["links"]
            .as_array()
            .unwrap()
            .iter()
            .all(|link| link["task"] == 21)
    );
    let context = handle(&mut db, "task_context", json!({"task":21})).unwrap();
    assert_eq!(context["tender"], row);
    assert_eq!(context["card"]["id"], research["id"]);
    assert_eq!(research["destination"], "pens");
    assert_eq!(
        handle(&mut db, "purchase_groups", key.clone()).unwrap()["items"][0]["in_research"],
        0
    );
    assert!(
        handle(
            &mut db,
            "purchase_board_add",
            json!({"id":"730012","profile":"office","project":"other","move_from_research":true})
        )
        .is_err()
    );
    let returned = handle(&mut db, "research_enqueue", key.clone()).unwrap();
    assert_eq!(returned["created"], false);
    assert!(returned["destination"].is_null());
    assert_eq!(returned["links"].as_array().unwrap().len(), 1);
    assert_eq!(returned["links"][0]["task"], 21);
    assert_eq!(returned["revision"], research["revision"]);
    assert_eq!(
        handle(&mut db, "purchase_groups", key.clone()).unwrap()["items"][0]["in_research"],
        1
    );
    assert_eq!(
        handle(&mut db, "card_history", key).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn taking_a_known_procedure_reuses_the_existing_local_key() {
    let mut db = db();
    let mut item = card();
    item["url"] = json!("https://estore.gz-spb.ru/electronicshop/procedure/form/view/77/");
    handle(&mut db, "card_save", item).unwrap();
    handle(
        &mut db,
        "feed_replace",
        json!({"total":1,"rows":[{"id":"77","number":"1234","title":"Столы"}]}),
    )
    .unwrap();
    let saved = handle(&mut db, "feed_take", json!({"profile":"office","id":"77"})).unwrap();
    assert_eq!(saved["id"], "123");
    assert!(
        handle(
            &mut db,
            "card_history",
            json!({"profile":"office","id":"77"})
        )
        .is_err()
    );
}

#[test]
fn research_membership_tracks_the_purchase_even_when_the_journal_is_unchanged() {
    for stage in [
        "inbox",
        "review",
        "planned",
        "bid",
        "submitted",
        "won",
        "executing",
        "completed",
        "skipped",
        "lost",
    ] {
        let mut db = db();
        let mut item = card();
        item["stage"] = json!(stage);
        if stage == "completed" {
            item["result"] = json!({"summary":"Доставка принята"});
        }
        handle(&mut db, "card_save", item).unwrap();
        let key = json!({"profile":"office","id":"123"});
        handle(&mut db, "research_enqueue", key.clone()).unwrap();
        let expected = matches!(stage, "inbox" | "review");
        let research = handle(&mut db, "research_board", key.clone()).unwrap();
        let groups = handle(&mut db, "purchase_groups", key).unwrap();
        assert_eq!(research["items"][0]["purchase_stage"], stage);
        assert_eq!(research["items"][0]["in_research"], expected, "{stage}");
        assert_eq!(
            groups["items"][0]["in_research"],
            i32::from(expected),
            "{stage}"
        );
    }
}
