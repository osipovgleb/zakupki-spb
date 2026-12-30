//! Only native menu actions can change Codex configuration.
use crate::services;
use anyhow::{Context, Result, ensure};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult};
use serde_json::{Value, json};
use std::{
    env,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
};

pub(crate) const KANBAN: &str = "zakaz-spb-kanban";
pub(crate) const REGISTRY: &str = "zakaz-spb-registry";
pub(crate) const SERVERS: [(&str, &str); 2] = [(KANBAN, "kanban"), (REGISTRY, "registry")];

pub(crate) struct Codex {
    program: PathBuf,
    adapter: PathBuf,
    home: Option<PathBuf>,
}

impl Codex {
    pub(crate) fn find() -> Result<Self> {
        let home = env::home_dir().context("Нет домашней папки")?;
        let program=[
            "/Applications/Codex.app/Contents/Resources/codex".into(),
            "/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex".into(),
            home.join(".local/bin/codex"),
            "/opt/homebrew/bin/codex".into(),
            "/usr/local/bin/codex".into()
        ].into_iter().find(|p: &PathBuf| p.is_file()).context("Установите Codex CLI и повторите подключение.")?;
        Ok(Self {
            program,
            adapter: services::binary("zakupki-mcp")?,
            home: env::var_os("CODEX_HOME").map(Into::into),
        })
    }

    pub(crate) fn command(&self) -> Command {
        let mut c = Command::new(&self.program);
        if let Some(dir) = &self.home {
            c.env("CODEX_HOME", dir);
        }
        // The npm installation uses /usr/bin/env node. Finder has a short PATH.
        c.env(
            "PATH",
            "/opt/homebrew/bin:/opt/homebrew/opt/node@24/bin:/usr/local/bin:/usr/bin:/bin",
        );
        c
    }

    fn cli(&self, args: &[&str]) -> Result<Vec<u8>> {
        let output = self
            .command()
            .arg("mcp")
            .args(args)
            .stdin(Stdio::null())
            .output()?;
        ensure!(
            output.status.success(),
            "Codex CLI не выполнил команду mcp {}. Проверьте настройки Codex.",
            args[0]
        );
        Ok(output.stdout)
    }

    // Validate both names before changing either entry. A partial configuration
    // can be completed or removed without touching unrelated Codex servers.
    fn connected(&self) -> Result<Vec<&'static str>> {
        let entries: Vec<Value> = serde_json::from_slice(&self.cli(&["list", "--json"])?)?;
        let mut found = vec![];
        for (name, part) in SERVERS {
            let Some(item) = entries.iter().find(|v| v["name"] == name) else {
                continue;
            };
            let t = &item["transport"];
            ensure!(
                t["type"] == "stdio"
                    && t["command"] == json!(self.adapter)
                    && t["args"] == json!([part, "stdio"]),
                "Имя {name} уже занято другой настройкой Codex. Она сохранена."
            );
            ensure!(
                item["enabled"] == true,
                "Сервер {name} отключён в настройках Codex."
            );
            found.push(name);
        }
        Ok(found)
    }

    fn change(&self, enable: bool) -> Result<()> {
        let current = self.connected()?;
        for (name, part) in SERVERS {
            if current.contains(&name) == enable {
                continue;
            }
            if enable {
                self.cli(&[
                    "add",
                    name,
                    "--",
                    self.adapter.to_str().context("Путь к MCP")?,
                    part,
                    "stdio",
                ])?;
            } else {
                self.cli(&["remove", name])?;
            }
        }
        ensure!(
            self.connected()?.len() == if enable { SERVERS.len() } else { 0 },
            "Проверьте настройки серверов закупок в Codex."
        );
        Ok(())
    }

    fn probe(&self) -> Result<usize> {
        let mut count = 0;
        for (name, part) in SERVERS {
            count += self
                .probe_part(name, part)
                .with_context(|| format!("Не отвечает {name}"))?;
        }
        Ok(count)
    }

    // Exercise both local services without fetching tenders or echoing private data.
    fn probe_part(&self, name: &str, part: &str) -> Result<usize> {
        let mut child = Command::new(&self.adapter)
            .args([part, "stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let result = (|| -> Result<usize> {
            let mut tx = child.stdin.take().unwrap();
            let mut rx = BufReader::new(child.stdout.take().unwrap());
            let mut send = |id: i64, method: &str, params: Value| -> Result<Value> {
                let mut msg = json!({"jsonrpc":"2.0","method":method,"params":params});
                if id != 0 {
                    msg["id"] = json!(id);
                }
                writeln!(tx, "{msg}")?;
                if id == 0 {
                    return Ok(Value::Null);
                }
                loop {
                    let mut line = String::new();
                    ensure!(rx.read_line(&mut line)? > 0, "MCP закрыл соединение");
                    let reply: Value = serde_json::from_str(&line)?;
                    if reply["id"] == id {
                        ensure!(
                            reply.get("result").is_some() && reply["result"]["isError"] != true,
                            "Ошибка MCP при проверке {method}"
                        );
                        return Ok(reply["result"].clone());
                    }
                }
            };
            let info = send(
                1,
                "initialize",
                json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"zakaz-check","version":"1"}}),
            )?;
            ensure!(
                info["serverInfo"]["name"] == name,
                "Неверное имя сервера MCP"
            );
            send(0, "notifications/initialized", json!({}))?;
            let list = send(2, "tools/list", json!({}))?;
            let count = list["tools"]
                .as_array()
                .context("Нет инструментов MCP")?
                .len();
            let tool = if name == KANBAN {
                "board"
            } else {
                "feed_status"
            };
            let result = send(3, "tools/call", json!({"name":tool,"arguments":{}}))?;
            let data = &result["structuredContent"];
            ensure!(
                if name == KANBAN {
                    data["items"].is_array()
                } else {
                    data["refreshing"].is_boolean()
                },
                "Некорректный ответ {tool}"
            );
            Ok(count)
        })();
        let _ = child.kill();
        let _ = child.wait();
        result
    }
}

