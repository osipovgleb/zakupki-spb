//! Public inputs for workspace commands. Owner decisions and internal job parameters
//! are deliberately absent from these schemas.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeedConfig {
    pub revision: u32,
    /// 0 disables automatic refresh, otherwise 5 to 1440.
    pub minutes: u32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Columns {
    pub columns: Vec<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeedExclusion {
    pub id: String,
    pub excluded: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Enqueue {
    pub id: String,
    /// Select by registry ID even when saved under another workspace key.
    #[serde(default)]
    pub from_feed: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Groups {
    pub id: Option<String>,
    pub task: Option<i64>,
    #[serde(default)]
    pub feed: bool,
    #[serde(default)]
    pub offset: u32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub task: i64,
    pub project: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArchiveTask {
    pub task: i64,
    pub project: String,
    pub archived: bool,
    /// Current task title, required when archiving.
    pub title: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResearchLink {
    pub id: String,
    pub related: String,
    pub linked: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub id: String,
    pub task: i64,
    pub comment: i64,
    pub text: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveAction {
    Archived,
    Restore,
    Cancelled,
    Expired,
    Move,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Column {
    Todo,
    Doing,
    Review,
    Transferred,
    Done,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TenderChange {
    pub id: String,
    pub revision: u32,
    pub action: ArchiveAction,
    pub reason: Option<String>,
    pub column: Option<Column>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrderState {
    Planned,
    ToBuy,
    Ordered,
    Received,
    Removed,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OrderStatus {
    pub id: String,
    pub related: String,
    pub revision: u32,
    pub status: OrderState,
    #[serde(default)]
    pub restore: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MainAgent {
    pub name: String,
    pub revision: u32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotesBoard {
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub offset: u32,
    #[serde(default)]
    pub query: String,
    pub id: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NoteState {
    Inbox,
    Later,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub note: Option<i64>,
    pub revision: u32,
    pub text: String,
    pub state: NoteState,
    /// Moscow time, YYYY-MM-DDTHH:MM.
    pub reminder: Option<String>,
    #[serde(default)]
    pub purchases: Vec<common::CardKey>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoteKey {
    pub note: i64,
    pub revision: u32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveNotes {
    pub items: Vec<NoteKey>,
    pub state: NoteState,
    pub before: Option<i64>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArchiveNote {
    pub note: i64,
    pub revision: u32,
    pub archived: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FieldBoard {
    Research,
    Purchases,
    Notes,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayoutSave {
    pub board: FieldBoard,
    pub layout: common::fields::Layout,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ValuesSave {
    pub board: FieldBoard,
    pub record: String,
    pub entry: common::fields::Entry,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectCreate {
    pub project: String,
    pub name: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectEdit {
    pub project: String,
    pub name: Option<String>,
    pub color: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectMove {
    pub project: String,
    pub before: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectKey {
    pub project: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskCreate {
    pub project: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskMove {
    pub task: i64,
    pub status: String,
    pub before: Option<i64>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Comment {
    pub task: i64,
    pub comment: i64,
}
