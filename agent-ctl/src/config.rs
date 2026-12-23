use serde::Deserialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_INDEX_BUDGET_BYTES: usize = 25_600;

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct HarnessConfig {
    pub project: ProjectConfig,
    pub plans: BTreeMap<String, PlanEntryConfig>,
    pub guardrails: GuardrailsConfig,
    pub workflow: Option<WorkflowConfig>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowConfig {
    pub process_definition: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardWorkflowConfig {
    pub definition: String,
}

pub fn parse_workflow_config(raw: &str) -> Result<Option<WorkflowConfig>, String> {
    parse_workflow_section(raw, "workflow")
}

pub fn parse_card_workflow_config(raw: &str) -> Result<Option<CardWorkflowConfig>, String> {
    parse_workflow_section(raw, "card_workflow")
}

fn parse_workflow_section<T>(raw: &str, section: &str) -> Result<Option<T>, String>
where
    T: serde::de::DeserializeOwned,
{
    let document: toml::Value =
        toml::from_str(raw).map_err(|error| format!("invalid TOML configuration: {error}"))?;
    document
        .get(section)
        .cloned()
        .map(|value| {
            value
                .try_into()
                .map_err(|error| format!("invalid [{section}] section: {error}"))
        })
        .transpose()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ProjectConfig {
    pub name: Option<String>,
    pub use_sharded_roadmap: bool,
    pub index_budget_bytes: usize,
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            name: None,
            use_sharded_roadmap: true,
            index_budget_bytes: DEFAULT_INDEX_BUDGET_BYTES,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlanEntryConfig {
    pub index: String,
    pub tasks_dir: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct GuardrailsConfig {
    pub protected_branches: Vec<String>,
    pub include_copilot_coauthor: bool,
    /// Defaults to `true` so configs written before this key keep their behavior.
    pub include_agent_coauthors: bool,
    pub allow_git_remote: bool,
    pub allow_git_remote_env: String,
    pub interactive_approval: bool,
    pub skip_hooks_env: String,
    pub skip_lf_prefixes: Vec<String>,
    pub deny_patterns: Vec<String>,
    pub deny_rules: Vec<DenyRuleConfig>,
    pub approval_required_env: String,
    pub approval_rules: Vec<ApprovalRuleConfig>,
}

impl Default for GuardrailsConfig {
    fn default() -> Self {
        Self {
            protected_branches: vec!["main".to_string(), "master".to_string()],
            include_copilot_coauthor: false,
            include_agent_coauthors: true,
            allow_git_remote: false,
            allow_git_remote_env: "AGENT_ALLOW_GIT_REMOTE".to_string(),
            interactive_approval: false,
            skip_hooks_env: "AGENT_SKIP_HOOKS".to_string(),
            skip_lf_prefixes: Vec::new(),
            deny_patterns: Vec::new(),
            deny_rules: Vec::new(),
            approval_required_env: "AGENT_APPROVED_LIVE_OPERATION".to_string(),
            approval_rules: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct DenyRuleConfig {
    pub pattern: String,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApprovalRuleConfig {
    pub pattern: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct ResolvedPlan {
    pub name: String,
    pub index: PathBuf,
    pub tasks_dir: PathBuf,
}

impl HarnessConfig {
    pub fn load(repo_root: &Path) -> Result<Self, String> {
        let cfg_path = repo_root.join(".github").join("harness.toml");
        if !cfg_path.is_file() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(&cfg_path)
            .map_err(|e| format!("failed to read {}: {e}", cfg_path.display()))?;
        toml::from_str(&raw).map_err(|e| format!("invalid TOML in {}: {e}", cfg_path.display()))
    }

    pub fn project_label(&self, repo_root: &Path) -> String {
        if let Some(name) = &self.project.name {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        repo_root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("repo")
            .to_string()
    }

    pub fn resolved_plans(&self, repo_root: &Path) -> Vec<ResolvedPlan> {
        if !self.project.use_sharded_roadmap {
            return Vec::new();
        }
        if self.plans.is_empty() {
            return vec![ResolvedPlan {
                name: "roadmap".to_string(),
                index: repo_root.join("docs").join("roadmap.md"),
                tasks_dir: repo_root.join("docs").join("tasks"),
            }];
        }
        self.plans
            .iter()
            .map(|(name, cfg)| ResolvedPlan {
                name: name.clone(),
                index: repo_root.join(normalize_rel(&cfg.index)),
                tasks_dir: repo_root.join(normalize_rel(&cfg.tasks_dir)),
            })
            .collect()
    }
}

fn normalize_rel(rel: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in rel.replace('\\', "/").split('/') {
        if !part.is_empty() && part != "." {
            out.push(part);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harness_config_keeps_strict_process_workflow_validation() {
        let config =
            "[workflow]\nprocess_definition = \"docs/workflows/lite.toml\"\nunknown = true\n";
        assert!(toml::from_str::<HarnessConfig>(config).is_err());
    }

    #[test]
    fn harness_config_ignores_card_workflow_for_guardrail_loading() {
        let config =
            "[card_workflow]\ndefinition = \"docs/workflows/cards.toml\"\nunknown = true\n";
        assert!(toml::from_str::<HarnessConfig>(config).is_ok());
    }
}