pub fn action(window: &tauri::WebviewWindow, id: &str) -> Result<()> {
    let cli = Codex::find()?;
    let connected = cli.connected()?;
    let mut status = match connected.len() {
        2 => "Оба сервера подключены к Codex.".to_owned(),
        1 => format!(
            "Подключён только {}. Выберите «Codex → Подключить…» для второго сервера.",
            connected[0]
        ),
        _ => "Чтобы добавить серверы, выберите «Codex → Подключить…».".to_owned(),
    };
    match id {
        "connect" if connected.len() < SERVERS.len() => {
            let text = format!(
                "Подключить {KANBAN} и {REGISTRY} к Codex?\n\n{}\n\nCodex сможет читать реестр и изменять локальные закупки, задачи и другие данные открытого приложения.",
                cli.adapter.display()
            );
            if !confirm(window, &text, "Подключить") {
                return Ok(());
            }
            cli.probe()?;
            cli.change(true)?;
            status = "Серверы подключены. Откройте новый чат в Codex.".to_owned();
        }
        "disconnect" => {
            if connected.is_empty() {
                notice(window, "Codex", "Серверы ещё не подключены.");
            } else if confirm(
                window,
                &format!(
                    "Убрать {} из настроек Codex? База и карточки сохранятся.",
                    connected.join(", ")
                ),
                "Отключить",
            ) {
                cli.change(false)?;
                notice(
                    window,
                    "Codex отключён",
                    "Подключения удалены. Для завершения открытых сеансов перезапустите Codex.",
                );
            }
            return Ok(());
        }
        _ => (),
    }
    let count = cli.probe()?;
    notice(
        window,
        "Связь с приложением проверена",
        &format!(
            "MCP отвечает. Доступно инструментов — {count}. Список закупок и состояние ленты доступны.\n\n{status}"
        ),
    );
    Ok(())
}

pub fn notice(window: &tauri::WebviewWindow, title: &str, text: &str) {
    MessageDialog::new()
        .set_parent(window)
        .set_title(title)
        .set_description(text)
        .show();
}
pub(crate) fn confirm(window: &tauri::WebviewWindow, text: &str, button: &str) -> bool {
    let result = MessageDialog::new()
        .set_parent(window)
        .set_title("Zakaz SPB · Codex")
        .set_description(text)
        .set_buttons(MessageButtons::OkCancelCustom(
            button.into(),
            "Отмена".into(),
        ))
        .show();
    result == MessageDialogResult::Custom(button.into()) || result == MessageDialogResult::Ok
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the running app and a local Codex CLI"]
    fn isolated_registration() -> Result<()> {
        let dir = env::temp_dir().join(format!("zakaz-codex-{}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let mut cli = Codex::find()?;
        cli.home = Some(dir.clone());
        cli.adapter = env::var_os("ZAKAZ_TEST_ADAPTER")
            .context("Missing test adapter")?
            .into();
        assert!(cli.connected()?.is_empty());
        cli.change(true)?;
        cli.change(true)?;
        assert_eq!(cli.connected()?, [KANBAN, REGISTRY]);
        assert!(cli.probe()? >= 20);
        cli.change(false)?;
        cli.cli(&[
            "add",
            KANBAN,
            "--",
            cli.adapter.to_str().unwrap(),
            "kanban",
            "stdio",
        ])?;
        assert_eq!(cli.connected()?, [KANBAN]);
        cli.change(true)?;
        assert_eq!(cli.connected()?, [KANBAN, REGISTRY]);
        cli.change(false)?;
        cli.cli(&["add", REGISTRY, "--", "/usr/bin/false"])?;
        assert!(cli.change(false).is_err());
        assert!(cli.change(true).is_err());
        assert!(
            String::from_utf8(cli.cli(&["get", REGISTRY, "--json"])?)?.contains("/usr/bin/false")
        );
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
