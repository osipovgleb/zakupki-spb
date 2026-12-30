//! Local workspace operations. No registry calls or arbitrary store passthrough.
use crate::{Gateway, STORE, board, research};
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};

pub async fn command(g: &Gateway, op: &str, args: Value) -> Result<Value> {
    match op {
        "research_decline" => {
            let decline: common::workflow::Decline = serde_json::from_value(args)?;
            g.post(STORE, "tender_decide", json!({
                "id":decline.id, "revision":decline.revision, "action":"unviable", "reason":decline.reason
            })).await
        }
        "tender_item" => {
            let mut item = g.post(STORE, op, args).await?;
            match g.publish(json!({"id":item["id"]})).await {
                Ok(link) => item["task"] = link["task"].clone(),
                Err(e) => item["kanzo_warning"] = json!(e.to_string()),
            }
            Ok(item)
        }
        "feed_save" | "research_enqueue" | "research_get" | "research_update" | "project_link" => {
            research::command(g, op, args).await
        }
        "kanzo_boards"
        | "kanzo_board"
        | "kanzo_task"
        | "kanzo_update"
        | "kanzo_publish"
        | "kanzo_project_create"
        | "kanzo_project_move"
        | "kanzo_project_update"
        | "kanzo_project_delete"
        | "kanzo_task_create"
        | "kanzo_task_move"
        | "kanzo_task_delete"
        | "kanzo_comment_delete" => g.kanzo(op, args).await,
        "card_save" => save_card(g, args).await,
        "purchase_save" => board::save(g, args).await,
        "settings" => g.settings().await,
        "archive_task" if args["archived"] == true => {
            let project = &args["project"];
            ensure!(project != "all", "Укажите конкретную доску");
            let board = g.kanzo("kanzo_board", json!({"project":project})).await?;
            ensure!(
                board["tasks"].as_array().is_some_and(|tasks| tasks
                    .iter()
                    .any(|t| t["id"] == args["task"] && t["title"] == args["title"])),
                "Проверьте задачу и её заголовок через kanzo_board"
            );
            g.post(STORE, op, args).await
        }
        "research_reply" if g.source != "ui" => {
            let task = g.kanzo("kanzo_task", json!({"task":args["task"]})).await?;
            ensure!(
                task["comments"].as_array().is_some_and(|comments| comments
                    .iter()
                    .any(|c| c["id"] == args["comment"] && c["body"] == args["text"])),
                "Перечитайте комментарий через kanzo_task"
            );
            let mut result = g.post(STORE, op, args).await?;
            if result["duplicate"] != true {
                research::sync_after_write(g, &mut result).await;
            }
            Ok(result)
        }
        "board"
        | "card_history"
        | "purchase_board_remove"
        | "purchase_groups"
        | "feed_exclude"
        | "research_board"
        | "research_reply"
        | "research_link"
        | "task_context"
        | "documents"
        | "document_link"
        | "price_upsert"
        | "price_list"
        | "feedback_add"
        | "feedback_list"
        | "personal_task"
        | "bid_package"
        | "similar_chats"
        | "workspace_search"
        | "knowledge_get"
        | "knowledge_append"
        | "knowledge_save"
        | "agents"
        | "agent_get"
        | "agent_main"
        | "agent_save"
        | "roles"
        | "role_save"
        | "views"
        | "view_save"
        | "board_field_layouts"
        | "board_field_layout_save"
        | "board_field_values"
        | "board_field_values_save"
        | "notes_search"
        | "notes_board"
        | "archive_list"
        | "archive_task"
        | "note_save"
        | "note_move"
        | "note_delete"
        | "archive_note"
        | "tender_decide"
        | "order_status" => g.post(STORE, op, args).await,
        _ => bail!("Неизвестная команда канбана"),
    }
}

pub async fn save_card(g: &Gateway, args: Value) -> Result<Value> {
    let mut card = g.post(STORE, "card_save", args).await?;
    if card["revision"] == 1 {
        let key = json!({"id":card["id"]});
        if let Err(error) = g.publish(key).await {
            card["kanzo_warning"] = json!(format!(
                "Данные сохранены. Повторите kanzo_publish: {error}"
            ));
        }
    }
    Ok(card)
}
