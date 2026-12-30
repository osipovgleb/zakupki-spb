use super::*;

#[test]
fn layouts_and_typed_values_are_separate_by_board_and_revision() {
    let mut db = db();
    let note = handle(
        &mut db,
        "note_save",
        json!({"revision":0,"text":"Проверить поставку","state":"inbox"}),
    )
    .unwrap();
    let record = note["note"].as_i64().unwrap().to_string();
    let mut layout = json!({"board":"notes","layout":{"revision":0,"hidden":["reminder"],"fields":[
        {"id":"weight","title":"Вес","kind":"number","visible":true},
        {"id":"promised","title":"Срок","kind":"date","visible":true},
        {"id":"checked","title":"Проверено","kind":"checkbox","visible":true}
    ]}});
    let saved = handle(&mut db, "board_field_layout_save", layout.clone()).unwrap();
    assert_eq!(saved["revision"], 1);
    assert!(handle(&mut db, "board_field_layout_save", layout.clone()).is_err());

    let mut values = json!({"board":"notes","record":record,"entry":{"revision":0,"values":{
        "weight":"120","promised":"2026-02-14","checked":false
    }}});
    assert!(handle(&mut db, "board_field_values_save", values.clone()).is_err());
    values["entry"]["values"]["weight"] = json!(120.5);
    let stored = handle(&mut db, "board_field_values_save", values.clone()).unwrap();
    assert_eq!(stored["revision"], 1);
    assert!(handle(&mut db, "board_field_values_save", values).is_err());

    layout["layout"] = saved;
    layout["layout"]["fields"][0]["visible"] = json!(false);
    handle(&mut db, "board_field_layout_save", layout).unwrap();
    let scopes = handle(&mut db, "board_field_layouts", json!({})).unwrap();
    assert_eq!(scopes["notes"]["hidden"], json!(["reminder"]));
    assert_eq!(scopes["research"]["fields"], json!([]));

    let query = json!({"board":"notes","records":[record]});
    let read = handle(&mut db, "board_field_values", query.clone()).unwrap();
    assert_eq!(read["fields"][0]["visible"], false);
    assert_eq!(read["entries"][&record]["values"]["weight"], 120.5);
    assert_eq!(read["entries"][&record]["values"]["checked"], false);
    let purchases = handle(
        &mut db,
        "board_field_values",
        json!({"board":"purchases","records":[record]}),
    )
    .unwrap();
    assert_eq!(purchases["entries"], json!({}));

    handle(&mut db, "note_delete", note).unwrap();
    assert_eq!(
        handle(&mut db, "board_field_values", query).unwrap()["entries"],
        json!({})
    );
}
