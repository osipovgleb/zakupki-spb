//! Inspect on the authenticated store connection. Mutations are offline only,
//! under the desktop app lock, with a consistent backup made before deletion.
use super::{bad, sqlite::Sqlite};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, TransactionBehavior};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path};

struct Area {
    key: &'static str,
    label: &'static str,
    count: &'static str,
    requires: &'static [&'static str],
    clear: &'static str,
}

const AREAS: &[Area] = &[
    Area {
        key: "notes",
        label: "Мои задачи",
        count: "SELECT count(*) FROM notes",
        requires: &[],
        clear: "DELETE FROM notes",
    },
    Area {
        key: "knowledge",
        label: "Знания",
        count: "SELECT count(*) FROM knowledge_entries",
        requires: &[],
        clear: "DELETE FROM knowledge_entries",
    },
    Area {
        key: "schedules",
        label: "Расписания",
        count: "SELECT count(*) FROM agent_schedules",
        requires: &[],
        clear: "DELETE FROM agent_schedules",
    },
    Area {
        key: "chats",
        label: "Чаты и сообщения",
        count: "SELECT count(*) FROM chats",
        requires: &[],
        clear: "UPDATE agent_schedules SET thread=NULL; DELETE FROM chat_messages; DELETE FROM chats; DELETE FROM work_state WHERE item LIKE 'chat:%'",
    },
    Area {
        key: "agents",
        label: "Агенты и их настройки",
        count: "SELECT count(*) FROM workspace_settings WHERE kind='agent'",
        requires: &[],
        clear: "DELETE FROM workspace_settings WHERE kind='agent'",
    },
    Area {
        key: "roles",
        label: "Роли",
        count: "SELECT count(*) FROM workspace_settings WHERE kind='role'",
        requires: &[],
        clear: "DELETE FROM workspace_settings WHERE kind='role'",
    },
    Area {
        key: "files",
        label: "Рабочие файлы агентов",
        count: "",
        requires: &[],
        clear: "",
    },
    Area {
        key: "work",
        label: "Ручные статусы поручений",
        count: "SELECT count(*) FROM work_state",
        requires: &[],
        clear: "DELETE FROM work_state",
    },
    Area {
        key: "projects",
        label: "Проекты и задачи Kanzo",
        count: "",
        requires: &[],
        clear: "DELETE FROM archived_tasks; DELETE FROM research_replies; DELETE FROM purchase_boards; DELETE FROM kanzo_links; DELETE FROM agent_runs; UPDATE chats SET task=NULL; DELETE FROM work_state WHERE item LIKE 'task:%'",
    },
    Area {
        key: "views",
        label: "Сохранённые виды",
        count: "SELECT count(*) FROM workspace_settings WHERE kind='view'",
        requires: &[],
        clear: "DELETE FROM workspace_settings WHERE kind='view'",
    },
    Area {
        key: "research",
        label: "Исследования и расчёты",
        count: "SELECT count(*) FROM research WHERE revision=1",
        requires: &[],
        clear: "DELETE FROM tender_followups; DELETE FROM personal_tasks; DELETE FROM research_transfers; DELETE FROM research_links; DELETE FROM research",
    },
    Area {
        key: "documents",
        label: "Документы",
        count: "SELECT count(*) FROM contract_documents",
        requires: &[],
        clear: "DELETE FROM contract_documents",
    },
    Area {
        key: "cards",
        label: "Закупки, договоры и история решений",
        count: "SELECT count(*) FROM cards WHERE revision=1",
        requires: &["research"],
        clear: "DELETE FROM agent_runs WHERE task IN (SELECT task FROM kanzo_links); DELETE FROM kanzo_links;
            UPDATE contract_documents SET profile=NULL,purchase=NULL,revision=revision+1 WHERE purchase IS NOT NULL;
            UPDATE notes SET revision=revision+1 WHERE note IN (SELECT note FROM note_purchases);
            DELETE FROM note_purchases; DELETE FROM purchase_boards; DELETE FROM purchase_identities; DELETE FROM cards;
            DELETE FROM work_state WHERE item LIKE 'purchase:%'",
    },
    Area {
        key: "prices",
        label: "Закупочные цены",
        count: "SELECT count(*) FROM prices",
        requires: &[],
        clear: "DELETE FROM prices",
    },
    Area {
        key: "feedback",
        label: "Оценки закупок",
        count: "SELECT count(*) FROM feedback",
        requires: &[],
        clear: "DELETE FROM feedback",
    },
    Area {
        key: "excluded_tenders",
        label: "Исключённые тендеры",
        count: "SELECT count(*) FROM feed_exclusions",
        requires: &[],
        clear: "DELETE FROM feed_exclusions",
    },
    Area {
        key: "registry",
        label: "Кэш реестра и история снимков",
        count: "SELECT count(*) FROM snapshots",
        requires: &[],
        clear: "DELETE FROM registry_files; DELETE FROM registry_jobs; DELETE FROM snapshots; UPDATE feed SET payload=NULL,refreshed=0,attempted=unixepoch(),warning=NULL",
    },
    Area {
        key: "board_fields",
        label: "Настройки полей на досках и их значения",
        count: "SELECT count(*) FROM board_field_settings",
        requires: &[],
        clear: "DELETE FROM board_field_values; DELETE FROM board_field_settings",
    },
    Area {
        key: "feed",
        label: "Интервал обновления тендеров",
        count: "SELECT count(*) FROM feed WHERE minutes!=15",
        requires: &[],
        clear: "UPDATE feed SET minutes=15,revision=revision+1",
    },
];

