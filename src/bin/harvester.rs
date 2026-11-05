use anyhow::Result;
use dotenvy::dotenv;
use std::env;
use std::time::Duration;
use tokio::time::sleep;

#[path = "../config.rs"]
mod config;
#[path = "../crawler.rs"]
mod crawler;
#[path = "../model.rs"]
mod model;
#[path = "../inference.rs"]
mod inference;
#[path = "../embed.rs"]
mod embed;
#[path = "../db.rs"]
mod db;

use config::HarvesterConfig;
use crawler::Crawler;
use db::{CuratedRepoParams, Database};
use embed::Embedder;
use inference::LocalColibriJudge;

const SEED_TARGETS: &[&str] = &[
    "vpn stars:>500 archived:false",
    "dpi bypass stars:>300 archived:false",
    "reverse engineering stars:>800 archived:false",
    "stealth proxy stars:>300 archived:false",
    "osint stars:>400 archived:false",
    "ebpf stars:>400 archived:false",
    "kernel module stars:>300 archived:false",
];

fn distill_context(raw_readme: &str, raw_tree: &[String]) -> (String, Vec<String>) {
    let clean_lines: Vec<String> = raw_readme
        .lines()
        .map(|l| l.trim())
        .filter(|l| {
            !l.is_empty()
                && !l.starts_with("#")
                && !l.starts_with("[!")
                && !l.starts_with("<")
                && !l.starts_with("```")
                && !l.contains("license")
                && !l.contains("badge")
        })
        .map(|l| l.to_string())
        .collect();

    let concise_readme = clean_lines.join(" ").chars().take(800).collect::<String>();

    let filtered_tree: Vec<String> = raw_tree
        .iter()
        .filter(|p| {
            p.ends_with(".rs")
                || p.ends_with(".go")
                || p.ends_with(".c")
                || p.ends_with(".cpp")
                || p.ends_with(".py")
                || p.ends_with("Cargo.toml")
                || p.ends_with("Makefile")
                || p.ends_with("go.mod")
        })
        .take(12)
        .cloned()
        .collect();

    (concise_readme, filtered_tree)
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();

    println!("============================================================");
    println!("     SEARCHGITKILLER // HARVESTER (7B-Q8 100% IN-MEMORY)    ");
    println!("============================================================");

    let config = HarvesterConfig::load_from_file("deepseek_judge_config.toml")?;
    let gh_token = env::var("GITHUB_TOKEN").ok();

    let mut db = Database::open("projects.db")?;
    let crawler = Crawler::new(gh_token.as_deref())?;
    let mut embedder = Embedder::new()?;

    println!("[*] Mounting DeepSeek-R1-Distill-Qwen-7B (Q8_0) Model...");
    let judge = LocalColibriJudge::initialize(config.clone())?;
    println!("[+] 100% In-Memory Neural Auditor Operational (Zero Paging).");

    for query in SEED_TARGETS {
        println!("\n[+] Crawling Targeted Vector: \"{}\"", query);

        let repos = match crawler.search_repositories(query).await {
            Ok(r) => r,
            Err(e) => {
                eprintln!("  [!] Query failed: {}", e);
                continue;
            }
        };

        for repo in repos {
            if db.repository_exists(repo.id)? {
                continue;
            }

            if !crawler.has_published_releases(&repo.full_name).await {
                println!("  [-] DROPPED (NO RELEASES): {}", repo.full_name);
                continue;
            }

            let file_tree = crawler.fetch_file_tree(&repo.full_name, &repo.default_branch).await;
            if file_tree.is_empty() {
                println!("  [-] DROPPED (EMPTY TREE): {}", repo.full_name);
                continue;
            }

            let readme = match crawler.fetch_readme(&repo.full_name, &repo.default_branch).await {
                Some(r) => r,
                None => {
                    println!("  [-] DROPPED (INSUFFICIENT README): {}", repo.full_name);
                    continue;
                }
            };

            let (distilled_readme, distilled_tree) = distill_context(&readme, &file_tree);

            println!("  [+] AUDITING (IN-MEMORY): {} (★ {})", repo.full_name, repo.stargazers_count);

            let evaluation = match judge.evaluate_repository(&repo.full_name, &distilled_tree, &distilled_readme) {
                Ok(ev) => ev,
                Err(e) => {
                    eprintln!("     [!] Evaluation error on {}: {}", repo.full_name, e);
                    continue;
                }
            };

            if evaluation.is_garbage || evaluation.trust_score < config.limits.min_trust_score {
                println!(
                    "     [-] REJECTED: Trust {}/100 (Threshold: {}) | Verdict: {}",
                    evaluation.trust_score, config.limits.min_trust_score, evaluation.verdict
                );
                continue;
            }

            let corpus = format!(
                "{}. {}. {}. Tags: {} {}. Slang: {}. Category: {}.",
                evaluation.name,
                evaluation.desc_ru,
                evaluation.desc_en,
                evaluation.tags_ru,
                evaluation.tags_en,
                evaluation.slang,
                evaluation.category
            );

            let vector = match embedder.embed_record(&corpus) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("     [!] Vectorization failed: {}", e);
                    continue;
                }
            };

            let repo_params = CuratedRepoParams {
                github_id: repo.id,
                full_name: &repo.full_name,
                owner: &repo.owner.login,
                html_url: &repo.html_url,
                stars: repo.stargazers_count,
                forks: repo.forks_count,
                open_issues: repo.open_issues_count,
                default_branch: &repo.default_branch,
                license: repo.license.as_ref().map(|l| l.spdx_id.as_str()),
                created_at: &repo.created_at,
                pushed_at: &repo.pushed_at,
            };

            let row_id = db.insert_curated_project(&repo_params, &evaluation, &vector)?;
            println!(
                "     [✓] COMMITTED TO QUARANTINE [ID: {}]: {} | Score: {} | Category: {}",
                row_id, evaluation.name, evaluation.trust_score, evaluation.category
            );

            sleep(Duration::from_millis(300)).await;
        }
    }

    Ok(())
}