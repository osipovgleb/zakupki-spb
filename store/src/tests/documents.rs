use super::*;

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
    let saved = crate::documents::save(
        &mut db,
        document_meta("office", "123", "Договор.pdf"),
        bytes.clone(),
    )
    .unwrap();
    let id = saved["document"].as_i64().unwrap();
    let (name, stored) = db
        .document(
            Some(CardKey {
                profile: "office".into(),
                id: "123".into(),
            }),
            id,
        )
        .unwrap();
    assert_eq!(name, "Договор.pdf");
    assert_eq!(stored.size, bytes.len() as u64);
    assert!(crate::documents::is_storage_key(&stored.key));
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
        stored
    );
    let duplicate = crate::documents::save(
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
    let file = crate::documents::save(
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
    let (name, data) = db.document(None, document).unwrap();
    assert_eq!(name, "Условия поставки.pdf");
    assert_eq!(data.size, b"local document".len() as u64);
}

#[test]
fn invalid_uploads_cannot_create_orphan_documents() {
    let mut db = db();
    handle(&mut db, "card_save", card()).unwrap();
    for name in ["", "../secret", "folder\\file", "file\n.pdf", "file\0.pdf"] {
        assert!(
            crate::documents::save(
                &mut db,
                document_meta("office", "123", name),
                b"content".to_vec()
            )
            .is_err()
        );
    }
    assert!(
        crate::documents::save(
            &mut db,
            document_meta("office", "missing", "file.pdf"),
            b"content".to_vec()
        )
        .is_err()
    );
    assert!(
        crate::documents::save(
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
fn document_survives_reopening() {
    let path = std::env::temp_dir().join(format!("zakaz-documents-{}.sqlite", std::process::id()));
    let (saved, original) = {
        let mut db = sqlite::Sqlite::open(path.to_str().unwrap()).unwrap();
        let mut purchase = card();
        purchase["profile"] = json!(common::WORKSPACE_SCOPE);
        handle(&mut db, "card_save", purchase).unwrap();
        let entry = crate::documents::save(
            &mut db,
            document_meta(common::WORKSPACE_SCOPE, "123", "contract.pdf"),
            b"persistent bytes".to_vec(),
        )
        .unwrap();
        let id = entry["document"].as_i64().unwrap();
        (id, db.document(None, id).unwrap().1)
    };
    for _ in 0..2 {
        let db = sqlite::Sqlite::open(path.to_str().unwrap()).unwrap();
        assert_eq!(
            db.document(
                Some(CardKey {
                    profile: common::WORKSPACE_SCOPE.into(),
                    id: "123".into()
                }),
                saved
            )
            .unwrap()
            .1,
            original
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn workspace_search_never_reads_old_decisions_or_file_bytes() {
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
    crate::documents::save(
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
    let results = handle(&mut db, "workspace_search", json!({})).unwrap();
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
