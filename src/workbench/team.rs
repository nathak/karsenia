//! The app's own team mode: a chat can have two helper subagents (an explorer that reads and searches, an advisor that designs and
//! checks) with a model and an effort of their own, and the lead's effort. The settings are kept per chat in the workbench file and
//! handed to `claude` as `--agents` (the two definitions) and `--effort` (the lead); the delegation rule is in the agents'
//! descriptions, so a message carries only one short line (`GUIDANCE`).
use serde::{Deserialize, Serialize};

/// How hard a model thinks (Claude Code's `--effort` levels; which ones a model accepts depends on the model).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    pub const ALL: [Effort; 5] = [Self::Low, Self::Medium, Self::High, Self::Xhigh, Self::Max];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.as_str() == word)
    }
}

/// How much the lead is told to hand to the helpers. Only the helpers' `description` texts differ (the one-line guidance of a message stays
/// the same, so the prompt cache holds), never their tools, models or efforts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Delegation {
    /// The explorer for big searches only, no final check unless the person asks for one.
    Lean,
    #[default]
    Balanced,
    /// Close to how the helpers were described before this setting existed: most reading and every non-trivial edit goes through them.
    Thorough,
}

impl Delegation {
    pub const ALL: [Delegation; 3] = [Self::Lean, Self::Balanced, Self::Thorough];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lean => "lean",
            Self::Balanced => "balanced",
            Self::Thorough => "thorough",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.as_str() == word)
    }
}

/// The two helpers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sub {
    Explorer,
    Advisor,
}

impl Sub {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Explorer => "explorer",
            Self::Advisor => "advisor",
        }
    }
}

/// One helper's model (None: the lead's) and effort (None: the model's own).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RoleSet {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<Effort>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Team {
    #[serde(default)]
    pub on: bool,
    #[serde(default)]
    pub lead_effort: Option<Effort>,
    #[serde(default = "explorer_default")]
    pub explorer: RoleSet,
    #[serde(default = "advisor_default")]
    pub advisor: RoleSet,
    /// A file that never chose one reads as `Balanced`.
    #[serde(default)]
    pub delegation: Delegation,
}

fn explorer_default() -> RoleSet {
    RoleSet { model: Some("haiku".into()), effort: None }
}

fn advisor_default() -> RoleSet {
    RoleSet { model: Some("opus".into()), effort: None }
}

impl Default for Team {
    fn default() -> Self {
        Self { on: false, lead_effort: None, explorer: explorer_default(), advisor: advisor_default(), delegation: Delegation::default() }
    }
}

impl Team {
    pub fn role(&self, which: Sub) -> &RoleSet {
        match which {
            Sub::Explorer => &self.explorer,
            Sub::Advisor => &self.advisor,
        }
    }

    pub fn role_mut(&mut self, which: Sub) -> &mut RoleSet {
        match which {
            Sub::Explorer => &mut self.explorer,
            Sub::Advisor => &mut self.advisor,
        }
    }
}

/// The models a helper can be given by name (the rest of the accepted ones are full ids).
pub const ROLE_ALIASES: [&str; 6] = ["sonnet", "opus", "haiku", "fable", "sonnet[1m]", "opus[1m]"];

