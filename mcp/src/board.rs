//! Purchase and contract register behind the Kanzo workspace. No cookies or browser scripts.
use super::Gateway;
use anyhow::{Result, ensure};
use axum::{
    Form, Router,
    extract::{DefaultBodyLimit, Query, Request, State},
    http::{Method, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use chrono::{DateTime, FixedOffset};
use serde::Deserialize;
use serde_json::{Value, json};

const STAGES: [(&str, &str); 9] = [
    ("inbox", "Входящие"),
    ("review", "Оценка"),
    ("bid", "Участвуем"),
    ("submitted", "Оферта подана"),
    ("won", "Выиграли"),
    ("executing", "Исполнение"),
    ("completed", "Выполнено"),
    ("skipped", "Пропускаем"),
    ("lost", "Не выиграли"),
];
const DEFAULT_PROFILE: &str = "local";

pub(super) fn h(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\u{27}', "&#39;")
}
pub(super) fn val(v: &Value, key: &str) -> String {
    h(v[key].as_str().unwrap_or_default())
}
pub(super) fn recorded_time(v: &Value) -> String {
    let raw = v["recorded_at"].as_str().unwrap_or_default();
    DateTime::parse_from_rfc3339(raw)
        .map(|date| {
            date.with_timezone(&FixedOffset::east_opt(3 * 3600).unwrap())
                .format("%d.%m.%Y %H:%M (МСК)")
                .to_string()
        })
        .unwrap_or_else(|_| h(raw))
}
pub(super) fn layout(body: &str) -> Html<String> {
    Html(format!(
        r##"<!doctype html><html lang="ru"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Закупки · Санкт-Петербург</title><style>{}</style><body><header><a class="brand" href="/"><svg viewBox="0 0 32 32" width="32" height="32" aria-hidden="true"><rect width="32" height="32" rx="8" fill="#126451"/><path d="M8 9h4v15H8zm6 0h4v9h-4zm6 0h4v12h-4z" fill="white"/></svg>Kanzo <span>К доске закупок</span></a><nav class="main-nav"><a href="/purchases">Закупки</a><a href="/contracts">Договоры</a></nav></header><main>{body}</main></body></html>"##,
        include_str!("board.css")
    ))
}
pub(super) fn error(e: anyhow::Error) -> Response {
    let code = if e.to_string().starts_with("409:") {
        StatusCode::CONFLICT
    } else {
        StatusCode::BAD_REQUEST
    };
    (code,layout(&format!("<section><h1>Не удалось сохранить или получить данные</h1><p>{}</p><p>Вернитесь назад, чтобы проверить поля, или откройте <a href='/'>доску</a> заново.</p></section>",h(&e.to_string())))).into_response()
}
fn page(out: Result<String>) -> Response {
    match out {
        Ok(s) => layout(&s).into_response(),
        Err(e) => error(e),
    }
}
pub(super) async fn local_only(req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get("host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !matches!(host.split(':').next(), Some("localhost" | "127.0.0.1")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if req.method() == Method::POST
        && req.headers().get("origin").and_then(|v| v.to_str().ok())
            != Some(format!("http://{host}").as_str())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert("content-security-policy","default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'".parse().unwrap());
    // Forms need Origin on local POSTs. Do not disclose the URL to external sites.
    headers.insert("referrer-policy", "same-origin".parse().unwrap());
    headers.insert("cache-control", "no-store".parse().unwrap());
    res
}

pub fn router(g: Gateway) -> Router {
    Router::new()
        .route("/purchases", get(home))
        .route("/publish", post(publish))
        .route("/edit", get(edit).post(save))
        .route(
            "/profile",
            get(|| async { layout(&profile_form()) }).post(create_profile),
        )
        .layer(DefaultBodyLimit::max(65536))
        .layer(middleware::from_fn(local_only))
        .with_state(g)
}
fn profile_form() -> String {
    let key = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        r#"<section><h1>Новый список закупок</h1><p>Отдельный список для другой компании или направления работы.</p><form action="/profile" method="post"><input type="hidden" name="profile" value="list-{key:x}"><label>Название<input required name="name" maxlength="160" placeholder="Например, Канцтовары"></label><button>Создать список</button></form></section>"#
    )
}
#[derive(Deserialize)]
struct NewProfile {
    profile: String,
    name: String,
}
async fn create_profile(State(g): State<Gateway>, Form(a): Form<NewProfile>) -> Response {
    match g
        .dispatch(
            "profile_save",
            json!({"name":a.name,"profile":a.profile,"selection":{},"revision":0}),
        )
        .await
    {
        Ok(_) => Redirect::to(&format!("/purchases?profile={}", a.profile)).into_response(),
        Err(e) => error(e),
    }
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct View {
    profile: String,
    id: String,
    offset: u32,
}
async fn home(State(g): State<Gateway>, Query(q): Query<View>) -> Response {
    page(dashboard(&g, q).await)
}

fn outcome(card: &Value) -> String {
    let mut note = val(card, "decision");
    let result = &card["result"];
    if !result.is_null() {
        note += &format!("<br><b>Итог</b> {}", val(result, "summary"));
        if let (Some(revenue), Some(cost)) = (
            result["revenue_kopecks"].as_u64(),
            result["cost_kopecks"].as_u64(),
        ) {
            let delta = revenue.abs_diff(cost);
            let sign = if revenue < cost { "−" } else { "" };
            note += &format!(
                "<br>Выручка за вычетом затрат <b>{sign}{},{:02} ₽</b>",
                delta / 100,
                delta % 100
            );
        }
    }
    for (url, label) in [
        (&card["decision_url"], "Решение"),
        (&result["evidence_url"], "Акт или отчёт"),
    ] {
        if let Some(link) = url.as_str() {
            note += &format!(
                r#"<br><a rel="noreferrer" target="_blank" href="{}">{label} ↗</a>"#,
                h(link)
            );
        }
    }
    note
}

async fn dashboard(g: &Gateway, q: View) -> Result<String> {
    let profiles = g.dispatch("profiles", json!({})).await?;
    let Some(first) = profiles["items"].get(0) else {
        return Ok(empty_purchases().into());
    };
    let key = if q.profile.is_empty() {
        val(first, "profile")
    } else {
        q.profile
    };
    let data = g
        .dispatch("board", json!({"profile":key,"offset":q.offset}))
        .await?;
    let mut nav = String::new();
    for p in profiles["items"]
        .as_array()
        .filter(|items| items.len() > 1)
        .unwrap_or(&vec![])
    {
        let pk = val(p, "profile");
        let current = if pk == key { "current" } else { "" };
        nav += &format!(
            r#"<a class="{current}" href="/purchases?profile={pk}">{}</a>"#,
            val(p, "name")
        );
    }
    let mut out = format!(
        r#"<div class="row"><h1>Закупки</h1><a class="button" href="/edit?profile={key}">＋ Добавить закупку</a></div><nav><a href="/">Доска задач</a><a href="/contracts?profile={key}">Договоры и документы</a></nav><nav>{nav}</nav><div class="register">"#
    );
    if let Some(items) = data["items"].as_array() {
        if items.is_empty() {
            out += "<p>Пока нет закупок. Добавьте закупку по ссылке или попросите Codex подобрать подходящие.</p>";
        }
        for card in items {
            let Some(&(_, label)) = STAGES.iter().find(|s| s.0 == card["stage"]) else {
                continue;
            };
            let id = val(card, "id");
            let note = outcome(card);
            out += &format!(
                r#"<article><div><small>{label} · {id}</small><h3><a href="/edit?profile={key}&amp;id={id}">{}</a></h3><a rel="noreferrer" target="_blank" href="{}">Реестр ↗</a> · <a href="/contracts?profile={key}&amp;id={id}">Документы</a></div><p>{note}</p><form method="post" action="/publish"><input type="hidden" name="profile" value="{key}"><input type="hidden" name="id" value="{id}"><button>В Kanzo →</button></form></article>"#,
                val(card, "title"),
                val(card, "url")
            );
        }
    }
    out += "</div><nav>";
    if q.offset > 0 {
        out += &format!(
            "<a href='/purchases?profile={key}&amp;offset={}'>← Назад</a>",
            q.offset.saturating_sub(100)
        )
    }
    if let Some(n) = data["next_offset"].as_u64() {
        out += &format!("<a href='/purchases?profile={key}&amp;offset={n}'>Дальше →</a>")
    }
    out += "</nav><footer>Изменения сохраняются в локальной базе. Для просмотра изменений агента обновите страницу.</footer>";
    Ok(out)
}

fn empty_purchases() -> &'static str {
    r#"<div class="row"><h1>Закупки</h1><a class="button" href="/edit">＋ Добавить закупку</a></div><div class="vault-empty"><h2>Пока нет закупок</h2><p>Добавьте закупку по ссылке. В её карточке можно хранить решения, договоры и другие документы.</p><a class="button" href="/edit">Добавить закупку</a></div>"#
}

async fn ensure_profile(g: &Gateway, key: &str) -> Result<()> {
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

fn amount(v: &Value, key: &str) -> String {
    v[key]
        .as_u64()
        .map(|n| format!("{}.{:02}", n / 100, n % 100))
        .unwrap_or_default()
}
async fn edit(State(g): State<Gateway>, Query(mut q): Query<View>) -> Response {
    let profiles = match g.dispatch("profiles", json!({})).await {
        Ok(value) => value,
        Err(error) => return self::error(error),
    };
    if q.profile.is_empty() {
        q.profile = match profiles["items"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
        {
            [] => DEFAULT_PROFILE.into(),
            [only] => only["profile"].as_str().unwrap_or_default().into(),
            _ => String::new(),
        };
    }
    let mut log = String::new();
    let c = if q.id.is_empty() {
        json!({"stage":"inbox","revision":0})
    } else {
        let history = match g
            .dispatch("card_history", json!({"profile":q.profile,"id":q.id}))
            .await
        {
            Ok(v) => v,
            Err(e) => return error(e),
        };
        if let Some(items) = history["items"].as_array() {
            for v in items {
                let label = STAGES
                    .iter()
                    .find(|s| s.0 == v["stage"])
                    .map(|s| s.1)
                    .unwrap_or("");
                log += &format!(
                    "<p>Версия {} · {} · {label}<br>{}</p>",
                    v["revision"],
                    recorded_time(v),
                    outcome(v)
                );
            }
        }
        history["items"][0].clone()
    };
    let mut options = String::new();
    for (k, label) in STAGES {
        options += &format!(
            "<option value='{k}' {}>{label}</option>",
            if c["stage"] == k { "selected" } else { "" }
        );
    }
    let profile = h(&q.profile);
    let profile_field = if profile.is_empty() {
        let mut options = "<option value=''>Выберите список</option>".to_owned();
        for item in profiles["items"].as_array().unwrap_or(&vec![]) {
            options += &format!(
                "<option value='{}'>{}</option>",
                val(item, "profile"),
                val(item, "name")
            );
        }
        format!("<label>Список закупок<select name='profile' required>{options}</select></label>")
    } else {
        format!("<input type='hidden' name='profile' value='{profile}'>")
    };
    let title = if q.id.is_empty() {
        "Новая закупка"
    } else {
        "Карточка закупки"
    };
    let readonly = if q.id.is_empty() { "" } else { "readonly" };
    let documents_link = if q.id.is_empty() {
        "После сохранения закупки к ней можно прикрепить договор и другие документы.".to_owned()
    } else {
        format!(
            "<a href='/contracts?profile={profile}&amp;id={}'>Договоры и документы этой закупки →</a>",
            val(&c, "id")
        )
    };
    let r = &c["result"];
    layout(&format!(r#"<section><a href="/purchases?profile={profile}">← К закупкам</a><h1>{title}</h1>
    <form action="/edit" method="post">
    {profile_field}<input type="hidden" name="revision" value="{}">
    <label>Ссылка на закупку<input type="url" name="url" value="{}" required placeholder="https://…"></label>
    <label>Название<input name="title" value="{}" maxlength="500" required></label>
    <div class="pair"><label>Идентификатор закупки<input name="id" value="{}" {readonly} placeholder="Из ссылки реестра"></label>
    <label>Статус<select name="stage">{options}</select></label></div>
    <label>Решение и обоснование<textarea name="decision" rows="3">{}</textarea></label>
    <label>Ссылка на решение<input name="decision_url" type="url" value="{}"></label>
    <h2>Результат договора</h2>
    <label>Что выполнено<textarea name="summary" rows="3" placeholder="Обязательно для статуса «Выполнено»">{}</textarea></label>
    <label>Ссылка на акт или отчёт<input type="url" name="evidence_url" value="{}"></label>
    <div class="pair"><label>Выручка, ₽<input inputmode="decimal" name="revenue" value="{}"></label>
    <label>Затраты, ₽<input inputmode="decimal" name="cost" value="{}"></label></div>
    <button>Сохранить</button></form><p class="documents-shortcut">{documents_link}</p><details><summary>История изменений</summary>{log}</details></section>"#,
    c["revision"],val(&c,"url"),val(&c,"title"),val(&c,"id"),val(&c,"decision"),val(&c,"decision_url"),
    val(r,"summary"),val(r,"evidence_url"),amount(r,"revenue_kopecks"),amount(r,"cost_kopecks"))).into_response()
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
async fn publish(State(g): State<Gateway>, Form(k): Form<common::CardKey>) -> Response {
    match g.publish(json!(k)).await {
        Ok(v) => Redirect::to(&format!("/#all/{}", v["task"])).into_response(),
        Err(e) => error(e),
    }
}
async fn save(State(g): State<Gateway>, Form(a): Form<Edit>) -> Response {
    let card = match build_card(&a) {
        Ok(c) => c,
        Err(e) => return error(e),
    };
    if let Err(error) = ensure_profile(&g, &a.profile).await {
        return self::error(error);
    }
    match g.dispatch("card_save", card).await {
        Ok(v) if v["kanzo_warning"].is_string()=>layout(&format!("<section><h1>Закупка сохранена</h1><p>{}</p><a href=\"/purchases\">Вернуться в журнал и повторить привязку</a></section>",val(&v,"kanzo_warning"))).into_response(),
        Ok(_) => Redirect::to(&format!("/purchases?profile={}", a.profile)).into_response(),
        Err(e) => error(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_uses_moscow_time_and_escapes_unrecognized_dates() {
        assert_eq!(
            recorded_time(&json!({"recorded_at":"2026-12-31T22:30:00.000Z"})),
            "01.01.2027 01:30 (МСК)"
        );
        assert_eq!(
            recorded_time(&json!({"recorded_at":"<unknown>"})),
            "&lt;unknown&gt;"
        );
    }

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
    fn outcome_escapes_links_and_requires_both_amounts() {
        let mut card = json!({"decision":"<title>","decision_url":"https://example.org/?x=1&y=2","result":{"summary":"акт","cost_kopecks":103}});
        let rendered = outcome(&card);
        assert!(rendered.contains("&lt;title&gt;") && rendered.contains("&amp;y=2"));
        assert!(!rendered.contains('₽'));
        card["result"]["revenue_kopecks"] = json!(100);
        assert!(outcome(&card).contains("−0,03 ₽"));
    }
}
