//! Codex owns the device grant, credentials and model catalogue. No token crosses the webview.
use crate::codex::{self, Codex};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

pub(crate) struct Server {
    child: Child,
    lines: Receiver<Value>,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    pub fn connect() -> Result<Self> {
        let mut child = Codex::find()?
            .command()
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Не удалось запустить Codex")?;
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::sync_channel(32);
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(value) = serde_json::from_str(&line)
                    && tx.send(value).is_err()
                {
                    break;
                }
            }
        });
        let mut server = Self { child, lines };
        server.request(
            1,
            "initialize",
            json!({"clientInfo":{"name":"zakaz_spb","version":env!("CARGO_PKG_VERSION")}}),
        )?;
        server.write(json!({"method":"initialized"}))?;
        Ok(server)
    }

    pub fn write(&mut self, body: Value) -> Result<()> {
        writeln!(self.child.stdin.as_mut().unwrap(), "{body}")?;
        Ok(())
    }

    pub fn poll(&self) -> Result<Option<Value>> {
        match self.lines.recv_timeout(Duration::from_millis(300)) {
            Ok(v) => Ok(Some(v)),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(_) => anyhow::bail!("Codex закрыл соединение. Повторите запрос в этом чате."),
        }
    }

    fn receive(&self, seconds: u64, accept: impl Fn(&Value) -> bool) -> Result<Value> {
        let until = Instant::now() + Duration::from_secs(seconds);
        loop {
            let v = self
                .lines
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .context("Codex не ответил. Повторите попытку.")?;
            if accept(&v) {
                return Ok(v);
            }
        }
    }

    pub fn request(&mut self, id: u32, method: &str, params: Value) -> Result<Value> {
        self.write(json!({"method":method,"id":id,"params":params}))?;
        let mut response = self.receive(60, |v| v["id"] == id && v.get("method").is_none())?;
        ensure!(
            response.get("result").is_some(),
            "Codex не выполнил {method}. Проверьте версию и настройки Codex."
        );
        Ok(response["result"].take())
    }

    fn signed_in(&mut self) -> Result<bool> {
        Ok(self.request(2, "account/read", json!({"refreshToken":false}))?["account"].is_object())
    }
}

pub(crate) fn speed_id(id: &str) -> &str {
    if id == "fast" { "priority" } else { id }
}

fn model_info(m: &Value) -> Option<Value> {
    let name = m["model"]
        .as_str()
        .filter(|s| !s.is_empty() && m["hidden"] != true)?;
    let efforts: Vec<_> = m["supportedReasoningEfforts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["reasoningEffort"].as_str())
        .collect();
    let listed = m["serviceTiers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tier| Some((tier["id"].as_str()?, tier["name"].as_str())));
    let additional = m["additionalSpeedTiers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|id| (id, Some(id)));
    let mut seen = std::collections::HashSet::new();
    let tiers: Vec<_> = listed
        .chain(additional)
        .map(|(id, name)| (speed_id(id), name))
        .filter(|(id, _)| seen.insert(*id))
        .map(|(id, name)| json!({"id":id,"name":name}))
        .collect();
    Some(
        json!({"id":name,"default":m["isDefault"]==true,"efforts":efforts,"speeds":tiers,
        "effort":m["defaultReasoningEffort"],"speed":m["defaultServiceTier"],
        "subagents":m["multiAgentVersion"]!="disabled"}),
    )
}

pub fn catalog(server: &mut Server) -> Result<Vec<Value>> {
    let mut models = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut cursor = Value::Null;
    loop {
        let list = server.request(
            3,
            "model/list",
            json!({"cursor":cursor,"includeHidden":false}),
        )?;
        models.extend(
            list["data"]
                .as_array()
                .context("Нет списка моделей Codex")?
                .iter()
                .filter_map(model_info),
        );
        let Some(next) = list["nextCursor"].as_str().filter(|x| !x.is_empty()) else {
            break;
        };
        ensure!(
            seen.insert(next.to_owned()),
            "Codex повторил страницу списка моделей"
        );
        cursor = json!(next);
    }
    ensure!(!models.is_empty(), "В Codex нет доступных моделей");
    models.sort_by_key(|m| m["default"] != true);
    Ok(models)
}

pub fn status() -> Result<Value> {
    let mut server = Server::connect()?;
    if !server.signed_in()? {
        return Ok(json!({"signedIn":false}));
    }
    Ok(json!({"signedIn":true,"models":catalog(&mut server)?}))
}

pub fn login(window: &tauri::WebviewWindow) -> Result<()> {
    let mut server = Server::connect()?;
    if server.signed_in()? {
        return Ok(());
    }
    if !codex::confirm(
        window,
        "Открыть страницу входа OpenAI? Введите там одноразовый код, который сейчас покажет приложение. Никому его не передавайте.",
        "Получить код",
    ) {
        return Ok(());
    }
    let grant = server.request(
        4,
        "account/login/start",
        json!({"type":"chatgptDeviceCode"}),
    )?;
    let url = grant["verificationUrl"]
        .as_str()
        .context("Нет адреса входа Codex")?;
    let code = grant["userCode"].as_str().context("Нет кода входа Codex")?;
    ensure!(
        url == "https://auth.openai.com/codex/device"
            && grant["loginId"].is_string()
            && (4..=32).contains(&code.len())
            && code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'),
        "Проверьте версию Codex и повторите вход"
    );
    crate::external(&tauri::Url::parse(url)?);
    if !codex::confirm(
        window,
        &format!(
            "Код входа в Codex\n\n{code}\n\nВведите код только на {url}. Вернитесь сюда после подтверждения входа."
        ),
        "Я вошёл",
    ) {
        return Ok(());
    }
    let done = server.receive(45, |v| {
        v["method"] == "account/login/completed" && v["params"]["loginId"] == grant["loginId"]
    })?;
    ensure!(
        done["params"]["success"] == true,
        "Вход отменён или срок действия кода истёк. Запросите новый код."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_dynamic_efforts_and_speed_identifiers() {
        let m=model_info(&json!({"model":"test","supportedReasoningEfforts":[{"reasoningEffort":"future"}],
            "serviceTiers":[{"id":"priority","name":"Fast"}],"additionalSpeedTiers":["fast","ultrafast"],
            "multiAgentVersion":"disabled"})).unwrap();
        assert_eq!(m["efforts"][0], "future");
        assert_eq!(
            m["speeds"],
            json!([{"id":"priority","name":"Fast"},{"id":"ultrafast","name":"ultrafast"}])
        );
        assert_eq!(m["subagents"], false);
        assert!(model_info(&json!({"model":"old","hidden":true})).is_none());
    }
    #[test]
    #[ignore = "reads local Codex login state and model list, no turn"]
    fn local_account() -> Result<()> {
        let state = status()?;
        assert!(state["signedIn"] == false || state["models"][0]["id"].is_string());
        assert!(state.get("account").is_none());
        Ok(())
    }
}
