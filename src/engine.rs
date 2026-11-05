use crate::db::Database;
use crate::embed::Embedder;
use crate::error::Result;
use crate::model::ScoredProject;
use crate::similarity::cosine_similarity;
use std::path::Path;

pub struct SearchEngine {
    db: Database,
    embedder: Embedder,
}

impl SearchEngine {
    pub fn initialize<P: AsRef<Path>>(db_path: P) -> Result<Self> {
        let db = Database::open(db_path)?;
        let embedder = Embedder::new()?;

        Ok(Self { db, embedder })
    }

    pub fn search(&mut self, query: &str, limit: usize) -> Result<Vec<ScoredProject>> {
        let trimmed_query = query.trim();
        if trimmed_query.is_empty() {
            return Ok(Vec::new());
        }

        let query_vector = self.embedder.embed_single(trimmed_query)?;
        let records = self.db.load_active_records()?;
        let lower_query = trimmed_query.to_lowercase();

        let mut scored_results: Vec<ScoredProject> = records
            .into_iter()
            .filter_map(|(project, proj_vector)| {
                if proj_vector.len() != query_vector.len() {
                    return None;
                }

                let mut score = cosine_similarity(&query_vector, &proj_vector);

                // Exact match hybrid heuristics
                if !lower_query.is_empty()
                    && (project.name.to_lowercase().contains(&lower_query)
                        || project.slang.to_lowercase().contains(&lower_query))
                {
                    score += 0.50;
                }

                if score > 0.43 {
                    Some(ScoredProject { project, score })
                } else {
                    None
                }
            })
            .collect();

        // Sort descending by similarity score
        scored_results.sort_unstable_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        if scored_results.len() > limit {
            scored_results.truncate(limit);
        }

        Ok(scored_results)
    }

    pub fn db_mut(&mut self) -> &mut Database {
        &mut self.db
    }

    pub fn embedder_mut(&mut self) -> &mut Embedder {
        &mut self.embedder
    }
}