/// A helper's model as typed: an alias or a full model id; anything else (spaces, quotes, a path) is refused.
pub fn role_model_ok(name: &str) -> bool {
    ROLE_ALIASES.contains(&name)
        || (name.len() <= 64
            && name.starts_with("claude-")
            && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-' || c == '_'))
}

/// The one line a message carries while team mode is on. It does not say when to delegate (that is in the helpers' descriptions, which
/// differ by `Delegation`): a line that demanded a design and a final check every time would override a lean setting.
pub const GUIDANCE: &str = "<workbench_team>Team mode: the explorer and advisor subagents are available; use them as their descriptions say.</workbench_team>";

/// What the lead is told about the explorer, by setting. The hint about a stronger model is added only when the explorer's own model is a
/// small one: the Agent tool takes a `model` for one call (measured with 2.1.333: the named model ran, whatever the agent was defined with).
fn explorer_description(delegation: Delegation, small_model: bool) -> String {
    let mut text = match delegation {
        Delegation::Lean => "Use only when the answer needs reading 5+ files or searching locations you cannot guess. For anything smaller, read or grep yourself. Read-only. In the brief, state the goal and the output you need.".to_owned(),
        Delegation::Balanced => "Use when the answer needs reading more than ~3 files, searching unknown locations, or web/docs lookup. For a known file or a single grep, do it yourself. Launch independent searches in parallel in one message. Read-only. In the brief, state the goal, what is already ruled out, and the output you need.".to_owned(),
        Delegation::Thorough => "Use proactively for any search or reading across the project before editing. Fast and read-only; answers with paths, line numbers and facts. Launch independent searches in parallel in one message.".to_owned(),
    };
    if small_model && delegation != Delegation::Lean {
        text.push_str(" For hard multi-file reasoning, pass model \"sonnet\" in the Agent call.");
    }
    text
}

fn advisor_description(delegation: Delegation) -> &'static str {
    match delegation {
        Delegation::Lean => "DESIGN: only before edits that change a public API, data/migrations, or security. No final check unless the user asks for one. Read-only. Include the diff or the changed path:line ranges in the brief.",
        Delegation::Balanced => "DESIGN: before edits that touch 2+ files, a public API, data/migrations, or security. FINAL CHECK: only after a DESIGN was requested, or when the diff exceeds ~50 lines. Read-only. Include the diff or the changed path:line ranges in the brief.",
        Delegation::Thorough => "Use before any non-trivial edit to get a DESIGN (approach, files, steps, risks, checks) and before saying the work is done to get a final check (go / go with changes / stop, blockers with path:line). Read-only. Include the diff or the changed path:line ranges in the brief.",
    }
}

fn is_small_model(model: Option<&str>) -> bool {
    model.is_some_and(|m| m == "haiku" || m.starts_with("claude-haiku"))
}

/// The `--agents` value for a team: the explorer (read-only: search, read, fetch) and the advisor (read-only: no web, no edits). A
/// helper without a model takes the lead's (`inherit`). The effort is the helper's own field, left out when not chosen.
pub fn agents_json(team: &Team) -> String {
    let def = |which: Sub, description: &str, prompt: &str, tools: &[&str]| {
        let set = team.role(which);
        let mut d = serde_json::json!({
            "description": description,
            "prompt": prompt,
            "tools": tools,
            "model": set.model.as_deref().unwrap_or("inherit"),
        });
        if let Some(e) = set.effort {
            d["effort"] = e.as_str().into();
        }
        d
    };
    serde_json::json!({
        "explorer": def(
            Sub::Explorer,
            &explorer_description(team.delegation, is_small_model(team.explorer.model.as_deref())),
            "You explore the project and the docs for the lead. You never edit. Reply in <=300 words: bullet facts with path:line. No file dumps. Say \"not found\" rather than guess.",
            &["Read", "Grep", "Glob", "WebFetch", "WebSearch"],
        ),
        "advisor": def(
            Sub::Advisor,
            advisor_description(team.delegation),
            "You are a senior designer and reviewer for the lead. You never edit. <=250 words. For a check: verdict first (go / go with changes / stop), then blockers as path:line. For a design: approach, files, steps, risks, checks.",
            &["Read", "Grep", "Glob"],
        ),
    })
    .to_string()
}

