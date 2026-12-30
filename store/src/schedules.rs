//! Private to the desktop bridge. Five numeric cron fields, evaluated in Moscow time.
use super::{Fault, bad, required};
use anyhow::{Result, ensure};
use chrono::{DateTime, Datelike, Timelike};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    name: String,
    cron: String,
    version: u32,
    agent: String,
    revision: u32,
    model: String,
    options: common::AgentOptions,
    prompt: String,
    request: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Schedules,
    ScheduleSave {
        plan: Plan,
    },
    ScheduleToggle {
        name: String,
        version: u32,
        enabled: bool,
    },
    ScheduleDelete {
        name: String,
        version: u32,
    },
    ScheduleClaim {
        minute: i64,
    },
    ScheduleResult {
        name: String,
        version: u32,
        minute: i64,
        thread: Option<String>,
        error: Option<String>,
    },
}

fn matches_field(s: &str, value: u32, min: u32, max: u32) -> Option<bool> {
    let number = |v: &str| v.parse::<u32>().ok().filter(|v| (min..=max).contains(v));
    let mut hit = false;
    for part in s.split(',') {
        let (span, step) = if let Some((span, step)) = part.split_once('/') {
            (span, step.parse::<u32>().ok().filter(|v| *v > 0)?)
        } else {
            (part, 1)
        };
        let (a, b) = if span == "*" {
            (min, max)
        } else if let Some((a, b)) = span.split_once('-') {
            (number(a)?, number(b)?)
        } else {
            (
                number(span)?,
                if part.contains('/') {
                    max
                } else {
                    number(span)?
                },
            )
        };
        if a > b {
            return None;
        }
        let check = |n: u32| (a..=b).contains(&n) && (n - a).is_multiple_of(step);
        hit |= check(value) || (max == 7 && value == 0 && check(7));
    }
    Some(hit)
}

fn due(cron: &str, minute: i64) -> Option<bool> {
    let msk = DateTime::from_timestamp(minute.checked_add(180)?.checked_mul(60)?, 0)?;
    let mut fields = cron.split_whitespace();
    let minutes = matches_field(fields.next()?, msk.minute(), 0, 59)?;
    let hours = matches_field(fields.next()?, msk.hour(), 0, 23)?;
    let day = fields.next()?;
    let dom = matches_field(day, msk.day(), 1, 31)?;
    let months = matches_field(fields.next()?, msk.month(), 1, 12)?;
    let week = fields.next()?;
    let dow = matches_field(week, msk.weekday().num_days_from_sunday(), 0, 7)?;
    if fields.next().is_some() {
        return None;
    }
    let calendar = if day.starts_with('*') || week.starts_with('*') {
        dom && dow
    } else {
        dom || dow
    };
    Some(minutes && hours && months && calendar)
}

pub fn execute(db: &mut Connection, op: Operation) -> Result<Value> {
    use Operation::*;
    let changed=match op{
        Schedules=>{
            let items=super::sqlite::read_many(db,"SELECT json_set(json_remove(plan,'$.prompt'),'$.version',version,'$.enabled',enabled,'$.last_run',last_run,'$.thread',thread,'$.error',error) FROM agent_schedules ORDER BY name",[])?;
            return Ok(json!({"items":items}));
        }
        ScheduleSave{mut plan}=>{
            ensure!(required(&plan.name,80)&&required(&plan.agent,80)&&required(&plan.model,180)&&plan.options.valid()&&required(&plan.request,8000)&&required(&plan.prompt,65536)&&plan.prompt.len()<=65536,bad("Проверьте название, агента и текст поручения"));
            ensure!(plan.cron.len()<=160&&due(&plan.cron,0).is_some(),bad("Проверьте пять полей cron. Пример для будней в 9 утра — 0 9 * * 1-5"));
            let old=plan.version;
            plan.version=old.checked_add(1).ok_or(Fault::Conflict)?;
            let body=serde_json::to_string(&plan)?;
            if old==0{
                db.execute("INSERT INTO agent_schedules(name,version,plan) VALUES(?1,1,?2) ON CONFLICT DO NOTHING",params![plan.name,body])?
            }else{
                db.execute("UPDATE agent_schedules SET version=version+1,plan=?2,slot=unixepoch()/60 WHERE name=?1 AND version=?3",params![plan.name,body,old])?
            }
        }
        ScheduleToggle{name,version,enabled}=>db.execute("UPDATE agent_schedules SET enabled=?1,version=version+1,slot=unixepoch()/60 WHERE name=?2 AND version=?3",params![enabled,name,version])?,
        ScheduleDelete{name,version}=>db.execute("DELETE FROM agent_schedules WHERE name=?1 AND version=?2",params![name,version])?,
        ScheduleClaim{minute}=>{
            let tx=db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let candidates=super::sqlite::read_many(&tx,"SELECT json_set(plan,'$.version',version,'$.thread',thread) FROM agent_schedules WHERE enabled=1 AND slot<?1",[minute])?;
            let mut items=vec![];
            for p in candidates{
                if due(p["cron"].as_str().unwrap_or_default(),minute)!=Some(true){continue;}
                tx.execute("UPDATE agent_schedules SET slot=?1 WHERE name=?2",params![minute,p["name"].as_str()])?;
                items.push(p);
            }
            tx.commit()?;
            return Ok(json!({"items":items}));
        }
        ScheduleResult{name,version,minute,thread,error}=>db.execute(
            "UPDATE agent_schedules SET thread=coalesce(?1,thread),error=?2,last_run=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE name=?3 AND version=?4 AND slot=?5",
            params![thread,error,name,version,minute])?,
    };
    ensure!(changed == 1, Fault::Conflict);
    Ok(json!({"ok":true}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cron_in_moscow() {
        // Unix epoch was a Thursday. 06:00 UTC = 09:00 Moscow.
        assert_eq!(due("0 9 * * 1-5", 360), Some(true));
        assert_eq!(due("0 9 * * 1-5", 360 + 2 * 1440), Some(false));
        assert_eq!(due("*/15 8-18 * 1,2 0,7", 375 + 3 * 1440), Some(true));
        assert_eq!(due("*/15 * * * *", 376), Some(false));
        assert_eq!(due("0 9 1 * 2", 360), Some(true));
        for s in [
            "60 * * * *",
            "*/0 * * * *",
            "* * *",
            "0 0 * * 5-1",
            "0 0 * * 8",
            "0 0 * * * *",
        ] {
            assert_eq!(due(s, 0), None);
        }
    }
}
