use super::*;

#[test]
fn archive_keeps_the_timeline_and_only_accepts_one_same_task_continuation() {
    let mut db = db();
    let start = |thread: &str, task: i64, previous: Option<&str>| {
        json!({"action":"start","thread":thread,"previous":previous,"agent":"Главный",
          "task":task,"model":"test","revision":1,"message":thread})
    };
    let archive = json!({"action":"archive","thread":"a"});
    handle(&mut db, "chat", start("a", 8, None)).unwrap();
    assert!(handle(&mut db, "chat", archive.clone()).is_err());
    for i in 0..52 {
        handle(&mut db,"chat",json!({"action":"append","thread":"a","role":"assistant","speaker":"Закупщик","message":i.to_string()})).unwrap();
    }
    handle(
        &mut db,
        "chat",
        json!({"action":"finish","phase":"ready","thread":"a"}),
    )
    .unwrap();
    handle(&mut db, "chat", archive).unwrap();
    assert!(
        handle(
            &mut db,
            "chat",
            json!({"action":"append","thread":"a","role":"user","message":"late"})
        )
        .is_err()
    );
    assert!(handle(&mut db, "chat", start("b", 9, Some("a"))).is_err());
    let mut second = start("b", 8, Some("a"));
    second["partial_history"] = json!(true);
    handle(&mut db, "chat", second).unwrap();
    assert!(handle(&mut db, "chat", start("c", 8, Some("a"))).is_err());
    let current = handle(&mut db, "chat", json!({"action":"list","task":8})).unwrap();
    assert_eq!(current["items"].as_array().unwrap().len(), 1);
    assert_eq!(current["items"][0]["previous"], "a");
    let archive = handle(
        &mut db,
        "chat",
        json!({"action":"list","task":8,"archived":true}),
    )
    .unwrap();
    assert_eq!(archive["items"][0]["successor"], "b");
    let chat = handle(&mut db, "chat", json!({"action":"get","thread":"b"})).unwrap();
    assert_eq!(chat["partialHistory"], 1);
    assert_eq!(chat["more"], true);
    assert_eq!(chat["messages"][49]["text"], "b");
    assert_eq!(chat["messages"][48]["speaker"], "Закупщик");
    let older = handle(
        &mut db,
        "chat",
        json!({"action":"get","thread":"b","before":chat["messages"][0]["seq"]}),
    )
    .unwrap();
    assert_eq!(older["messages"].as_array().unwrap().len(), 4);
    assert_eq!(older["messages"][0]["text"], "a");
    let first = handle(&mut db, "chat", json!({"action":"get","thread":"a"})).unwrap();
    assert_eq!(first["messages"][49]["text"], "51");
}
