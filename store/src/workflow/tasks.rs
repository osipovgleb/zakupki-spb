use super::*;

// Older conversations can still ask the owner to finish the agent's work.
// Check the action only. A reason can legitimately mention a risk of refusal.
fn asks_to_close_study(text: &str) -> bool {
    let text = text.to_lowercase();
    if text.contains("research_decline") || text.contains("tender_decide") {
        return true;
    }
    let words: Vec<_> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    (0..words.len()).any(|i| match &words[i..] {
        [verb, "отказ", ..] | [verb, "в", "исследованиях", "отказ", ..] => {
            ["оформи", "отмет", "подтверди"]
                .iter()
                .any(|v| verb.starts_with(v))
        }
        ["отказаться" | "откажитесь", "от", "участия", ..]
        | ["принять" | "примите", "решение", "об", "участии", ..]
        | ["тендер" | "исследование" | "карточку", "в", "архив", ..] => {
            true
        }
        [verb, "тендер" | "исследование" | "карточку" | "задачу", ..] => {
            [
                "архивир",
                "заархивир",
                "закры",
                "закрой",
                "отклони",
                "заверши",
                "отмени",
            ]
            .iter()
            .any(|v| verb.starts_with(v))
        }
        _ => false,
    })
}

pub(super) fn save(db: &Connection, p: &str, id: &str, t: PersonalTask) -> Result<Value> {
    let priority = t.priority.as_deref().unwrap_or("normal");
    ensure!(
        valid_key(&t.key)
            && required(&t.text, 4000)
            && t.reason.as_ref().is_none_or(|s| s.chars().count() <= 1000)
            && matches!(priority, "normal" | "high")
            && t.reminder.as_deref().is_none_or(|s| s.len() == 16
                && chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").is_ok()),
        bad("Проверьте ключ, действие, приоритет и время по Москве")
    );
    if asks_to_close_study(&t.text) {
        let manual: bool = db.query_row(
            "SELECT json_extract(actor,'$.kind') IS 'ui' FROM request_author",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            manual,
            bad(
                "Не поручайте владельцу закрытие исследования. Сохраните рекомендацию через research_update. Для отрицательной рекомендации используйте phase=not_recommended."
            )
        );
    }
    let previous = db
        .query_row(
            "SELECT n.note,n.revision,n.state,n.text FROM personal_tasks a JOIN notes n USING(note)
        WHERE a.profile=?1 AND a.purchase=?2 AND a.task_key=?3",
            params![p, id, t.key],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, u32>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()?;
    let note = if let Some((note, revision, state, text)) = previous {
        if t.revision.is_none() && t.text == text {
            return Ok(json!({"note":note,"revision":revision,"state":state,"created":false}));
        }
        ensure!(
            !db.query_row(
                "SELECT ?1 IN (SELECT note FROM cancelled_notes)",
                [note],
                |r| r.get::<_, bool>(0)
            )?,
            bad("Задача в архиве")
        );
        ensure!(
            t.revision == Some(revision) && state != "done" && revision < u32::MAX,
            Fault::Conflict
        );
        db.execute("UPDATE notes SET text=?1,reminder=?2,revision=revision+1,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE note=?3",params![t.text,t.reminder,note])?;
        db.execute(
            "UPDATE personal_tasks SET priority=?1,blocking=?2 WHERE note=?3",
            params![priority, t.blocking, note],
        )?;
        note
    } else {
        ensure!(t.revision.unwrap_or(0) == 0, Fault::Conflict);
        db.execute(
            "INSERT INTO notes(revision,text,state,reminder) VALUES(1,?1,'inbox',?2)",
            params![t.text, t.reminder],
        )?;
        let note = db.last_insert_rowid();
        db.execute(
            "INSERT INTO personal_tasks VALUES(?1,?2,?3,?4,?5,?6)",
            params![note, p, id, t.key, priority, t.blocking],
        )?;
        db.execute(
            "INSERT INTO note_purchases VALUES(?1,?2,?3)",
            params![note, p, id],
        )?;
        note
    };
    db.execute(
        "INSERT INTO task_context(note,reason,actor) VALUES(?1,?2,(SELECT actor FROM request_author))
         ON CONFLICT(note) DO UPDATE SET reason=coalesce(excluded.reason,task_context.reason)",
        params![note,t.reason],
    )?;
    if let Some(child) = t.related {
        ensure!(db.query_row("SELECT EXISTS(SELECT 1 FROM research_links WHERE profile=?1 AND purchase=?2 AND related=?3)",params![p,id,child],|r|r.get::<_,bool>(0))?,bad("Позиция другого тендера"));
        db.execute(
            "INSERT OR IGNORE INTO note_purchases VALUES(?1,?2,?3)",
            params![note, p, child],
        )?;
    }
    Ok(json!({"note":note,"revision":t.revision.unwrap_or(0)+1,"blocking":t.blocking,"id":id}))
}
pub fn waiting(db: &Connection, p: &str, id: &str) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM personal_tasks t JOIN notes n USING(note) WHERE t.profile=?1 AND t.purchase=?2 AND t.blocking=1 AND n.state!='done' AND n.note NOT IN (SELECT note FROM cancelled_notes))",params![p,id],|r|r.get(0))?)
}

