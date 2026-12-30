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

fn document_meta(profile: &str, id: &str, filename: &str) -> DocumentUpload {
    DocumentUpload {
        profile: Some(profile.into()),
        id: Some(id.into()),
        filename: filename.into(),
        kind: DocumentKind::Contract,
    }
}

#[test]
fn documents_belong_to_purchase_and_survive_card_and_task_changes() {
    let mut db = db();
    let mut current = handle(&mut db, "card_save", card()).unwrap();
    let mut other = card();
    other["profile"] = json!("other");
    handle(&mut db, "card_save", other).unwrap();
    let bytes = b"%PDF-1.7\ncontract\0bytes".to_vec();
    let saved = documents::save(
        &mut db,
        document_meta("office", "123", "Договор.pdf"),
        bytes.clone(),
    )
    .unwrap();
    let id = saved["document"].as_i64().unwrap();
    assert_eq!(
        db.document(
            Some(CardKey {
                profile: "office".into(),
                id: "123".into()
            }),
            id
        )
        .unwrap(),
        (
            "Договор.pdf".into(),
            documents::DocumentData::Inline(bytes.clone())
        )
    );
    assert!(
        db.document(
            Some(CardKey {
                profile: "other".into(),
                id: "123".into()
            }),
            id
        )
        .is_err()
    );
    assert!(
        db.document(
            Some(CardKey {
                profile: "office".into(),
                id: "456".into()
            }),
            id
        )
        .is_err()
    );
    let page = handle(&mut db, "documents", json!({"profile":"office"})).unwrap();
    assert_eq!(page["items"][0]["size_bytes"], bytes.len());
    assert!(page["items"][0].get("content").is_none());
    assert_eq!(
        handle(&mut db, "documents", json!({"profile":"other"})).unwrap()["items"],
        json!([])
    );
    current["title"] = json!("Новое название");
    current["stage"] = json!("completed");
    current["result"] = json!({"summary":"Поставка принята"});
    handle(&mut db, "card_save", current).unwrap();
    handle(
        &mut db,
        "link",
        json!({"profile":"office","id":"123","task":8}),
    )
    .unwrap();
    assert_eq!(
        handle(&mut db, "task_context", json!({"task":8})).unwrap()["documents"][0]["document"],
        id
    );
    handle(
        &mut db,
        "link",
        json!({"profile":"office","id":"123","task":9,"replaces":8}),
    )
    .unwrap();
    assert_eq!(
        handle(&mut db, "task_context", json!({"task":9})).unwrap()["documents"][0]["title"],
        "Новое название"
    );
    assert_eq!(
        db.document(
            Some(CardKey {
                profile: "office".into(),
                id: "123".into()
            }),
            id
        )
        .unwrap()
        .1,
        documents::DocumentData::Inline(bytes)
    );
    let duplicate = documents::save(
        &mut db,
        document_meta("office", "123", "Договор.pdf"),
        b"second version".to_vec(),
    )
    .unwrap();
    assert_ne!(duplicate["document"], id);
    assert_eq!(
        handle(&mut db, "documents", json!({"profile":"office","id":"123"})).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn standalone_document_can_be_found_linked_and_detached() {
    let mut db = db();
    handle(&mut db, "card_save", card()).unwrap();
    let file = documents::save(
        &mut db,
        DocumentUpload {
            profile: None,
            id: None,
            filename: "Условия поставки.pdf".into(),
            kind: DocumentKind::Other,
        },
        b"local document".to_vec(),
    )
    .unwrap();
    let document = file["document"].as_i64().unwrap();
    let found = handle(
        &mut db,
        "workspace_search",
        json!({"query":"условия поставки","kind":"contracts"}),
    )
    .unwrap();
    assert_eq!(found["contracts"]["items"][0]["document"], document);
    assert!(found["contracts"]["items"][0]["profile"].is_null());
    let change = json!({"document":document,"revision":1,"profile":"office","id":"123"});
    assert!(handle(&mut db, "document_link", change.clone()).is_ok());
    assert!(handle(&mut db, "document_link", change).is_err());
    let attached = handle(&mut db, "documents", json!({"profile":"office","id":"123"})).unwrap();
    assert_eq!(attached["items"][0]["document"], document);
    handle(
        &mut db,
        "document_link",
        json!({"document":document,"revision":2}),
    )
    .unwrap();
    let (name, bytes) = db.document(None, document).unwrap();
    assert_eq!(name, "Условия поставки.pdf");
    assert_eq!(
        bytes,
        documents::DocumentData::Inline(b"local document".to_vec())
    );
}

#[test]
fn invalid_uploads_cannot_create_orphan_documents() {
    let mut db = db();
    handle(&mut db, "card_save", card()).unwrap();
    for name in ["", "../secret", "folder\\file", "file\n.pdf", "file\0.pdf"] {
        assert!(
            documents::save(
                &mut db,
                document_meta("office", "123", name),
                b"content".to_vec()
            )
            .is_err()
        );
    }
    assert!(
        documents::save(
            &mut db,
            document_meta("office", "missing", "file.pdf"),
            b"content".to_vec()
        )
        .is_err()
    );
    assert!(
        documents::save(
            &mut db,
            document_meta("office", "123", "file.pdf"),
            Vec::new()
        )
        .is_err()
    );
    assert_eq!(
        handle(&mut db, "documents", json!({"profile":"office"})).unwrap()["items"],
        json!([])
    );
}

#[test]
fn document_migration_and_bytes_survive_reopening() {
    let path = std::env::temp_dir().join(format!("zakaz-documents-{}.sqlite", std::process::id()));
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch(include_str!("../migrations/001.sql"))
        .unwrap();
    old.execute_batch(include_str!("../migrations/002.sql"))
        .unwrap();
    old.execute("INSERT INTO profiles VALUES('office',1,'{}')", [])
        .unwrap();
    old.execute("INSERT INTO cards(profile,purchase,revision,stage,body) VALUES('office','123',1,'review',?1)",[card().to_string()]).unwrap();
    old.execute_batch(include_str!("../migrations/003.sql"))
        .unwrap();
    old.execute(
        "INSERT INTO contract_documents(profile,purchase,filename,kind,content)
      VALUES('office','123','contract.pdf','contract',?1)",
        [b"persistent bytes".as_slice()],
    )
    .unwrap();
    let saved = old.last_insert_rowid();
    drop(old);
    for _ in 0..2 {
        let db = sqlite::Sqlite::open(path.to_str().unwrap()).unwrap();
        assert_eq!(
            db.document(
                Some(CardKey {
                    profile: "office".into(),
                    id: "123".into()
                }),
                saved
            )
            .unwrap()
            .1,
            documents::DocumentData::Inline(b"persistent bytes".to_vec())
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn workspace_search_is_cross_profile_and_never_reads_old_decisions_or_file_bytes() {
    let mut db = db();
    let mut first = handle(&mut db, "card_save", card()).unwrap();
    first["decision"] = json!("Проверить сроки");
    first["stage"] = json!("completed");
    first["result"] = json!({"summary":"Отгрузили всё"});
    handle(&mut db, "card_save", first).unwrap();
    let mut second = card();
    second["profile"] = json!("other");
    second["title"] = json!("Чай");
    handle(&mut db, "card_save", second).unwrap();
    handle(
        &mut db,
        "link",
        json!({"profile":"office","id":"123","task":22}),
    )
    .unwrap();
    handle(
        &mut db,
        "link",
        json!({"profile":"office","id":"123","project":"paper","task":23}),
    )
    .unwrap();
    documents::save(
        &mut db,
        DocumentUpload {
            profile: Some("office".into()),
            id: Some("123".into()),
            filename: "Счёт-2027.pdf".into(),
            kind: DocumentKind::Invoice,
        },
        b"confidential".to_vec(),
    )
    .unwrap();
    let results = handle(&mut db, "workspace_search", json!({"query":"КОМПАНИЯ"})).unwrap();
    assert_eq!(results["suppliers"]["items"].as_array().unwrap().len(), 2);
    assert_eq!(results["purchases"]["items"].as_array().unwrap().len(), 2);
    let office = &results["purchases"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|card| card["profile"] == "office")
        .unwrap()["linked_tasks"];
    assert_eq!(office.as_array().unwrap().len(), 2);
    assert!(office.as_array().unwrap().contains(&json!(22)));
    assert!(office.as_array().unwrap().contains(&json!(23)));
    assert_eq!(results["contracts"]["items"][0]["task"], 22);
    assert!(!results.to_string().contains("confidential"));
    for query in [
        "Бумага счет",
        "2027.pdf",
        "отгрузили ВСЕ",
        "Выполнено office",
    ] {
        let result = handle(
            &mut db,
            "workspace_search",
            json!({"query":query,"kind":"contracts"}),
        )
        .unwrap();
        assert_eq!(result["contracts"]["items"][0]["filename"], "Счёт-2027.pdf");
    }
    let result = handle(
        &mut db,
        "workspace_search",
        json!({"query":"доставку","profile":"office"}),
    )
    .unwrap();
    assert_eq!(result["purchases"]["items"], json!([]));
    let result = handle(
        &mut db,
        "workspace_search",
        json!({"query":"счёт","profile":"other"}),
    )
    .unwrap();
    assert_eq!(result["contracts"]["items"], json!([]));
}
#[test]
fn workspace_search_paginates_after_matching() {
    let mut db = db();
    let items:Vec<Value>=(0..37).map(|i|json!({"sku":format!("A{i:02}"),"name":"Тонер","unit":"шт","unit_kopecks":15000,"as_of":"2026-10-10"})).collect();
    handle(
        &mut db,
        "price_upsert",
        json!({"profile":"office","items":items}),
    )
    .unwrap();
    let page = handle(
        &mut db,
        "workspace_search",
        json!({"kind":"prices","query":"ТОНЕР"}),
    )
    .unwrap();
    assert_eq!(page["prices"]["next_offset"], 30);
    let last = handle(
        &mut db,
        "workspace_search",
        json!({"kind":"prices","query":"ТОНЕР","offset":30}),
    )
    .unwrap();
    assert_eq!(last["prices"]["items"].as_array().unwrap().len(), 7);
    assert_eq!(last["prices"]["items"][0]["sku"], "A30");
    assert!(last["prices"]["next_offset"].is_null());
}

#[test]
fn agents_copy_roles_without_leaking_or_losing_notes() {
    let mut db = db();
    let role = json!({"name":"Эксперт","revision":0,"prompt":"Проверь"});
    handle(&mut db, "role_save", role).unwrap();
    assert!(handle(&mut db, "agent_get", json!({"name":"Эксперт"})).is_err());
    let mut agent = json!({"role":"Эксперт","name":"Эксперт","revision":0,"prompt":"Проверь","options":{"effort":"high","web":false},"skills":[]});
    assert_eq!(agent["skills"], json!([]));
    agent["skills"] = json!([{"name":"Сроки","instructions":"Сверь даты"}]);
    agent["knowledge"] = json!("Закрытая заметка");
    let saved = handle(&mut db, "agent_save", agent.clone()).unwrap();
    assert_eq!(saved["revision"], 1);
    assert!(handle(&mut db, "agent_save", agent).is_err());
    assert!(handle(&mut db, "agent_get", json!({"name":"Эксперт","revision":2})).is_err());
    for op in ["roles", "agents"] {
        assert!(
            !handle(&mut db, op, json!({}))
                .unwrap()
                .to_string()
                .contains("Закрытая")
        );
    }
    let mut role = handle(&mut db, "roles", json!({})).unwrap()["items"][0].take();
    role["prompt"] = json!("Посчитай");
    handle(&mut db, "role_save", role).unwrap();
    let mut updated = handle(&mut db, "agent_get", json!({"name":"Эксперт","revision":1})).unwrap();
    assert_eq!(updated["knowledge"], saved["knowledge"]);
    assert_eq!(updated["skills"], saved["skills"]);
    assert_eq!(updated["prompt"], "Проверь");
    assert_eq!(updated["options"]["effort"], "high");
    assert_eq!(updated["options"]["web"], false);
    assert_eq!(updated["options"]["subagents"], true);
    updated["skills"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":" сроки ","instructions":"Тест"}));
    assert!(handle(&mut db, "agent_save", updated).is_err());
}

#[test]
fn chat_history_survives_restart_compaction_and_pagination() {
    let path = std::env::temp_dir().join(format!("zakaz-chat-{}.sqlite", std::process::id()));
    let mut db = sqlite::Sqlite::open(path.to_str().unwrap()).unwrap();
    let chat = json!({"action":"start","thread":"thread-1","agent":"Проверка","revision":2,"task":9,"model":"default","options":{"effort":"high","shell":false},"message":"Проверь договор"});
    handle(&mut db, "chat", chat.clone()).unwrap();
    assert!(handle(&mut db, "chat", chat).is_err());
    for n in 0..50 {
        handle(&mut db,"chat",json!({"action":"append","thread":"thread-1","role":"assistant","message":format!("Ответ {n}")})).unwrap();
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
    assert_eq!(page["options"]["effort"], "high");
    assert_eq!(page["options"]["shell"], false);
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
fn feed_keeps_last_snapshot_and_config_during_outage() {
    let mut db = db();
    let mut config = json!({"revision":0,"minutes":0,"target":20});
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
    assert_eq!(groups["items"][0]["members"].as_array().unwrap().len(), 2);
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
    assert_eq!(purchases["purchases"]["items"][0]["supplier_count"], 2);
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
    assert_eq!(partial["forecast"]["remaining_kopecks"], 7000000);
    assert!(partial["forecast"]["roi"].is_null());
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
    let renamed = handle(&mut db, "knowledge_save", edit.clone()).unwrap();
    assert_eq!(renamed["code"], "paper_a4");
    assert_eq!(renamed["knowledge"], saved["knowledge"]);
    assert_eq!(renamed["revision"], 2);
    assert!(handle(&mut db, "knowledge_save", edit).is_err());
    let old = handle(&mut db, "knowledge_get", json!({"code":"bumaga-a4"})).unwrap();
    assert_eq!(old["items"], json!([]));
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
fn research_replies_resume_once_and_acknowledge_only_the_seen_digest() {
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
    let snapshot = handle(&mut db, "visit_summary", json!({})).unwrap();
    assert_eq!(snapshot["items"][0]["kind"], "found");
    let note = handle(
        &mut db,
        "note_save",
        json!({"revision":0,"text":"Включить сборку","state":"inbox"}),
    )
    .unwrap();
    let update = json!({"profile":"office","id":"123","revision":1,"phase":"ready","note":"Сверил","risks":"Тара",
        "used_notes":[note["note"]],"estimate":{"total":1,"priced":1,"bid_kopecks":300,"cost_kopecks":180,"overhead_included":true}});
    let ready = handle(&mut db, "research_update", update).unwrap();
    handle(&mut db, "visit_read", json!({"cursor":snapshot["cursor"]})).unwrap();
    let new = handle(&mut db, "visit_summary", json!({})).unwrap();
    assert_eq!(new["items"].as_array().unwrap().len(), 2);
    assert_eq!(new["items"][0]["kind"], "notes");
    assert_eq!(new["items"][1]["kind"], "ready");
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
    assert_eq!(handle(&mut db, "visit_summary", json!({})).unwrap(), new);
}
