use super::*;
fn db() -> sqlite::Sqlite {
    let db = sqlite::Sqlite::open(":memory:").unwrap();
    for profile in ["office", "other"] {
        db.0.execute("INSERT INTO workspaces VALUES(?1)", [profile])
            .unwrap();
    }
    db
}
fn card() -> Value {
    json!({"profile":"office","id":"123","title":"Бумага","url":"https://example.org/p/123","revision":0,"decision":"Посчитать доставку","stage":"review"})
}

mod agents;
mod authors;
mod board_fields;
mod cards;
mod chats;
mod documents;
mod notes;
mod research;
mod workflow;
