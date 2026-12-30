//! Contract vault: metadata through MCP, binary files through the store service.
use crate::{Gateway, STORE, authenticated, board};
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use common::{CardKey, DOCUMENT_MAX_BYTES, DocumentKind, DocumentUpload, Documents};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn router(gateway: Gateway) -> Router {
    Router::new()
        .route("/contracts", get(home))
        .route("/contracts/list", get(list))
        .route("/contracts/upload", post(upload))
        .route("/contracts/file/{document}", get(download))
        .route(
            "/workspace/documents.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("documents.js"),
                )
            }),
        )
        .layer(DefaultBodyLimit::max(DOCUMENT_MAX_BYTES))
        .layer(middleware::from_fn(board::local_only))
        .with_state(gateway)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct View {
    profile: String,
    id: Option<String>,
    offset: u32,
}

async fn home(State(g): State<Gateway>, Query(view): Query<View>) -> Response {
    match render(&g, view).await {
        Ok(body) => board::layout(&body).into_response(),
        Err(error) => board::error(error),
    }
}

fn kind_options() -> String {
    [
        DocumentKind::Contract,
        DocumentKind::Annex,
        DocumentKind::Act,
        DocumentKind::Invoice,
        DocumentKind::Other,
    ]
    .into_iter()
    .map(|kind| {
        format!(
            "<option value='{}'>{}</option>",
            json!(kind).as_str().unwrap(),
            kind.label()
        )
    })
    .collect()
}

pub fn upload_form(profile: &str, id: &str) -> String {
    format!(
        r#"<form class="document-upload" method="post" action="/contracts/upload" data-doc-upload data-profile="{}" data-purchase="{}">
        <h2>Прикрепить документ</h2><p>Договор, приложение, акт или счёт. Файл до 20 МБ будет сохранён у этой закупки.</p>
        <div class="pair"><label>Тип документа<select name="kind">{}</select></label>
        <label>Файл<input type="file" name="file" required></label></div>
        <button type="submit">Прикрепить документ</button><p data-upload-status role="status"></p>
        <noscript>Для загрузки файлов включите JavaScript.</noscript></form>"#,
        board::h(profile),
        board::h(id),
        kind_options()
    )
}

fn file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} Б")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} КБ", bytes as f64 / 1024.0).replace('.', ",")
    } else {
        format!("{:.1} МБ", bytes as f64 / 1048576.0).replace('.', ",")
    }
}

async fn render(g: &Gateway, view: View) -> Result<String> {
    let mut profiles = Vec::new();
    let mut offset = 0;
    loop {
        let page = g.post(STORE, "profiles", json!({"offset":offset})).await?;
        profiles.extend(
            page["items"]
                .as_array()
                .context("Нет списка профилей")?
                .iter()
                .cloned(),
        );
        match page["next_offset"].as_u64() {
            Some(next) if next > offset => offset = next,
            _ => break,
        }
    }
    let Some(first) = profiles.first() else {
        return Ok("<div class='vault-heading'><h1>Договоры</h1></div><div class='vault-empty'><h2>Пока нет документов</h2><p>Договоры, приложения, акты и счета прикрепляются к карточкам закупок.</p><a class='button' href='/edit'>Добавить закупку</a></div>".into());
    };
    let profile = if view.profile.is_empty() {
        first["profile"].as_str().unwrap_or_default().to_owned()
    } else {
        view.profile
    };
    g.post(STORE, "profile_get", json!({"profile":profile}))
        .await?;
    let id = view.id.filter(|id| !id.is_empty());
    let data = g
        .post(
            STORE,
            "documents",
            json!({"profile":profile,"id":id,"offset":view.offset}),
        )
        .await?;
    let p = board::h(&profile);
    let mut body = format!(
        "<nav><a href='/'>Доска задач</a><a href='/purchases?profile={p}'>Закупки</a><a class='current' href='/contracts?profile={p}'>Договоры</a></nav><div class='vault-heading'><h1>Договоры</h1><p>Документы хранятся по закупкам: договоры, приложения, акты и счета.</p></div><nav>"
    );
    let show_profiles = profiles.len() > 1;
    for item in profiles.into_iter().filter(|_| show_profiles) {
        let key = board::val(&item, "profile");
        let current = if key == p { "current" } else { "" };
        body += &format!(
            "<a class='{current}' href='/contracts?profile={key}'>{}</a>",
            board::val(&item, "name")
        );
    }
    body += "</nav>";
    if let Some(id) = &id {
        let history = g
            .post(STORE, "card_history", json!({"profile":profile,"id":id}))
            .await?;
        let card = &history["items"][0];
        let link = g
            .post(STORE, "link", json!({"profile":profile,"id":id}))
            .await?;
        let k = board::h(id);
        body += &format!(
            "<section class='vault-upload'><small>ДОКУМЕНТЫ ЗАКУПКИ · {k}</small><h2>{}</h2><p><a href='/edit?profile={p}&amp;id={k}'>Решение и результат</a>",
            board::val(card, "title")
        );
        if let Some(task) = link["task"].as_i64() {
            body += &format!(" · <a href='/#all/{task}'>Открыть карточку на доске</a>");
        }
        body += "</p>";
        body += &upload_form(&profile, id);
        body += "</section>";
    }
    let rows = data["items"].as_array().context("Нет списка документов")?;
    if rows.is_empty() {
        body += if id.is_some() {
            "<div class='vault-empty'><h2>У этой закупки пока нет документов</h2><p>Прикрепите первый файл в форме выше. Документы также будут доступны прямо из карточки на доске.</p></div>"
        } else {
            "<div class='vault-empty'><h2>Хранилище пока пусто</h2><p>Откройте закупку и прикрепите договор или другой документ. Здесь появятся файлы всех закупок выбранного профиля.</p><a class='button' href='/purchases'>Открыть закупки</a></div>"
        };
    }
    let mut groups: Vec<(&str, Vec<&Value>)> = Vec::new();
    for row in rows {
        let key = row["id"].as_str().unwrap_or_default();
        if let Some((_, group)) = groups.iter_mut().find(|(id, _)| *id == key) {
            group.push(row);
        } else {
            groups.push((key, vec![row]));
        }
    }
    for (key, group) in groups {
        let k = board::h(key);
        body += &format!(
            "<article class='vault-group'><div class='row'><div><small>ЗАКУПКА · {k}</small><h2><a href='/contracts?profile={p}&amp;id={k}'>{}</a></h2></div><a href='/edit?profile={p}&amp;id={k}'>Карточка закупки →</a></div><ul class='document-list'>",
            board::val(group[0], "title")
        );
        for row in group {
            let document = row["document"].as_i64().unwrap_or_default();
            let kind = serde_json::from_value::<DocumentKind>(row["kind"].clone())?.label();
            body += &format!(
                "<li><div><a href='/contracts/file/{document}?profile={p}&amp;id={k}' download>{}</a><small>{kind} · {} · {}</small></div><a class='document-download' href='/contracts/file/{document}?profile={p}&amp;id={k}' download>Скачать</a></li>",
                board::val(row, "filename"),
                file_size(row["size_bytes"].as_u64().unwrap_or_default()),
                board::recorded_time(row)
            );
        }
        body += "</ul></article>";
    }
    if let Some(next) = data["next_offset"].as_u64() {
        let selected = id
            .as_ref()
            .map(|key| format!("&amp;id={}", board::h(key)))
            .unwrap_or_default();
        body += &format!(
            "<nav><a href='/contracts?profile={p}{selected}&amp;offset={next}'>Следующие документы →</a></nav>"
        );
    }
    body += "<script src='/workspace/documents.js'></script>";
    Ok(body)
}

