use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Queued,
    Specs,
    Pricing,
    Checking,
    /// Final advice against participation. No refusal, archive or contract change.
    NotRecommended,
    Ready,
}

/// Forecast only. Costs are cumulative for priced quantities, including known overheads.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Estimate {
    pub total: u32,
    pub priced: u32,
    /// Proposed offer, not the ceiling. Use integer kopecks.
    pub bid_kopecks: u64,
    /// Total for priced quantities plus all costs already accounted for, in kopecks.
    pub cost_kopecks: u64,
    /// True only after delivery, taxes, packaging and other necessary costs are accounted for.
    pub overhead_included: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResearchUpdate {
    #[serde(default)]
    #[schemars(skip)]
    pub profile: String,
    pub id: String,
    /// Current research revision, separate from the purchase revision.
    pub revision: u32,
    pub phase: Phase,
    /// New findings, sources, calculations or checks. Appended to the journal.
    pub note: String,
    /// Main risks, an empty string clears resolved risks. Omission preserves them.
    pub risks: Option<String>,
    /// What to check next. For not_recommended, the condition for reconsideration.
    pub next_action: Option<String>,
    /// For a desktop lead's final intermediate step only. Exact saved agent name from agents.
    /// Describe the specialist's work in next_action. Do not delegate a final recommendation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delegate_to: Option<String>,
    /// Cumulative snapshot. Omission preserves the previous estimate.
    pub estimate: Option<Estimate>,
    /// IDs returned by notes_search that actually contributed to this step.
    #[serde(default)]
    pub used_notes: Vec<i64>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectLink {
    #[serde(default)]
    #[schemars(skip)]
    pub profile: String,
    pub id: String,
    /// Copy the exact project returned by kanzo_boards for a custom board.
    pub project: String,
    /// Only for an explicit request to move the card off the research board.
    #[serde(default)]
    pub move_from_research: bool,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardList {
    /// Optional saved purchase. Include current links and manual exclusions.
    pub card: Option<crate::CardKey>,
}