pub fn inventory(db: &Connection) -> Result<Value> {
    let mut items = vec![];
    for area in AREAS {
        let count = if area.count.is_empty() {
            None
        } else {
            Some(db.query_row(area.count, [], |r| r.get::<_, i64>(0))?)
        };
        items.push(
            json!({"key":area.key,"label":area.label,"count":count,"requires":area.requires}),
        );
    }
    Ok(json!({"items":items}))
}

fn clear(db: &mut Connection, keys: &BTreeSet<String>) -> Result<()> {
    ensure!(
        !keys.is_empty() && keys.iter().all(|k| AREAS.iter().any(|a| a.key == k)),
        bad("Выберите данные для очистки")
    );
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for area in AREAS.iter().filter(|a| keys.contains(a.key)) {
        ensure!(
            area.requires.iter().all(|k| keys.contains(*k)),
            bad("Выберите также связанные данные")
        );
        tx.execute_batch(area.clear)?;
    }
    tx.commit()?;
    Ok(())
}

pub fn offline(dir: &Path, request: Value) -> Result<()> {
    let keys: BTreeSet<String> = serde_json::from_value(request["keys"].clone())?;
    let stamp = request["stamp"]
        .as_u64()
        .context("Нет имени резервной копии")?;
    let lock = fs::OpenOptions::new()
        .write(true)
        .open(dir.join("app.lock"))?;
    lock.try_lock().context("Службы ещё работают")?;
    let mut db = Sqlite::open(dir.join("zakupki.sqlite3").to_str().context("Путь к БД")?)?;
    let backup = dir.join(format!("backup-{stamp}"));
    fs::create_dir(&backup)?;
    db.0.execute(
        "VACUUM INTO ?1",
        [backup
            .join("zakupki.sqlite3")
            .to_str()
            .context("Путь копии")?],
    )?;
    let mut moved = vec![];
    let result = (|| {
        for (key, folder) in [
            ("projects", "kanzo"),
            ("files", "Agents"),
            ("documents", super::documents::FILE_DIRECTORY),
        ] {
            let from = dir.join(folder);
            if keys.contains(key) && from.try_exists()? {
                ensure!(!from.is_symlink(), "Проверьте путь {folder}");
                let to = backup.join(folder);
                fs::rename(&from, &to)?;
                moved.push((from, to));
            }
        }
        let documents = dir.join(super::documents::FILE_DIRECTORY);
        if !keys.contains("documents") && documents.try_exists()? {
            ensure!(!documents.is_symlink(), "Проверьте папку документов");
            let copy = backup.join(super::documents::FILE_DIRECTORY);
            fs::create_dir(&copy)?;
            for entry in fs::read_dir(documents)? {
                let entry = entry?;
                if entry.file_type()?.is_file()
                    && entry
                        .file_name()
                        .to_str()
                        .is_some_and(super::documents::is_storage_key)
                {
                    fs::hard_link(entry.path(), copy.join(entry.file_name()))?;
                }
            }
        }
        clear(&mut db.0, &keys)
    })();
    if result.is_err() {
        for (from, to) in moved.iter().rev() {
            fs::rename(to, from)?;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selective_cleanup_checks_dependencies_and_rolls_back() -> Result<()> {
        let mut db = super::super::sqlite::Sqlite::open(":memory:")?;
        db.0.execute_batch(
            "INSERT INTO workspaces VALUES('p');
            INSERT INTO prices VALUES('p','sku','{}');
            INSERT INTO workspace_settings VALUES('agent','A',1,'{}'),('role','A',1,'{}');
            INSERT INTO chats(thread,agent,revision,model,subject) VALUES('t','A',1,'test','text');
            INSERT INTO chat_messages(thread,role,message) VALUES('t','user','test');
            INSERT INTO agent_schedules(name,version,plan,thread) VALUES('x',1,'{}','t');",
        )?;
        assert!(
            clear(
                &mut db.0,
                &BTreeSet::from(["profiles".into(), "agents".into()])
            )
            .is_err()
        );
        let count = |c: &Connection, q: &str| c.query_row(q, [], |r| r.get::<_, u32>(0)).unwrap();
        assert_eq!(count(&db.0, "SELECT count(*) FROM workspace_settings"), 3);
        assert_eq!(count(&db.0, "SELECT count(*) FROM main_agent"), 1);
        clear(
            &mut db.0,
            &BTreeSet::from(["chats".into(), "agents".into()]),
        )?;
        assert_eq!(
            count(
                &db.0,
                "SELECT count(*) FROM workspace_settings WHERE kind='role'"
            ),
            1
        );
        assert_eq!(count(&db.0, "SELECT count(*) FROM main_agent"), 0);
        assert_eq!(count(&db.0, "SELECT count(*) FROM chat_messages"), 0);
        assert_eq!(
            count(
                &db.0,
                "SELECT count(*) FROM agent_schedules WHERE thread IS NULL"
            ),
            1
        );
        assert_eq!(count(&db.0, "SELECT count(*) FROM prices"), 1);
        clear(&mut db.0, &AREAS.iter().map(|a| a.key.to_owned()).collect())?;
        assert!(
            inventory(&db.0)?["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|a| a["count"].as_i64().unwrap_or(0) == 0)
        );
        Ok(())
    }
}
