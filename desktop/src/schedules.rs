//! Only the native, confirmed UI may create or modify recurring assignments.
//! No timers or shell commands are registered with macOS.
use crate::{agents, codex};
use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::WebviewWindow;

fn store(data: Value) -> Result<Value> {
    agents::post("schedule", data)
}

pub fn command(window: &WebviewWindow, op: &str, mut data: Value) -> Result<Value> {
    if op == "schedules" {
        return store(json!({"action":"schedules"}));
    }
    let name = data["name"].as_str().unwrap_or_default();
    let (notice, label) = match op {
        "schedule_save" => {
            let prompt = data["prompt"].as_str().unwrap_or_default();
            ensure!(
                data["task"].is_null() && !prompt.is_empty(),
                "Проверьте текст расписания"
            );
            (
                format!(
                    "Сохранить регулярный запуск «{name}»?\n\n{} · {} · {} МСК\n\n{}{}\n\nКаждый запуск использует лимит Codex и получит доступ к данным закупок без нового подтверждения. Полный доступ к Mac не выдаётся.",
                    data["agent"].as_str().unwrap_or_default(),
                    data["model"].as_str().unwrap_or_default(),
                    data["cron"].as_str().unwrap_or_default(),
                    prompt.chars().take(500).collect::<String>(),
                    if prompt.chars().count() > 500 {
                        "…"
                    } else {
                        ""
                    }
                ),
                "Сохранить",
            )
        }
        "schedule_delete" => (
            format!("Удалить расписание «{name}»? Предыдущие чаты сохранятся."),
            "Удалить",
        ),
        "schedule_toggle" if data["enabled"] == true => (
            format!("Возобновить автоматические запуски «{name}» с использованием лимита Codex?"),
            "Возобновить",
        ),
        "schedule_toggle" => {
            return store(
                json!({"action":op,"name":name,"version":data["version"],"enabled":false}),
            );
        }
        _ => anyhow::bail!("Нет такой команды расписания"),
    };
    if !codex::confirm(window, &notice, label) {
        return Ok(json!({"cancelled":true}));
    }
    if op == "schedule_save" {
        data.as_object_mut().unwrap().remove("task");
        store(json!({"action":op,"plan":data}))
    } else {
        data["action"] = json!(op);
        store(data)
    }
}

fn tick(window: &WebviewWindow, minute: u64) -> Result<()> {
    let _guard = crate::cleanup::ACCESS
        .try_read()
        .map_err(|_| anyhow::anyhow!("Идёт очистка данных"))?;
    let due = store(json!({"action":"schedule_claim","minute":minute}))?;
    for plan in due["items"].as_array().into_iter().flatten() {
        if plan["thread"].as_str().is_some_and(agents::running) {
            continue;
        }
        let mut result = json!({"action":"schedule_result","name":plan["name"],"version":plan["version"],"minute":minute});
        match agents::submit(window, "scheduled", plan) {
            Ok(v) => result["thread"] = v["thread"].clone(),
            Err(error) => result["error"] = json!(error.to_string()),
        }
        if store(result).is_err() {
            eprintln!("Не удалось обновить журнал расписания");
        }
    }
    Ok(())
}

pub fn start(window: WebviewWindow) {
    std::thread::spawn(move || {
        let mut checked = None;
        loop {
            let minute = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                / 60;
            if checked != Some(minute) && tick(&window, minute).is_ok() {
                checked = Some(minute);
            }
            let _ = agents::followups(&window);
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}
