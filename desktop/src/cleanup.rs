//! Data management is native-only. The app stops services before moving Kanzo
//! or taking a database backup, then brings them back even on a failed cleanup.
use crate::{agents, codex, services};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::Write,
    process::{Command, Stdio},
    sync::RwLock,
    time::{SystemTime, UNIX_EPOCH},
};

pub static ACCESS: RwLock<()> = RwLock::new(());

pub fn preview() -> Result<Value> {
    let mut data = agents::post("cleanup_preview", json!({}))?;
    let board = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .get("http://127.0.0.1:18784/api/board?project=all&done=all")
        .send()?
        .error_for_status()?
        .json::<Value>()?;
    for area in data["items"]
        .as_array_mut()
        .context("Нет списка разделов")?
    {
        if area["key"] == "projects" {
            area["count"] = json!(
                board["projects"].as_array().map_or(0, Vec::len)
                    + board["tasks"].as_array().map_or(0, Vec::len)
            );
        }
        if area["key"] == "files" {
            let folder = services::data()?.join("Agents");
            area["count"] = json!(if folder.is_dir() && !folder.is_symlink() {
                std::fs::read_dir(folder)?.count()
            } else {
                0
            });
        }
    }
    Ok(data)
}

fn offline(keys: &BTreeSet<String>, stamp: u64) -> Result<()> {
    let mut child = Command::new(services::binary("zakupki-store")?)
        .arg("--clear-local")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let write = writeln!(
        child.stdin.take().context("Нет связи с хранилищем")?,
        "{}",
        json!({"keys":keys,"stamp":stamp})
    );
    let output = child.wait_with_output()?;
    write?;
    ensure!(
        output.status.success(),
        "Не удалось очистить данные. {}",
        String::from_utf8_lossy(&output.stderr)
            .chars()
            .take(320)
            .collect::<String>()
    );
    Ok(())
}

pub fn apply(window: &tauri::WebviewWindow, data: Value) -> Result<Value> {
    let _guard = ACCESS
        .try_write()
        .map_err(|_| anyhow::anyhow!("Дождитесь завершения текущей операции."))?;
    ensure!(
        !agents::busy(),
        "Остановите активные запросы в чатах или дождитесь их завершения."
    );
    let keys: BTreeSet<String> = serde_json::from_value(data["keys"].clone())?;
    let inventory = preview()?;
    let areas = inventory["items"]
        .as_array()
        .context("Нет списка разделов")?;
    let selected: Vec<_> = areas
        .iter()
        .filter(|a| keys.contains(a["key"].as_str().unwrap_or("")))
        .collect();
    ensure!(
        !keys.is_empty() && keys.len() == selected.len(),
        "Проверьте выбранные разделы"
    );
    let mut lines = Vec::new();
    for a in &selected {
        let key = a["key"].as_str().unwrap();
        ensure!(
            a["count"] == data["counts"][key],
            "Состав данных изменился. Обновите список перед очисткой."
        );
        ensure!(
            a["requires"]
                .as_array()
                .unwrap()
                .iter()
                .all(|k| keys.contains(k.as_str().unwrap())),
            "Выберите все зависимые разделы"
        );
        let count = a["count"]
            .as_u64()
            .map(|n| format!(" · {n}"))
            .unwrap_or_default();
        lines.push(format!("• {}{count}", a["label"].as_str().unwrap()));
    }
    let all = keys.len() == areas.len();
    let warning = if all {
        "Очистить все рабочие данные приложения?"
    } else {
        "Очистить выбранные разделы?"
    };
    let notice = format!(
        "{warning}\n\n{}\n\nСлужбы перезапустятся. Резервная копия останется в папке данных. Вход и сессии Codex сохранятся.",
        lines.join("\n")
    );
    if !codex::confirm(
        window,
        &notice,
        if all {
            "Очистить всё"
        } else {
            "Очистить выбранное"
        },
    ) {
        return Ok(json!({"cancelled":true}));
    }
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
    let mut current = services::SUPERVISOR.lock().unwrap();
    ensure!(current.is_some(), "Приложение завершает работу");
    drop(current.take());
    let result = offline(&keys, stamp);
    *current = Some(services::Supervisor::start().context(
        "Не удалось перезапустить службы. Откройте приложение заново и проверьте папку данных.",
    )?);
    result?;
    Ok(json!({"backup":format!("backup-{stamp}")}))
}
