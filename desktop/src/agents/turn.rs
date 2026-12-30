//! Convert Codex notifications into progress and user-visible chat events.
use super::progress;
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::collections::HashSet;

// Report the tool outcome separately from the agent's prose. Do not log
// raw tool arguments, prices, document contents or private error messages.
fn tool_event(item: &Value) -> Option<String> {
    if item["server"] != crate::codex::KANBAN {
        return None;
    }
    let (ok, failed) = match item["tool"].as_str()? {
        "knowledge_get" => (
            "Агент запросил знания и получил ответ",
            "Не удалось прочитать знания",
        ),
        "research_update" => ("Запись в журнале сохранена", "Не удалось обновить журнал"),
        "card_save" => (
            "Карточка закупки сохранена",
            "Не удалось сохранить карточку закупки",
        ),
        "price_upsert" => (
            "Цены записаны в справочник",
            "Цены не записаны в справочник",
        ),
        "project_link" => (
            "Закупка привязана к доске",
            "Не удалось привязать закупку к доске",
        ),
        _ => return None,
    };
    let mut text = if item["status"] == "completed"
        && item["error"].is_null()
        && item["result"]["isError"] != true
    {
        ok.to_owned()
    } else {
        failed.to_owned()
    };
    if item["error"]["message"] == "user rejected MCP tool call" {
        text.push_str(" · запись не разрешена");
    }
    if item["tool"] == "price_upsert"
        && let Some(items) = item["arguments"]["items"].as_array()
    {
        text.push_str(&format!(" · позиций в запросе {}", items.len()));
    }
    Some(text)
}

