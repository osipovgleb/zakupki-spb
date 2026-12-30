use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ItemParameter {
    /// A single property, e.g. "Объём" or "Длина кабеля".
    pub name: String,
    /// Include units, limits and tolerances, e.g. "от 1,5 до 2 м".
    pub value: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Product {
    pub parameters: Option<Vec<ItemParameter>>,
    pub quantity: Option<String>,
    pub unit: Option<String>,
    pub unit_kopecks: Option<u64>,
    pub supplier: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TenderItem {
    /// Parent research ID. One line per product or service, scoped to this tender.
    pub id: String,
    /// Stable line key (ASCII letters, digits, dot, dash or underscore).
    pub line: String,
    /// Revision of this line from related_purchases. Zero creates.
    pub revision: u32,
    /// Short product or service name. Put each technical requirement in parameters.
    pub title: String,
    /// One name/value per requirement in the tender specification.
    pub parameters: Option<Vec<ItemParameter>>,
    /// Public source of the requirements, distinct from the supplier's offer.
    pub spec_url: Option<String>,
    /// Positive decimal, up to six fractional digits. Omit for unknown volume.
    pub quantity: Option<String>,
    pub unit: String,
    pub unit_kopecks: Option<u64>,
    pub supplier: Option<String>,
    /// Direct supplier offer for this item. Never the tender notice.
    pub url: Option<String>,
    pub delivery_date: Option<String>,
    /// Quote date, assumptions and notes not covered by parameters.
    pub details: Option<String>,
    /// Other suppliers, prices and links, not part of the cost.
    pub alternatives: Option<String>,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PersonalTask {
    pub id: String,
    /// Stable task key unique within the tender. Reuse for retries.
    pub key: String,
    /// One short action for the owner, starting with a verb.
    pub text: String,
    /// Why this action is needed, separate from the action and its deadline.
    pub reason: Option<String>,
    /// Moscow time YYYY-MM-DDTHH:MM
    pub reminder: Option<String>,
    /// normal or high
    pub priority: Option<String>,
    /// Wait for the owner to answer and resume after completion.
    #[serde(default)]
    pub blocking: bool,
    /// Linked item ID, if relevant.
    pub related: Option<String>,
    /// For an existing task, current note revision. Omit for creation only.
    pub revision: Option<u32>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Decline {
    pub id: String,
    pub revision: u32,
    pub reason: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Experience {
    pub id: String,
    /// Distinctive keyword from this tender or its planned items, at least four characters.
    pub query: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Learning {
    pub id: String,
    /// Topic, e.g. paper-delivery. Only agent observations are appended.
    pub topic: String,
    pub title: String,
    pub text: String,
}
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BidPackage {
    pub id: String,
    pub revision: u32,
    /// Draft offer, attachments, sources, required signatures and missing information.
    pub draft: String,
    /// IDs of local documents linked to this tender.
    #[serde(default)]
    pub documents: Vec<i64>,
}
