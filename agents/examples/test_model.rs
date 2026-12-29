//! Non-LLM fixture for isolated integration tests. Never shipped in runtime images.
use axum::{Json, Router, routing::post};
use serde_json::{Value, json};

async fn reply(Json(req): Json<Value>) -> Json<Value> {
    let tools = req["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["function"]["name"] == "profiles"));
    assert!(tools.iter().any(|t| t["function"]["name"] == "card_save"));
    assert!(!req["messages"][0]["content"].as_str().unwrap().is_empty());
    let last = req["messages"].as_array().unwrap().last().unwrap();
    let message = if last["role"] == "tool" {
        assert_eq!(last["tool_call_id"], "lookup");
        assert!(last["content"].as_str().unwrap().contains("demo"));
        json!({"role":"assistant","content":"Проверка прошла. Получен профиль demo через MCP."})
    } else {
        json!({"role":"assistant","content":null,"tool_calls":[{"id":"lookup","type":"function","function":{"name":"profiles","arguments":"{}"}}]})
    };
    Json(json!({"choices":[{"message":message}]}))
}

#[tokio::main]
async fn main() {
    let router = Router::new().route("/v1/chat/completions", post(reply));
    axum::serve(
        tokio::net::TcpListener::bind("0.0.0.0:8085").await.unwrap(),
        router,
    )
    .await
    .unwrap();
}
