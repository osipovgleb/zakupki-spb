//! Each transport serves exactly one catalog. Listing and calling use the same router.
// Define the schema, annotations and handler together. The downstream operation
// always has the tool's name. Only the Kanban service receives writer metadata.
macro_rules! catalog {
    ($router:ident; $(
        annotations(read_only = $read:literal, destructive = $destructive:literal, open_world = $open:literal) {
            $( $name:ident($input:ty) => $description:literal; )+
        }
    )+) => {
        use rmcp::{handler::server::wrapper::Parameters, model::{CallToolResult, RequestMetaObject}, tool};
        #[rmcp::tool_router(router = $router, vis = "pub(super)")]
        impl super::Server {
            $($(
                #[tool(description = $description, annotations(
                    read_only_hint = $read, destructive_hint = $destructive, open_world_hint = $open
                ))]
                async fn $name(&self, meta: RequestMetaObject, Parameters(p): Parameters<$input>) -> CallToolResult {
                    self.forward(&meta, stringify!($name), p).await
                }
            )+)+
        }
    };
}

mod input;
mod kanban;
mod registry;

use crate::{Gateway, client, workspace};
use anyhow::{Result, bail};
use rmcp::{
    ServerHandler,
    handler::server::router::tool::ToolRouter,
    model::{CallToolResult, Implementation, ServerCapabilities, ServerConfig},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Kanban,
    Registry,
}

impl Part {
    pub const ALL: [Self; 2] = [Self::Kanban, Self::Registry];

    pub fn parse(arg: &str) -> Result<Self> {
        match arg {
            "kanban" => Ok(Self::Kanban),
            "registry" => Ok(Self::Registry),
            _ => bail!("Укажите раздел MCP: kanban или registry"),
        }
    }

    pub fn path(self) -> &'static str {
        match self {
            Self::Kanban => "/mcp/kanban",
            Self::Registry => "/mcp/registry",
        }
    }

    fn router(self) -> &'static ToolRouter<Server> {
        static KANBAN: LazyLock<ToolRouter<Server>> = LazyLock::new(Server::kanban_tools);
        static REGISTRY: LazyLock<ToolRouter<Server>> = LazyLock::new(Server::registry_tools);
        match self {
            Self::Kanban => &KANBAN,
            Self::Registry => &REGISTRY,
        }
    }
}

#[derive(Clone)]
pub struct Server {
    pub gateway: Gateway,
    pub part: Part,
    pub via_mcp: bool,
}

#[rmcp::tool_handler(router = self.part.router())]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let name = match self.part {
            Part::Kanban => "zakaz-spb-kanban",
            Part::Registry => "zakaz-spb-registry",
        };
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(name, env!("CARGO_PKG_VERSION")))
    }
}

impl Server {
    async fn forward(
        &self,
        meta: &rmcp::model::RequestMetaObject,
        operation: &str,
        args: impl Serialize,
    ) -> CallToolResult {
        if self.via_mcp {
            let reply = client::rpc(
                &self.gateway.client,
                self.part,
                "tools/call",
                json!({"name":operation,"arguments":args}),
            )
            .await;
            return match reply.and_then(|result| Ok(serde_json::from_value(result)?)) {
                Ok(result) => result,
                Err(error) => CallToolResult::structured_error(json!({"error":error.to_string()})),
            };
        }
        let args = json!(args);
        let offset = args["offset"].as_u64().unwrap_or(0) as usize;
        let result = match self.part {
            Part::Registry => crate::registry::command(&self.gateway, operation, args).await,
            Part::Kanban => {
                crate::kanban::command(&self.gateway.writer(meta), operation, args).await
            }
        };
        match result {
            Ok(mut v) => {
                paginate(operation, &mut v, offset);
                workspace::public_result(operation, &mut v);
                CallToolResult::structured(v)
            }
            Err(e) => CallToolResult::structured_error(json!({"error":e.to_string()})),
        }
    }
}

