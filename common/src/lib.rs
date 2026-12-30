//! Types and local transport settings shared by the three services.
pub const WORKSPACE_SCOPE: &str = "local";

pub mod fields;
pub mod research;
pub mod runtime;
pub mod workflow;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Filters {
    /// Contract price in rubles, decimal string, e.g. "50000.00".
    pub min: Option<String>,
    pub max: Option<String>,
    /// Buyer tax number (10 digits).
    pub inn: Option<String>,
    /// 44 or 223.
    pub law: Option<u16>,
    /// DD.MM.YYYY
    pub published_from: Option<String>,
    /// DD.MM.YYYY
    pub published_to: Option<String>,
    /// DD.MM.YYYY
    pub deadline_from: Option<String>,
    /// DD.MM.YYYY
    pub deadline_to: Option<String>,
    /// 0 means only confirmed zero offers. Unknown counts are excluded.
    pub max_offers: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Both,
    Keywords,
    Item,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Competition,
    Deadline,
    Price,
    Newest,
}

#[derive(Default, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Pick {
    /// Match ANY term across registry search and/or position names. Up to 10 terms.
    pub terms: Vec<String>,
    /// Match ANY additional classifier ID (from categories), not a displayed code.
    pub categories: Vec<String>,
    pub scope: Scope,
    /// Exclude case-insensitive substrings of the procurement title.
    pub exclude: Vec<String>,
    pub filters: Filters,
    /// Minimum remaining hours to the deadline (Moscow time).
    pub min_hours: u32,
    /// Max pages per query, 1..50. Default 10. Up to 40 page requests per call.
    pub pages: Option<u32>,
    /// Return 1..100 matches after sorting. Default 20.
    pub top: Option<usize>,
    pub sort: Sort,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    #[default]
    PublicationDateTime,
    OfferDateEnd,
    MaxSum,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Asc,
    #[default]
    Desc,
}

