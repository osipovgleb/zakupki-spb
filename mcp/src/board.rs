//! Validated operations for the dialogs embedded in Kanzo. Old bookmarks reopen in that workspace.
use super::{Gateway, STORE};
use anyhow::{Result, ensure};
use axum::{Router, http::Uri, response::Redirect, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};

const DEFAULT_PROFILE: &str = "local";

pub fn router() -> Router {
    let mut app = Router::new();
    for path in [
        "/purchases",
        "/contracts",
        "/suppliers",
        "/profile",
        "/edit",
    ] {
        app = app.route(path, get(reopen));
    }
    app
}
async fn reopen(uri: Uri) -> Redirect {
    let dest = uri.path().trim_start_matches('/');
    let tail = uri.query().map(|q| format!("&{q}")).unwrap_or_default();
    Redirect::to(&format!("/?section={dest}{tail}"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SupplierForm {
    #[serde(default)]
    profile: Option<String>,
    name: String,
    preferences: String,
    revision: u32,
}
pub async fn supplier(g: &Gateway, v: Value) -> Result<Value> {
    let a: SupplierForm = serde_json::from_value(v)?;
    let mut record = if let Some(profile) = a.profile {
        let data = g
            .post(STORE, "profile_get", json!({"profile":profile}))
            .await?;
        ensure!(
            data["revision"] == a.revision,
            "Поставщик изменился. Откройте запись заново."
        );
        data
    } else {
        ensure!(a.revision == 0, "Для создания нужна нулевая версия");
        let key = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        json!({"profile":format!("supplier-{key}"),"selection":{},"revision":0})
    };
    record["name"] = json!(a.name.trim());
    record["preferences"] = json!(a.preferences);
    g.dispatch("profile_save", record).await
}

pub async fn save(g: &Gateway, v: Value) -> Result<Value> {
    let form: Edit = serde_json::from_value(v)?;
    let card = build_card(&form)?;
    ensure_profile(g, &form.profile).await?;
    let mut saved = g.dispatch("card_save", card).await?;
    let key = json!({"profile":saved["profile"],"id":saved["id"]});
    if let Ok(link) = g.post(STORE, "link", key).await {
        saved["task"] = link["task"].clone();
    }
    Ok(saved)
}

pub(super) async fn ensure_profile(g: &Gateway, key: &str) -> Result<()> {
    ensure!(!key.is_empty(), "Выберите список закупок");
    match g.dispatch("profile_get", json!({"profile":key})).await {
        Ok(_) => return Ok(()),
        Err(error) if key == DEFAULT_PROFILE && error.to_string().starts_with("404:") => {}
        Err(error) => return Err(error),
    }
    let profiles = g.dispatch("profiles", json!({})).await?;
    if !profiles["items"]
        .as_array()
        .is_some_and(|items| items.is_empty())
    {
        g.dispatch("profile_get", json!({"profile":key})).await?;
        return Ok(());
    }
    // Create the default only for a validated first purchase, never on page load.
    match g
        .dispatch(
            "profile_save",
            json!({"profile":key,"name":"Закупки","selection":{},"revision":0}),
        )
        .await
    {
        Ok(_) => Ok(()),
        Err(error) if error.to_string().starts_with("409:") => {
            g.dispatch("profile_get", json!({"profile":key})).await?;
            Ok(())
        }
        Err(error) => Err(error),
    }
}

#[derive(Deserialize)]
struct Edit {
    profile: String,
    revision: u32,
    id: String,
    title: String,
    url: String,
    stage: common::Stage,
    decision: String,
    decision_url: String,
    summary: String,
    evidence_url: String,
    revenue: String,
    cost: String,
}
fn optional(s: &str) -> Option<&str> {
    (!s.trim().is_empty()).then(|| s.trim())
}
fn cents(s: &str) -> Result<Option<u64>> {
    let Some(raw) = optional(s) else {
        return Ok(None);
    };
    let raw = raw.replace(',', ".");
    let (a, b) = raw.split_once('.').unwrap_or((&raw, "0"));
    ensure!(
        a.len() <= 15
            && b.len() <= 2
            && !a.is_empty()
            && !b.is_empty()
            && a.bytes().chain(b.bytes()).all(|x| x.is_ascii_digit()),
        "Проверьте сумму в рублях"
    );
    Ok(Some(
        a.parse::<u64>()? * 100 + b.parse::<u64>()? * if b.len() == 1 { 10 } else { 1 },
    ))
}
fn build_card(a: &Edit) -> Result<Value> {
    let id = if a.id.is_empty() {
        a.url
            .split_once("/procedure/form/view/")
            .map(|(_, s)| s.split(['/', '?', '#']).next().unwrap_or_default())
            .unwrap_or("")
    } else {
        &a.id
    };
    ensure!(
        !id.is_empty()
            && id.len() <= 80
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c)),
        "Для сторонней ссылки укажите идентификатор самостоятельно"
    );
    let valid_url = |value: &str| {
        value.len() <= 2048
            && !value.chars().any(char::is_control)
            && reqwest::Url::parse(value).is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.has_host()
                    && url.username().is_empty()
                    && url.password().is_none()
            })
    };
    ensure!(
        !a.title.trim().is_empty() && a.title.chars().count() <= 500 && valid_url(&a.url),
        "Укажите название и корректную ссылку на закупку"
    );
    for value in [&a.decision_url, &a.evidence_url]
        .into_iter()
        .filter_map(|value| optional(value))
    {
        ensure!(valid_url(value), "Проверьте ссылки на решение и результат");
    }
    let result = if [&a.summary, &a.evidence_url, &a.cost, &a.revenue]
        .iter()
        .all(|s| s.trim().is_empty())
    {
        Value::Null
    } else {
        ensure!(
            !a.summary.trim().is_empty() && a.summary.chars().count() <= 4000,
            "Опишите результат договора"
        );
        json!({"summary":a.summary,"evidence_url":optional(&a.evidence_url),"revenue_kopecks":cents(&a.revenue)?,"cost_kopecks":cents(&a.cost)?})
    };
    ensure!(
        a.stage != common::Stage::Completed || !result.is_null(),
        "Укажите фактический результат договора"
    );
    Ok(
        json!({"profile":a.profile,"id":id,"title":a.title,"url":a.url,"revision":a.revision,"stage":a.stage,"decision":a.decision,"decision_url":optional(&a.decision_url),"result":result}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monetary_input_is_exact() {
        assert_eq!(cents("  ").unwrap(), None);
        assert_eq!(cents("0,01").unwrap(), Some(1));
        assert_eq!(cents("178.2").unwrap(), Some(17820));
        for invalid in ["1.123", "-1", "1e2", "NaN", "1.,2"] {
            assert!(cents(invalid).is_err());
        }
    }

    #[test]
    fn entry_accepts_registry_id_and_validates_money_before_writing() {
        let mut edit:Edit=serde_json::from_value(json!({"profile":"local","revision":0,"id":"","title":"Закупка","url":"http://estore.gz-spb.ru/electronicshop/procedure/form/view/11107/","stage":"completed","decision":"","decision_url":"","summary":"Исполнено","evidence_url":"","revenue":"405,25","cost":"340"})).unwrap();
        let card = build_card(&edit).unwrap();
        assert_eq!(card["id"], "11107");
        assert_eq!(card["result"]["revenue_kopecks"], 40525);
        edit.summary.clear();
        assert!(build_card(&edit).is_err());
    }
}
