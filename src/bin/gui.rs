#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use anyhow::Result;
use dotenvy::dotenv;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::State;

#[path = "../config.rs"]
mod config;
#[path = "../inference.rs"]
mod inference;
#[path = "../model.rs"]
mod model;
#[path = "../similarity.rs"]
mod similarity;
#[path = "../embed.rs"]
mod embed;
#[path = "../db.rs"]
mod db;

use db::Database;
use embed::Embedder;
use model::Project;
use similarity::cosine_similarity;

struct AppState {
    db: Mutex<Database>,
    embedder: Mutex<Embedder>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResultDTO {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub desc_en: String,
    pub tags: String,
    pub tags_en: String,
    pub category: String,
    pub link: String,
    pub score: f32,
}

#[tauri::command]
fn search(query: String, state: State<'_, AppState>) -> Result<Vec<SearchResultDTO>, String> {
    let q = query.trim();
    let mut embedder = state.embedder.lock().map_err(|e| e.to_string())?;
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let records = db.load_active_records().map_err(|e| e.to_string())?;

    if q.is_empty() {
        return Ok(records
            .into_iter()
            .map(|(p, _)| SearchResultDTO {
                id: p.id,
                name: p.name,
                description: p.description,
                desc_en: p.desc_en,
                tags: p.tags,
                tags_en: p.tags_en,
                category: p.category,
                link: p.link,
                score: 1.0,
            })
            .collect());
    }

    let q_vec = embedder.embed_record(q).map_err(|e| e.to_string())?;
    let q_lower = q.to_lowercase();
    let mut results = Vec::new();

    for (p, vec) in records {
        let mut score = cosine_similarity(&q_vec, &vec);
        if p.name.to_lowercase().contains(&q_lower) || p.slang.to_lowercase().contains(&q_lower) {
            score += 0.40;
        }

        if score >= 0.42 {
            results.push(SearchResultDTO {
                id: p.id,
                name: p.name,
                description: p.description,
                desc_en: p.desc_en,
                tags: p.tags,
                tags_en: p.tags_en,
                category: p.category,
                link: p.link,
                score,
            });
        }
    }

    results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    Ok(results)
}

#[tauri::command]
async fn fetch_github_api(path: String) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .user_agent("SearchGitKiller-Desktop")
        .build()
        .map_err(|e| e.to_string())?;

    let url = format!("https://api.github.com/{}", path);
    let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
    let text = resp.text().await.map_err(|e| e.to_string())?;
    Ok(text)
}

#[tauri::command]
fn get_quarantine_records(state: State<'_, AppState>) -> Result<Vec<Project>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.get_quarantine_records().map_err(|e| e.to_string())
}

#[tauri::command]
fn approve_project(
    id: i64,
    name: String,
    description: String,
    tags: String,
    category: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let corpus = format!("{}. {}. Tags: {}. Category: {}.", name, description, tags, category);
    let mut embedder = state.embedder.lock().map_err(|e| e.to_string())?;
    let vector = embedder.embed_record(&corpus).map_err(|e| e.to_string())?;

    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.approve_project(id, &name, &description, &tags, &category, Some(&vector))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn reject_project(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.reject_project(id).map_err(|e| e.to_string())
}

fn main() {
    dotenv().ok();
    let db = Database::open("projects.db").expect("Failed to open SQLite database");
    let embedder = Embedder::new().expect("Failed to initialize FastEmbed ONNX engine");

    let state = AppState {
        db: Mutex::new(db),
        embedder: Mutex::new(embedder),
    };

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            search,
            fetch_github_api,
            get_quarantine_records,
            approve_project,
            reject_project
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}