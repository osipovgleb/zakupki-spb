// Only the explicit chat controls can ask macOS to navigate. Never forward an
// arbitrary URI from generated Markdown to Launch Services.
use super::store;
use crate::services;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

fn thread_url(id: &str) -> Result<String> {
    ensure!(
        id.len() == 36
            && id.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            }),
        "Неверный номер чата Codex"
    );
    Ok(format!("codex://threads/{id}"))
}

pub(super) fn open_codex(data: &Value) -> Result<Value> {
    let thread = data["thread"].as_str().context("Выберите чат")?;
    let url = thread_url(thread)?;
    // Check ownership without reading the messages.
    store(json!({"action":"get","thread":thread,"before":1}))?;
    let status = Command::new("/usr/bin/open").arg(url).status()?;
    ensure!(
        status.success(),
        "Не удалось открыть диалог. Проверьте, установлен ли Codex на Mac."
    );
    Ok(json!({}))
}

fn agent_file(root: &Path, link: &str) -> Result<PathBuf> {
    let url = tauri::Url::parse(link)?;
    ensure!(
        url.scheme() == "file" && url.host().is_none() && !root.is_symlink(),
        "Нужен локальный файл агента"
    );
    let path = url
        .to_file_path()
        .ok()
        .context("Некорректный путь к файлу")?;
    let message = "Файл не найден в рабочей папке агента";
    ensure!(path.starts_with(root), message);
    let file = path.canonicalize().context(message)?;
    ensure!(
        file.starts_with(root.canonicalize()?) && file.is_file(),
        message
    );
    Ok(file)
}

pub(super) fn reveal_file(data: &Value) -> Result<Value> {
    let url = data["url"].as_str().context("Выберите файл")?;
    let path = agent_file(&services::data()?.join("Agents"), url)?;
    let status = Command::new("/usr/bin/open").arg("-R").arg(path).status()?;
    ensure!(status.success(), "Не удалось показать файл в Finder");
    Ok(json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_uses_only_a_thread_id() {
        let id = "01234567-89ab-7abc-89ab-0123456789ab";
        assert_eq!(thread_url(id).unwrap(), format!("codex://threads/{id}"));
        for invalid in [
            "",
            "new",
            "../settings",
            "codex://threads/new",
            &format!("{id}?q=test"),
            &id.replace('7', "/"),
        ] {
            assert!(thread_url(invalid).is_err());
        }
    }

    #[test]
    fn only_local_agent_files_can_be_revealed() -> Result<()> {
        use std::{fs, os::unix::fs::symlink};
        let tmp = std::env::temp_dir().join(format!("zakaz-links-{}", std::process::id()));
        fs::create_dir(&tmp)?;
        let root = tmp.join("Agents");
        fs::create_dir(&root)?;
        let file = root.join("Расчёт 1.html");
        let other = tmp.join("private");
        let link = root.join("link");
        fs::write(&file, "")?;
        fs::write(&other, "")?;
        symlink(&other, &link)?;
        let url = |path: &Path| tauri::Url::from_file_path(path).unwrap().to_string();
        assert_eq!(agent_file(&root, &url(&file))?, file.canonicalize()?);
        for path in [
            &other,
            &link,
            &root,
            &root.join("../private"),
            &root.join("missing"),
        ] {
            assert!(agent_file(&root, &url(path)).is_err());
        }
        for bad in [
            "file://example.org/file",
            "https://example.org",
            "codex://threads/new",
        ] {
            assert!(agent_file(&root, bad).is_err());
        }
        fs::remove_dir_all(tmp)?;
        Ok(())
    }
}
