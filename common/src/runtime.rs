//! Desktop binds only to loopback. Compose uses its isolated service networks.
use axum::Router;

pub const DESKTOP: bool = cfg!(feature = "desktop");
pub const REGISTRY: &str = if DESKTOP {
    "http://127.0.0.1:18780"
} else {
    "http://registry:8080"
};
pub const STORE: &str = if DESKTOP {
    "http://127.0.0.1:18781"
} else {
    "http://store:8081"
};
pub const KANZO: &str = if DESKTOP {
    "http://127.0.0.1:18784"
} else {
    "http://kanzo:4242"
};
pub const LOCAL: &str = if DESKTOP {
    "http://127.0.0.1:18787"
} else {
    "http://127.0.0.1:8787"
};
pub const STORE_BIND: &str = if DESKTOP {
    "127.0.0.1:18781"
} else {
    "0.0.0.0:8081"
};
pub const REGISTRY_BIND: &str = if DESKTOP {
    "127.0.0.1:18780"
} else {
    "0.0.0.0:8080"
};
pub const WEB_BIND: &str = if DESKTOP {
    "127.0.0.1:18787"
} else {
    "0.0.0.0:8787"
};

pub fn data_dir() -> std::io::Result<std::path::PathBuf> {
    if !DESKTOP {
        return Ok("/data".into());
    }
    std::env::home_dir()
        .map(|h| h.join("Library/Application Support/Zakaz SPB"))
        .ok_or_else(|| std::io::Error::other("Не найден домашний каталог"))
}

pub fn token() -> std::io::Result<String> {
    let token = std::fs::read_to_string(data_dir()?.join("access"))?;
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(std::io::Error::other("Некорректный ключ приложения"));
    }
    Ok(token)
}

/// Only the local app and its stdio connector should call internal APIs.
pub fn internal(router: Router) -> std::io::Result<Router> {
    if !DESKTOP {
        return Ok(router);
    }
    use axum::{
        extract::Request,
        http::StatusCode,
        middleware::{self, Next},
        response::IntoResponse,
    };
    let auth = format!("Bearer {}", token()?);
    Ok(
        router.layer(middleware::from_fn(move |req: Request, next: Next| {
            let ok = req
                .headers()
                .get("authorization")
                .is_some_and(|v| v.as_bytes() == auth.as_bytes());
            async move {
                if !ok {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                next.run(req).await
            }
        })),
    )
}