pub(super) fn followups(db: &Connection, v: Value) -> Result<Value> {
    if let Some(serial) = v["serial"].as_i64() {
        if let Some(error) = v["error"].as_str() {
            db.execute(
                "UPDATE tender_followups SET error=?1 WHERE serial=?2",
                params![error, serial],
            )?;
        } else {
            db.execute("DELETE FROM tender_followups WHERE serial=?1", [serial])?;
        }
        return Ok(json!({"ok":true}));
    }
    let jobs=read_many(db,"SELECT json_object('id',f.purchase,'serial',f.serial,'reason',f.reason,'task',l.task,'state',s.state)
        FROM tender_followups f JOIN tender_states s USING(profile,purchase)
        JOIN purchase_primary l USING(source_key)
        WHERE f.error IS NULL AND s.state!='completed' AND s.source_key NOT IN (SELECT source_key FROM closed_tenders)
        AND NOT EXISTS(SELECT 1 FROM chats c WHERE c.task=l.task AND c.phase='working')
        AND NOT EXISTS(SELECT 1 FROM personal_tasks t JOIN notes n USING(note) WHERE t.profile=f.profile AND t.purchase=f.purchase AND t.blocking=1 AND n.state!='done' AND n.note NOT IN (SELECT note FROM cancelled_notes))
        ORDER BY f.serial LIMIT 4",[])?;
    let stopped=read_many(db,"SELECT json_object('task',c.task) FROM chats c JOIN kanzo_links k USING(task) JOIN purchase_identities i USING(profile,purchase)
        WHERE c.phase='working' AND i.source_key IN (SELECT source_key FROM closed_sources)",[])?;
    Ok(json!({"items":jobs,"stopped":stopped}))
}

pub(super) fn learn(db: &Connection, t: Learning) -> Result<Value> {
    ensure!(
        valid_key(&t.topic)
            && t.topic.len() <= 68
            && required(&t.text, 2000)
            && required(&t.title, 100),
        bad("Укажите тему, название и краткий вывод")
    );
    let code = format!("experience-{}", t.topic.to_ascii_lowercase());
    let title = format!("Опыт · {}", t.title);
    let entry = format!("Тендер {} · {}", t.id, t.text.trim());
    let prior = db
        .query_row(
            "SELECT knowledge,description,title FROM knowledge_entries WHERE code=?1",
            [&code],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    if let Some((n, old, name)) = prior {
        ensure!(
            name.starts_with("Опыт · "),
            bad("Выберите отдельную тему для наблюдения")
        );
        if !old.contains(&entry) {
            let updated = format!("{old}\n\n{entry}");
            ensure!(
                updated.chars().count() <= 8000,
                bad("Запись заполнена, выберите более узкую тему")
            );
            db.execute("UPDATE knowledge_entries SET description=?1,revision=revision+1 WHERE knowledge=?2",params![updated,n])?;
        }
    } else {
        db.execute(
            "INSERT INTO knowledge_entries(code,title,description) VALUES(?1,?2,?3)",
            params![code, title, entry],
        )?;
    }
    Ok(json!({"code":code}))
}

// Match procurement subjects before reading any chat. Never open unrelated or general chats.
pub(super) fn similar(db: &Connection, p: &str, id: &str, t: Experience) -> Result<Value> {
    let word = t.query.trim().to_lowercase();
    ensure!(
        (4..=80).contains(&word.chars().count())
            && ![
                "поставка",
                "товар",
                "товаров",
                "оказание",
                "услуг",
                "работ",
                "выполнение"
            ]
            .contains(&word.as_str()),
        bad("Выберите характерное слово из названия товара или поставщика")
    );
    let titles=read_many(db,"SELECT json_object('id',s.purchase,'task',l.task,'state',s.state,'title',json_extract(c.body,'$.title'),
        'items',(SELECT group_concat(json_extract(i.body,'$.title')||' '||coalesce(json_extract(i.body,'$.plan.supplier'),'')) FROM research_links a JOIN cards i ON i.profile=a.profile AND i.purchase=a.related WHERE a.profile=s.profile AND a.purchase=s.purchase AND i.revision=(SELECT max(revision) FROM cards n WHERE n.profile=i.profile AND n.purchase=i.purchase)))
        FROM tender_states s JOIN cards c USING(profile,purchase) LEFT JOIN purchase_primary l USING(source_key)
        WHERE s.profile=?1 AND c.revision=(SELECT max(revision) FROM cards n WHERE n.profile=c.profile AND n.purchase=c.purchase)
        ORDER BY c.recorded_at DESC",[p])?;
    let matches = |v: &Value| {
        ["title", "items"].iter().any(|k| {
            v[*k]
                .as_str()
                .is_some_and(|s| s.to_lowercase().contains(&word))
        })
    };
    ensure!(
        titles.iter().any(|v| v["id"] == id && matches(v)),
        bad("Слово не относится к текущему тендеру")
    );
    let mut items = vec![];
    for mut row in titles
        .into_iter()
        .filter(|v| v["id"] != id && matches(v) && v["task"].is_i64())
    {
        let excerpts=read_many(db,"SELECT json_object('role',m.role,'text',substr(m.message,1,1200),'date',m.created_at) FROM chats c JOIN chat_messages m USING(thread)
          WHERE c.task=?1 AND m.role IN ('assistant','user') ORDER BY m.seq DESC LIMIT 4",[row["task"].as_i64()])?;
        if excerpts.is_empty() {
            continue;
        }
        row["excerpts"] = json!(excerpts);
        row.as_object_mut().unwrap().remove("items");
        items.push(row);
        if items.len() == 5 {
            break;
        }
    }
    Ok(json!({"items":items}))
}

// Include attribution and handoff status only. Conversation text stays in the chat.
pub(super) fn specialists(db: &Connection, p: &str, id: &str) -> Result<Vec<Value>> {
    let mut stmt=db.prepare(
        "SELECT c.agent,c.task,m.role,s.agent,CASE WHEN m.role IN ('event','error') THEN m.message END,m.created_at,c.thread
         FROM chats c JOIN chat_messages m USING(thread) LEFT JOIN chat_speakers s USING(seq)
         WHERE c.task IN (SELECT task FROM kanzo_links WHERE profile=?1 AND purchase=?2)
         AND (m.role IN ('event','error') OR (s.agent IS NOT NULL AND m.role='assistant'))
         ORDER BY m.seq DESC")?;
    let mut rows = stmt.query(params![p, id])?;
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        let role: String = row.get(2)?;
        let speaker: Option<String> = row.get(3)?;
        let message: String = row.get::<_, Option<String>>(4)?.unwrap_or_default();
        let (name, status) = if role == "assistant" {
            (speaker.as_deref().unwrap_or_default(), "replied")
        } else if role == "event"
            && let Some(name) = message
                .strip_prefix("Поручение передано агенту «")
                .and_then(|s| s.strip_suffix('»'))
        {
            (name, "started")
        } else if role == "event"
            && let Some(name) = message
                .strip_prefix("Агент «")
                .and_then(|s| s.strip_suffix("» передал результат. Главный проверяет выводы."))
        {
            (name, "returned")
        } else if role == "error"
            && let Some((name, _)) = message
                .strip_prefix("Агент «")
                .and_then(|s| s.split_once("» не завершил проверку."))
        {
            (name, "failed")
        } else {
            continue;
        };
        if name.is_empty() || !seen.insert(name.to_string()) {
            continue;
        }
        result.push(json!({"thread":row.get::<_,String>(6)?,"lead":row.get::<_,String>(0)?,"task":row.get::<_,i64>(1)?,"name":name,"status":status,"recorded_at":row.get::<_,String>(5)?}));
    }
    Ok(result)
}