#[derive(Default)]
pub(super) struct Turn {
    pub(super) id: Option<String>,
    pub(super) spawned: HashSet<String>,
    pub(super) compacted: bool,
    pub(super) answered: bool,
    pub(super) question: bool,
    pub(super) owner_question: Option<String>,
}
impl Turn {
    // Store model messages and short status events, never raw tool payloads.
    pub(super) fn event(
        &mut self,
        thread: &str,
        owner: &str,
        v: &Value,
        mut record: impl FnMut(&str, &str) -> Result<()>,
    ) -> Result<bool> {
        if v["id"] == 6 && v.get("error").is_some() {
            bail!("Codex отклонил запрос. Проверьте доступ и выбранную модель.");
        }
        let p = &v["params"];
        if p["threadId"] != thread {
            return Ok(false);
        }
        let item = &p["item"];
        match v["method"].as_str().unwrap_or_default() {
            "turn/started" => self.id = p["turn"]["id"].as_str().map(String::from),
            "item/agentMessage/delta" => progress(owner, |s| {
                s.partial.push_str(p["delta"].as_str().unwrap_or(""))
            }),
            "item/started" => {
                let label = match item["type"].as_str().unwrap_or_default() {
                    "webSearch" => "Ищу открытые источники…",
                    "commandExecution" => "Работаю в терминале…",
                    "mcpToolCall" => match item["tool"].as_str() {
                        Some("pick" | "search") => "Подбираю закупки…",
                        Some("knowledge_get" | "notes_search") => "Сверяю знания и заметки…",
                        Some("kanzo_boards") => "Проверяю доски закупки…",
                        Some("project_link") => "Добавляю закупку на доску…",
                        Some("research_get" | "research_enqueue" | "research_update")
                            if item["server"] == crate::codex::KANBAN =>
                        {
                            let args = &item["arguments"];
                            if let Some(id) = args["id"].as_str() {
                                // Batch searches have no single task. Publish the current key only.
                                progress(owner, |s| s.research = Some(json!({"id":id})));
                            }
                            if item["tool"] == "research_update" {
                                "Обновляю расчёт и журнал…"
                            } else {
                                "Проверяю исследование…"
                            }
                        }
                        Some("offers" | "price_list") => "Сверяю цены и предложения…",
                        _ => "Проверяю данные закупок…",
                    },
                    "collabAgentToolCall" | "subAgentActivity" => {
                        "Идёт исследование с субагентами…"
                    }
                    "contextCompaction" => "Сжимаю контекст…",
                    _ => "Агент работает…",
                };
                progress(owner, |s| s.progress = label.into());
            }
            "item/completed" => match item["type"].as_str().unwrap_or_default() {
                "mcpToolCall" => {
                    if let Some(message) = tool_event(item) {
                        record("event", &message)?;
                    }
                }
                "agentMessage" => {
                    if let Some(text) = item["text"].as_str().filter(|s| !s.trim().is_empty()) {
                        record("assistant", text)?;
                        self.answered = true;
                        self.question = text
                            .trim_start_matches(['*', ' ', '#'])
                            .starts_with("Вопрос к вам");
                        self.owner_question = self
                            .question
                            .then(|| text.trim().chars().take(4000).collect());
                    }
                    progress(owner, |s| s.partial.clear());
                }
                "collabAgentToolCall" | "subAgentActivity" => {
                    let previous = self.spawned.len();
                    if item["tool"] == "spawnAgent" && item["status"] == "completed" {
                        for id in item["receiverThreadIds"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                        {
                            self.spawned.insert(id.into());
                        }
                    } else if item["kind"] == "started"
                        && let Some(id) = item["agentThreadId"].as_str()
                    {
                        self.spawned.insert(id.into());
                    }
                    if previous != self.spawned.len() {
                        progress(owner, |live| live.helpers = self.spawned.len());
                        record(
                            "event",
                            &format!(
                                "Запущено субагентов за этот запрос — {}",
                                self.spawned.len()
                            ),
                        )?;
                    }
                }
                "contextCompaction" => self.compacted = true,
                _ => (),
            },
            "thread/compacted" => self.compacted = true,
            "turn/completed" => {
                let turn = &p["turn"];
                if self.id.as_deref().is_some_and(|id| turn["id"] != id) {
                    return Ok(false);
                }
                match turn["status"].as_str() {
                    Some("completed") => return Ok(true),
                    Some("interrupted") => bail!("Работа остановлена."),
                    _ => bail!(
                        "Codex не завершил запрос. {}",
                        turn["error"]["message"]
                            .as_str()
                            .unwrap_or("Проверьте подключение и лимиты Codex.")
                            .chars()
                            .take(400)
                            .collect::<String>()
                    ),
                }
            }
            _ => (),
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writes_are_reported_from_results_without_private_arguments() {
        let mut item = json!({"server":crate::codex::KANBAN,"tool":"price_upsert","status":"failed",
            "arguments":{"items":[{"sku":"private"},{}]},"error":{"message":"user rejected MCP tool call"}});
        assert_eq!(
            tool_event(&item).unwrap(),
            "Цены не записаны в справочник · запись не разрешена · позиций в запросе 2"
        );
        item["tool"] = json!("research_update");
        item["status"] = json!("completed");
        item["error"] = Value::Null;
        item["result"] = json!({"isError":true});
        assert_eq!(tool_event(&item).unwrap(), "Не удалось обновить журнал");
        item["result"]["isError"] = json!(false);
        assert_eq!(tool_event(&item).unwrap(), "Запись в журнале сохранена");
        item["tool"] = json!("price_list");
        assert!(tool_event(&item).is_none());
        item["tool"] = json!("card_save");
        item["server"] = json!("other");
        assert!(tool_event(&item).is_none());
    }
    #[test]
    fn only_parent_replies_and_confirmed_spawns_enter_history() -> Result<()> {
        let mut turn = Turn::default();
        let mut rows = Vec::new();
        let mut handle = |method: &str, thread: &str, item: Value| {
            turn.event(
                "ours",
                "ours",
                &json!({"method":method,"params":{"threadId":thread,"item":item}}),
                |kind, s| {
                    rows.push((kind.to_owned(), s.to_owned()));
                    Ok(())
                },
            )
        };
        handle(
            "item/completed",
            "child",
            json!({"type":"agentMessage","text":"private child text"}),
        )?;
        handle(
            "item/completed",
            "ours",
            json!({"type":"reasoning","text":"private"}),
        )?;
        handle(
            "item/completed",
            "ours",
            json!({"type":"collabAgentToolCall","tool":"spawnAgent","status":"completed","receiverThreadIds":["child"]}),
        )?;
        handle(
            "item/completed",
            "ours",
            json!({"type":"agentMessage","text":"Ответ"}),
        )?;
        handle(
            "item/completed",
            "ours",
            json!({"type":"contextCompaction"}),
        )?;
        for id in ["child", "second"] {
            handle(
                "item/completed",
                "ours",
                json!({"type":"subAgentActivity","kind":"started","agentThreadId":id}),
            )?;
        }
        assert!(turn.compacted && turn.answered);
        assert_eq!(turn.spawned.len(), 2);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].1, "Ответ");
        assert!(turn.event("ours","ours",&json!({"method":"turn/completed","params":{"threadId":"ours","turn":{"status":"completed"}}}),|_,_| unreachable!())?);
        Ok(())
    }
    #[test]
    fn rejected_and_interrupted_turns_are_not_successes() {
        for v in [
            json!({"id":6,"error":{"code":-32602}}),
            json!({"method":"turn/completed","params":{"threadId":"t","turn":{"status":"interrupted"}}}),
        ] {
            assert!(
                Turn::default()
                    .event("t", "t", &v, |_, _| unreachable!())
                    .is_err()
            );
        }
    }
}