async fn list(State(g): State<Gateway>, Query(q): Query<Documents>) -> Response {
    match g.post(STORE, "documents", q).await {
        Ok(value) => Json(value).into_response(),
        Err(error) => json_error(error),
    }
}

fn json_error(error: anyhow::Error) -> Response {
    let message = error.to_string();
    let status = if message.starts_with("404:") {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(json!({"error":message}))).into_response()
}

async fn upload(
    State(g): State<Gateway>,
    Query(meta): Query<DocumentUpload>,
    body: Bytes,
) -> Response {
    let result = async {
        ensure!(!body.is_empty(), "Выберите непустой файл");
        // Explicitly confirm the profile and purchase before writing any bytes.
        g.post(STORE, "profile_get", json!({"profile":meta.profile}))
            .await?;
        g.post(
            STORE,
            "card_history",
            json!({"profile":meta.profile,"id":meta.id}),
        )
        .await?;
        let response = authenticated(g.client.post(format!("{STORE}/files")))?
            .query(&meta)
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(body)
            .send()
            .await?;
        let status = response.status();
        let value: Value = response
            .json()
            .await
            .context("Хранилище не вернуло ответ")?;
        ensure!(
            status.is_success(),
            "{}: {}",
            status.as_u16(),
            value["error"]
                .as_str()
                .unwrap_or("Не удалось сохранить документ")
        );
        Ok::<_, anyhow::Error>(value)
    }
    .await;
    match result {
        Ok(value) => (StatusCode::CREATED, Json(value)).into_response(),
        Err(error) => json_error(error),
    }
}

async fn download(
    State(g): State<Gateway>,
    Path(document): Path<i64>,
    Query(key): Query<CardKey>,
) -> Response {
    let result = async {
        let response = authenticated(g.client.get(format!("{STORE}/files/{document}")))?
            .query(&key)
            .send()
            .await?;
        let status = response.status();
        let mut builder = Response::builder().status(status);
        for name in [
            header::CONTENT_TYPE,
            header::CONTENT_DISPOSITION,
            header::CONTENT_LENGTH,
            header::X_CONTENT_TYPE_OPTIONS,
        ] {
            if let Some(value) = response.headers().get(&name) {
                builder = builder.header(name, value);
            }
        }
        let bytes = response.bytes().await?;
        Ok::<_, anyhow::Error>(builder.body(Body::from(bytes))?)
    }
    .await;
    result.unwrap_or_else(board::error)
}
