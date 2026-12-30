//! Only the worker that owns the active Codex transport may steer its turn.
//! A handoff drops the route, so a delayed click cannot reach a different agent.
use super::{RUNNING, Server, progress};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

pub(super) struct Active {
    pub turn: String,
    inbox: mpsc::SyncSender<Prompt>,
}
struct Prompt {
    text: String,
    reply: mpsc::Sender<Result<Value>>,
}

pub(super) fn send(data: &Value) -> Result<Value> {
    let owner = data["thread"].as_str().context("Выберите чат")?;
    let text = data["prompt"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 65536)
        .context("Напишите уточнение до 64 КБ")?;
    let (reply, answer) = mpsc::channel();
    let changed = "Агент уже сменил этап. Проверьте получателя и отправьте уточнение ещё раз.";
    {
        let running = RUNNING.lock().unwrap();
        let active = running
            .get(owner)
            .filter(|s| !s.stop)
            .and_then(|s| s.active.as_ref())
            .context(changed)?;
        ensure!(data["activeTurn"] == active.turn, "{changed}");
        active
            .inbox
            .try_send(Prompt {
                text: text.to_owned(),
                reply,
            })
            .map_err(|_| anyhow::anyhow!("Сейчас уточнение принять нельзя. Повторите отправку."))?;
    }
    answer.recv().context(changed)?
}

pub(super) struct Route<'a> {
    owner: &'a str,
    thread: &'a str,
    enabled: bool,
    turn: String,
    queue: Option<mpsc::Receiver<Prompt>>,
    pending: Option<(Prompt, Instant)>,
    serial: u64,
}
impl<'a> Route<'a> {
    pub fn new(owner: &'a str, thread: &'a str, enabled: bool) -> Self {
        Self {
            owner,
            thread,
            enabled,
            turn: String::new(),
            queue: None,
            pending: None,
            serial: 0,
        }
    }

    pub fn bind(&mut self, turn: &str) {
        if !self.enabled || self.queue.is_some() {
            return;
        }
        let (inbox, queue) = mpsc::sync_channel(1);
        self.queue = Some(queue);
        self.turn = turn.to_owned();
        progress(self.owner, |s| {
            s.active = Some(Active {
                turn: self.turn.clone(),
                inbox,
            })
        });
    }

    fn next(&mut self) -> Option<Value> {
        if let Some((_, start)) = &self.pending {
            if start.elapsed() < Duration::from_secs(20) {
                return None;
            }
            if let Some((prompt, _)) = self.pending.take() {
                let _ = prompt.reply.send(Err(anyhow::anyhow!(
                    "Codex не подтвердил получение. Проверьте чат перед повторной отправкой."
                )));
            }
        }
        let prompt = self.queue.as_ref()?.try_recv().ok()?;
        self.serial += 1;
        let request = json!({"id":format!("steer-{}-{}",self.turn,self.serial),"method":"turn/steer",
            "params":{"threadId":self.thread,"expectedTurnId":self.turn,"input":[{"type":"text","text":prompt.text}]}});
        self.pending = Some((prompt, Instant::now()));
        Some(request)
    }

    pub fn dispatch(&mut self, server: &mut Server) -> Result<()> {
        if let Some(request) = self.next() {
            server.write(request)?;
        }
        Ok(())
    }

    pub fn acknowledge(
        &mut self,
        v: &Value,
        mut record: impl FnMut(&str, &str) -> Result<()>,
    ) -> bool {
        if self.pending.is_none() || v["id"] != format!("steer-{}-{}", self.turn, self.serial) {
            return false;
        }
        let (prompt, _) = self.pending.take().unwrap();
        let answer = if v["result"]["turnId"] == self.turn && v.get("error").is_none() {
            let saved = record("user", &prompt.text).is_ok();
            Ok(json!({"saved":saved}))
        } else {
            Err(anyhow::anyhow!(
                "Codex отклонил уточнение. Проверьте текущий этап и повторите отправку."
            ))
        };
        let _ = prompt.reply.send(answer);
        true
    }
}
impl Drop for Route<'_> {
    fn drop(&mut self) {
        progress(self.owner, |s| {
            s.active = None;
            s.partial.clear();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{Live, Turn};

    #[test]
    fn specialist_stream_and_steering_use_the_owner_chat_only() -> Result<()> {
        let owner = "steering-test";
        RUNNING
            .lock()
            .unwrap()
            .insert(owner.into(), Live::default());
        let mut route = Route::new(owner, "buyer", true);
        route.bind("turn-2");
        let request = json!({"thread":owner,"prompt":"Проверь доставку","activeTurn":"turn-2"});
        assert!(send(&json!({"activeTurn":"turn-1","thread":owner,"prompt":"late"})).is_err());
        let mut turn = Turn::default();
        for (thread, delta) in [("other", "ignore"), ("buyer", "Сверяю")] {
            turn.event("buyer",owner,&json!({"method":"item/agentMessage/delta","params":{"threadId":thread,"delta":delta}}),|_,_|unreachable!())?;
        }
        turn.event("buyer",owner,&json!({"method":"item/started","params":{"threadId":"buyer","item":{"type":"webSearch"}}}),|_,_|unreachable!())?;
        {
            let running = RUNNING.lock().unwrap();
            assert_eq!(running[owner].partial, "Сверяю");
            assert!(running[owner].progress.contains("источники"));
        }
        for ok in [true, false] {
            let req = request.clone();
            let waiter = std::thread::spawn(move || send(&req));
            let mut msg = None;
            for _ in 0..200 {
                msg = route.next();
                if msg.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let msg = msg.unwrap();
            assert_eq!(msg["method"], "turn/steer");
            assert_eq!(msg["params"]["threadId"], "buyer");
            assert_eq!(msg["params"]["expectedTurnId"], "turn-2");
            assert_eq!(msg["params"]["input"][0]["text"], request["prompt"]);
            assert!(!route.acknowledge(&json!({"id":6}), |_, _| unreachable!()));
            let mut saved = false;
            let response = if ok {
                json!({"id":msg["id"],"result":{"turnId":"turn-2"}})
            } else {
                json!({"id":msg["id"],"error":{"code":-32600}})
            };
            assert!(route.acknowledge(&response, |role, s| {
                assert_eq!(role, "user");
                assert_eq!(s, "Проверь доставку");
                saved = true;
                Ok(())
            }));
            assert_eq!(waiter.join().unwrap().is_ok(), ok);
            assert_eq!(saved, ok);
        }
        drop(route);
        assert!(send(&request).is_err());
        let state = RUNNING.lock().unwrap().remove(owner).unwrap();
        assert!(state.partial.is_empty());
        Ok(())
    }
}