#[derive(Default, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Search {
    /// Registry title, buyer or number.
    pub keywords: Option<String>,
    /// Name of an item in a contract.
    pub item: Option<String>,
    /// Public registry number, not the internal ID.
    pub number: Option<String>,
    pub categories: Vec<String>,
    /// Default "3" (open), "all" to include history, or 103, 11, 43, 63, 46, 45, 12 as strings.
    pub status: Option<String>,
    /// Page number, starts at 1.
    pub page: Option<u32>,
    /// 10, 25 or 50. Default 50.
    pub limit: Option<u32>,
    pub order: Order,
    pub dir: Direction,
    pub filters: Filters,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Id {
    /// Internal ID returned by pick/search, e.g. "867425", not the public number.
    pub id: String,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Term {
    /// OKPD2 / KKN code or words.
    pub term: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub sku: String,
    pub name: String,
    pub unit: String,
    /// Integer kopecks per unit, not rubles.
    pub unit_kopecks: u64,
    /// Price date, YYYY-MM-DD.
    pub as_of: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PriceBatch {
    #[serde(default)]
    #[schemars(skip)]
    pub profile: String,
    /// Upsert 1..100 records, identified by SKU.
    pub items: Vec<Price>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Feedback {
    #[serde(default)]
    #[schemars(skip)]
    pub profile: String,
    /// Internal purchase ID.
    pub id: String,
    pub decision: Decision,
    pub note: String,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Interested,
    Skip,
    Bid,
    Won,
    Lost,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfilePage {
    pub profile: String,
    #[serde(default)]
    pub offset: u32,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct History {
    /// Internal purchase ID.
    pub id: String,
    /// "summary", "detail" or "offers". Omit for all.
    pub kind: Option<String>,
    /// 1..50. Defaults to 10 most recent snapshots.
    pub limit: Option<u32>,
    #[serde(default)]
    pub offset: u32,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CardKey {
    #[serde(default)]
    #[schemars(skip)]
    pub profile: String,
    /// Stable purchase identifier. Use the internal ID for estore purchases.
    pub id: String,
}

/// A local document can be linked to a purchase.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DocumentKind {
    #[default]
    Contract,
    Annex,
    Act,
    Invoice,
    Other,
}
impl DocumentKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Contract => "Договор",
            Self::Annex => "Приложение или допсоглашение",
            Self::Act => "Акт",
            Self::Invoice => "Счёт",
            Self::Other => "Другой документ",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentUpload {
    pub profile: Option<String>,
    pub id: Option<String>,
    pub filename: String,
    #[serde(default)]
    pub kind: DocumentKind,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Documents {
    /// Omit to list all local documents.
    #[schemars(skip)]
    pub profile: Option<String>,
    /// Omit to list documents across all purchases.
    pub id: Option<String>,
    #[serde(default)]
    pub offset: u32,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentLink {
    pub document: i64,
    pub revision: i64,
    #[schemars(skip)]
    pub profile: Option<String>,
    pub id: Option<String>,
}
pub const LOCAL_DOCUMENT_MAX_BYTES: u64 = 1024 * 1024 * 1024;
/// Limit for cached public registry attachments.
pub const DOCUMENT_MAX_BYTES: usize = 20 * 1024 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Inbox,
    Review,
    Planned,
    Bid,
    Submitted,
    Won,
    Executing,
    Completed,
    Skipped,
    Lost,
}
pub fn on_purchases_board(stage: &str) -> bool {
    matches!(
        stage,
        "planned" | "bid" | "submitted" | "won" | "executing" | "completed" | "lost"
    )
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContractResult {
    /// Actual outcome or completion details, not a forecast.
    pub summary: String,
    pub evidence_url: Option<String>,
    pub revenue_kopecks: Option<u64>,
    pub cost_kopecks: Option<u64>,
}
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Card {
    #[serde(default)]
    #[schemars(skip)]
    pub profile: String,
    /// For estore use internal ID. For other sites supply a stable key.
    pub id: String,
    /// 0 creates a new card. Use the current revision to edit.
    pub revision: u32,
    pub title: String,
    /// Original public HTTP(S) link. Never fetched automatically.
    pub url: String,
    /// Structured details for an independent purchase. Use tender_item for a tender line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product: Option<workflow::Product>,
    /// Total purchase price. Computed from product.quantity and product.unit_kopecks when provided.
    pub price_kopecks: Option<u64>,
    /// Expected delivery date, YYYY-MM-DD.
    pub delivery_date: Option<String>,
    pub stage: Stage,
    /// Decision and reasoning.
    pub decision: String,
    /// Optional supporting link for a decision.
    pub decision_url: Option<String>,
    /// Mandatory for completed. Send the entire object when editing a card.
    pub result: Option<ContractResult>,
}
#[derive(Default, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Board {
    #[serde(default)]
    #[schemars(skip)]
    pub profile: String,
    pub stage: Option<Stage>,
    pub offset: u32,
}
#[derive(Default, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Page {
    pub offset: u32,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KnowledgeEdit {
    pub knowledge: Option<i64>,
    pub revision: u32,
    pub code: Option<String>,
    pub title: String,
    pub description: String,
}

#[derive(Default, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct KnowledgeQuery {
    /// Optional Latin name of a single entry.
    pub code: Option<String>,
    /// Search words to match in the Russian title, Latin name or description.
    pub query: String,
    pub offset: u32,
}

#[derive(Default, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct NotesSearch {
    /// Literal words in the note. Empty lists all notes.
    pub query: String,
    /// Restrict to unlinked notes and purchases associated with this supplier.
    #[schemars(skip)]
    pub profile: Option<String>,
    /// Restrict to this purchase and unlinked notes.
    pub id: Option<String>,
    pub offset: u32,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Role {
    pub name: String,
    pub prompt: String,
    pub revision: u32,
}

/// Codex settings pinned to an agent and copied to its new conversations.
#[derive(Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AgentOptions {
    /// Empty means the selected model's default.
    pub effort: String,
    pub speed: String,
}
impl AgentOptions {
    pub fn valid(&self) -> bool {
        [&self.effort, &self.speed].into_iter().all(|x| {
            x.len() <= 64
                && x.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        })
    }
}

/// Each user-created agent owns its instructions. Shared knowledge is read at run time.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    #[serde(default)]
    pub options: AgentOptions,
    pub name: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    pub revision: u32,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentKey {
    pub name: String,
    /// Pin a revision when launching a previously reviewed assignment.
    pub revision: Option<u32>,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SavedView {
    pub name: String,
    /// Kanzo filter expression, e.g. tag:выборгский tag:нет-цены
    pub query: String,
    pub revision: u32,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskId {
    pub task: i64,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KanzoBoard {
    pub query: Option<String>,
    pub project: Option<String>,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskEdit {
    pub task: i64,
    /// For an independent task only. Use project_link for a purchase.
    pub project: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub url: Option<String>,
    pub human: Option<bool>,
    /// 0 through 3 as a string, or an empty string to clear.
    pub priority: Option<String>,
    /// Comma-separated Kanzo task keys. Empty string clears dependencies.
    pub waits_on: Option<String>,
    /// One of todo, doing, review, done. This is a work status, never a contract decision.
    pub status: Option<String>,
    /// Replacement list of Kanzo tags. Omit to preserve.
    pub tags: Option<Vec<String>>,
    pub comment: Option<String>,
}
#[derive(Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardFieldQuery {
    pub board: String,
    pub records: Vec<String>,
}

/// Search local records. Never sent to the registry.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WorkspaceSearch {
    pub query: String,
    pub kind: SearchKind,
    /// Restrict to one supplier profile. Omit to include all suppliers.
    #[schemars(skip)]
    pub profile: Option<String>,
    /// Group supplier records of the same procurement in purchase results.
    #[schemars(skip)]
    pub unique_purchases: bool,
    /// Restrict purchase results to procurement work and its history.
    pub on_purchases_board: bool,
    /// Page offset per group. Use a specific kind for the next page.
    pub offset: u32,
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    #[default]
    All,
    Purchases,
    Contracts,
    /// Latest public tender attachments, separate from uploaded contracts. Request explicitly.
    RegistryDocuments,
    Prices,
}
