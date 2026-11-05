use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub desc_en: String,
    pub tags: String,
    pub tags_en: String,
    pub category: String,
    pub link: String,
    pub slang: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoredProject {
    #[serde(flatten)]
    pub project: Project,
    pub score: f32,
}