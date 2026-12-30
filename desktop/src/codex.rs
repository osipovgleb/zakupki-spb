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

const NAME: &str = "zakaz-spb";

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

    fn connected(&self) -> Result<bool> {
        let entries: Vec<Value> = serde_json::from_slice(&self.cli(&["list", "--json"])?)?;
        let Some(item) = entries.iter().find(|v| v["name"] == NAME) else {
            return Ok(false);
        };
        let t = &item["transport"];
        ensure!(
            t["type"] == "stdio"
                && t["command"] == json!(self.adapter)
                && t["args"] == json!(["stdio"]),
            "Имя zakaz-spb уже занято другой настройкой Codex. Она сохранена."
        );
        ensure!(
            item["enabled"] == true,
            "Сервер zakaz-spb отключён в настройках Codex."
        );
        Ok(true)
    }
    fn change(&self, enable: bool) -> Result<()> {
        if self.connected()? == enable {
            return Ok(());
        }
        if enable {
            self.cli(&[
                "add",
                NAME,
                "--",
                self.adapter.to_str().context("Путь к MCP")?,
                "stdio",
            ])?;
        } else {
            self.cli(&["remove", NAME])?;
        }
        ensure!(
            self.connected()? == enable,
            "Проверьте запись zakaz-spb в Codex."
        );
        Ok(())
    }
    // Use the same stdio command as Codex and genuinely read the store. Never echo its rows.
    fn probe(&self) -> Result<usize> {
        let mut child = Command::new(&self.adapter)
            .arg("stdio")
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
            send(
                1,
                "initialize",
                json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"zakaz-check","version":"1"}}),
            )?;
            send(0, "notifications/initialized", json!({}))?;
            let list = send(2, "tools/list", json!({}))?;
            let count = list["tools"]
                .as_array()
                .context("Нет инструментов MCP")?
                .len();
            let board = send(3, "tools/call", json!({"name":"board","arguments":{}}))?;
            ensure!(
                board["structuredContent"]["items"].is_array(),
                "Не удалось прочитать список закупок"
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
    let mut status = if connected {
        "Запись zakaz-spb есть в настройках Codex."
    } else {
        "Чтобы добавить сервер, выберите «Codex → Подключить…»."
    };
    match id {
        "connect" if !connected => {
            let text = format!(
                "Добавить MCP-сервер zakaz-spb в настройки Codex?\n\n{} stdio\n\nCodex сможет читать и изменять закупки, задачи и другие данные приложения, пока приложение открыто.",
                cli.adapter.display()
            );
            if !confirm(window, &text, "Подключить") {
                return Ok(());
            }
            cli.probe()?;
            cli.change(true)?;
            status = "Сервер добавлен. Откройте новый чат в Codex. Если инструменты не появились, перезапустите Codex.";
        }
        "disconnect" => {
            if connected
                && confirm(
                    window,
                    "Убрать сервер zakaz-spb из настроек Codex? База и карточки сохранятся. Открытые сеансы могут работать до перезапуска Codex.",
                    "Отключить",
                )
            {
                cli.change(false)?;
                notice(
                    window,
                    "Codex отключён",
                    "Запись zakaz-spb удалена. Для завершения открытых сеансов перезапустите Codex.",
                );
            } else if !connected {
                notice(window, "Codex", "Сервер ещё не подключён.");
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
            "MCP отвечает. Доступно инструментов — {count}. Список закупок доступен.\n\n{status}"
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
        assert!(!cli.connected()?);
        cli.change(true)?;
        cli.change(true)?;
        assert!(cli.connected()?);
        assert!(cli.probe()? >= 20);
        cli.change(false)?;
        cli.cli(&["add", NAME, "--", "/usr/bin/false"])?;
        assert!(cli.change(false).is_err());
        assert!(cli.change(true).is_err());
        assert!(String::from_utf8(cli.cli(&["get", NAME, "--json"])?)?.contains("/usr/bin/false"));
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