// UI tables sort the full snapshot locally. Return bounded pages only to MCP clients.
fn paginate(op: &str, data: &mut Value, offset: usize) {
    const LIMIT: usize = 50;
    let mut more = false;
    let mut page = |value: &mut Value| {
        if let Some(rows) = value.as_array_mut() {
            rows.drain(..offset.min(rows.len()));
            more |= rows.len() > LIMIT;
            rows.truncate(LIMIT);
        }
    };
    match op {
        "feed_read" => {
            if let Some(rows) = data.pointer_mut("/data/rows") {
                page(rows);
            }
            page(&mut data["excluded"]);
        }
        "research_board" | "purchase_groups" | "archive_list" => page(&mut data["items"]),
        _ => return,
    }
    data["next_offset"] = json!(more.then(|| offset + LIMIT));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_are_disjoint_and_internal_operations_are_absent() {
        let kanban = Part::Kanban.router();
        let registry = Part::Registry.router();
        for tool in kanban.list_all() {
            assert!(!registry.has_route(&tool.name), "{}", tool.name);
            assert_eq!(json!(tool)["annotations"]["openWorldHint"], false);
        }
        for name in [
            "search",
            "pick",
            "offers",
            "detail",
            "detail_refresh",
            "detail_cached",
            "history",
            "categories",
            "registry_progress",
            "registry_columns",
            "feed_read",
            "feed_status",
            "feed_refresh",
            "feed_configure",
        ] {
            assert!(registry.has_route(name), "{name}");
        }
        for part in Part::ALL {
            for name in [
                "research_decline",
                "chat",
                "schedule",
                "research_started",
                "feed_take",
                "observe",
                "registry_next",
                "registry_failure",
                "purchase_board_clear",
                "tender_followups",
            ] {
                assert!(!part.router().has_route(name), "{part:?} {name}");
            }
        }
        for arg in ["", "all", "list", "stdio", "call"] {
            assert!(Part::parse(arg).is_err());
        }
    }

    #[test]
    fn ui_commands_have_a_tool_except_the_desktop_chat_callback() {
        let ui = include_str!(concat!(env!("OUT_DIR"), "/ui.js"));
        let mut names = std::collections::BTreeSet::new();
        for prefix in ["call('", "personal('", "call(\"", "personal(\""] {
            for suffix in ui.split(prefix).skip(1) {
                let name = suffix.split(['\'', '"']).next().unwrap();
                if name != "research_started" {
                    names.insert(name);
                }
            }
        }
        assert!(names.contains("research_enqueue") && names.contains("tender_decide"));
        // These calls choose the command at runtime.
        names.extend([
            "settings",
            "role_save",
            "view_save",
            "notes_board",
            "notes_search",
            "detail_cached",
            "detail_refresh",
        ]);
        for name in names {
            assert!(
                Part::ALL.iter().any(|p| p.router().has_route(name)),
                "Missing tool: {name}"
            );
        }
    }

    #[test]
    fn owner_only_actions_cannot_be_supplied_as_arguments() {
        for action in [
            "approved",
            "submitted",
            "won",
            "rejected",
            "unviable",
            "completed",
        ] {
            assert!(
                serde_json::from_value::<input::TenderChange>(
                    json!({"action":action, "id":"1", "revision":1})
                )
                .is_err()
            );
        }
        assert!(
            serde_json::from_value::<input::MoveNotes>(json!({"items":[], "state":"done"}))
                .is_err()
        );
        assert!(
            serde_json::from_value::<input::Note>(json!({"revision":0,"state":"done","text":"!"}))
                .is_err()
        );
        assert!(
            serde_json::from_value::<common::Search>(json!({"keywords":"ink","note":"private"}))
                .is_err()
        );
    }

    #[test]
    fn pagination_preserves_coverage_and_follows_longer_archive() {
        let feed =
            json!({"data":{"rows":[1,2],"total":123},"excluded":(0..51).collect::<Vec<_>>()});
        let mut first = feed.clone();
        paginate("feed_read", &mut first, 0);
        assert_eq!(first["data"]["total"], 123);
        assert_eq!(first["excluded"].as_array().unwrap().len(), 50);
        assert_eq!(first["next_offset"], 50);
        let mut last = feed;
        paginate("feed_read", &mut last, 50);
        assert_eq!(last["data"]["rows"], json!([]));
        assert_eq!(last["excluded"], json!([50]));
        assert!(last["next_offset"].is_null());
        let mut empty = json!({"data":null,"excluded":[]});
        paginate("feed_read", &mut empty, 100);
        assert!(empty["data"].is_null());
    }
}