/// A line for the transcript when the team changes, e.g. `on · lead high · explorer haiku · advisor opus/high · balanced`.
pub fn summary(team: &Team) -> String {
    if !team.on {
        return "off".into();
    }
    let part = |name: &str, set: &RoleSet| format!("{name} {}{}", set.model.as_deref().unwrap_or("lead"), set.effort.map(|e| format!("/{}", e.as_str())).unwrap_or_default());
    let lead = team.lead_effort.map(|e| format!("lead {} · ", e.as_str())).unwrap_or_default();
    format!("on · {lead}{} · {} · {}", part("explorer", &team.explorer), part("advisor", &team.advisor), team.delegation.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_aliases_or_plain_ids() {
        for ok in ["haiku", "opus[1m]", "claude-opus-5-5", "claude-sonnet-4.5_x"] {
            assert!(role_model_ok(ok), "{ok}");
        }
        for bad in ["", "gpt-4", "claude opus", "claude-\"x", "claude-../x", "Opus", "default"] {
            assert!(!role_model_ok(bad), "{bad}");
        }
    }

    #[test]
    fn the_agents_have_the_chosen_models_and_no_way_to_edit() {
        let mut t = Team::default();
        t.advisor = RoleSet { model: Some("claude-opus-5-5".into()), effort: Some(Effort::High) };
        t.explorer.model = None;
        let v: serde_json::Value = serde_json::from_str(&agents_json(&t)).unwrap();
        assert_eq!(v["explorer"]["model"], "inherit");
        assert!(v["explorer"].get("effort").is_none());
        assert_eq!(v["advisor"]["model"], "claude-opus-5-5");
        assert_eq!(v["advisor"]["effort"], "high");
        for who in ["explorer", "advisor"] {
            let tools = v[who]["tools"].as_array().unwrap();
            for banned in ["Edit", "Write", "Bash", "NotebookEdit"] {
                assert!(!tools.iter().any(|t| t == banned), "{who} {banned}");
            }
        }
        assert!(!v["advisor"]["tools"].as_array().unwrap().iter().any(|t| t == "WebFetch"));
    }

    #[test]
    fn an_old_file_without_a_team_reads_as_the_default_and_the_summary_names_it() {
        let t: Team = serde_json::from_str("{}").unwrap();
        assert_eq!(t, Team::default());
        assert!(!t.on);
        let mut t = t;
        t.on = true;
        t.lead_effort = Some(Effort::Max);
        t.advisor.effort = Some(Effort::High);
        assert_eq!(summary(&t), "on · lead max · explorer haiku · advisor opus/high · balanced");
        assert_eq!(Effort::parse("xhigh"), Some(Effort::Xhigh));
        assert_eq!(Effort::parse("none"), None);
    }

    fn agents(t: &Team) -> serde_json::Value {
        serde_json::from_str(&agents_json(t)).unwrap()
    }

    #[test]
    fn a_file_that_never_chose_a_delegation_reads_as_balanced_and_the_choice_round_trips() {
        let t: Team = serde_json::from_str(r#"{"on":true}"#).unwrap();
        assert_eq!(t.delegation, Delegation::Balanced);
        let mut lean = t.clone();
        lean.delegation = Delegation::Lean;
        let back: Team = serde_json::from_str(&serde_json::to_string(&lean).unwrap()).unwrap();
        assert_eq!(back.delegation, Delegation::Lean);
        assert_eq!(Delegation::parse("thorough"), Some(Delegation::Thorough));
        assert_eq!(Delegation::parse("max"), None);
    }

    #[test]
    fn the_three_settings_differ_only_in_what_the_lead_is_told() {
        let mut descriptions = Vec::new();
        let mut base: Option<serde_json::Value> = None;
        for d in Delegation::ALL {
            let mut t = Team::default();
            t.delegation = d;
            let mut v = agents(&t);
            for who in ["explorer", "advisor"] {
                descriptions.push(v[who]["description"].as_str().unwrap().to_owned());
                v[who]["description"] = serde_json::Value::Null;
                let tools = v[who]["tools"].as_array().unwrap();
                assert!(["Edit", "Write", "Bash", "NotebookEdit"].iter().all(|b| !tools.iter().any(|t| t == b)), "{d:?} {who}");
            }
            match &base {
                None => base = Some(v),
                Some(first) => assert_eq!(&v, first, "tools, models, efforts and prompts are the same in every setting"),
            }
        }
        let unique: std::collections::HashSet<_> = descriptions.iter().collect();
        assert_eq!(unique.len(), 6, "{descriptions:?}");
        let lean = agents(&Team { delegation: Delegation::Lean, ..Team::default() });
        assert!(lean["explorer"]["description"].as_str().unwrap().contains("5+ files"));
        assert!(lean["advisor"]["description"].as_str().unwrap().contains("No final check unless the user asks"));
    }

    #[test]
    fn a_stronger_model_is_hinted_only_when_the_explorer_is_a_small_one() {
        let hint = "pass model \"sonnet\"";
        let has = |t: &Team| agents(t)["explorer"]["description"].as_str().unwrap().contains(hint);
        let mut t = Team::default();
        assert!(has(&t), "haiku explorer, balanced");
        t.explorer.model = Some("claude-haiku-5-5".into());
        assert!(has(&t));
        t.explorer.model = Some("opus".into());
        assert!(!has(&t), "a person who chose a big model is not sent to a smaller one");
        t.explorer.model = None;
        assert!(!has(&t), "the lead's own model");
        t.explorer.model = Some("haiku".into());
        t.delegation = Delegation::Lean;
        assert!(!has(&t), "lean never suggests more work");
    }

    #[test]
    fn the_message_line_leaves_the_decision_to_the_descriptions() {
        assert!(GUIDANCE.contains("workbench_team") && !GUIDANCE.contains("final check") && !GUIDANCE.contains("DESIGN"));
        let mut t = Team::default();
        t.on = true;
        t.delegation = Delegation::Thorough;
        assert!(summary(&t).ends_with(" · thorough"));
    }
}
