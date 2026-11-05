use anyhow::{Context, Result};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
pub struct LocalModelConfig {
    pub model_path: PathBuf,
    pub max_cached_experts: usize,
    pub temperature: f32,
    pub top_p: f32,
    pub max_new_tokens: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LimitsConfig {
    pub max_readme_chars: usize,
    pub max_tree_entries: usize,
    pub min_trust_score: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PromptsConfig {
    pub system: String,
    pub user_template: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HarvesterConfig {
    pub model: LocalModelConfig,
    pub limits: LimitsConfig,
    pub prompts: PromptsConfig,
}

impl HarvesterConfig {
    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let content = fs::read_to_string(path.as_ref())
            .with_context(|| format!("Failed to read local configuration from {:?}", path.as_ref()))?;
        let config: HarvesterConfig = toml::from_str(&content)
            .with_context(|| "Failed to parse TOML configuration")?;
        Ok(config)
    }

    pub fn render_user_prompt(
        &self,
        repo_name: &str,
        manifest_tree: &str,
        readme_content: &str,
    ) -> String {
        self.prompts
            .user_template
            .replace("{repo_name}", repo_name)
            .replace("{manifest_tree}", manifest_tree)
            .replace("{readme_content}", readme_content)
    }
}