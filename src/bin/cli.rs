use anyhow::Result;
use dotenvy::dotenv;
use std::io::{self, Write};
use std::time::Instant;

#[path = "../db.rs"]
mod db;
#[path = "../embed.rs"]
mod embed;
#[path = "../similarity.rs"]
mod similarity;

use db::Database;
use embed::Embedder;
use similarity::cosine_similarity;

fn main() -> Result<()> {
    dotenv().ok();
    println!("============================================================");
    println!("     SEARCHGITKILLER // NATIVE CLI TERMINAL v5.0            ");
    println!("============================================================");

    let db = Database::open("projects.db")?;
    let mut embedder = Embedder::new()?;
    let active_records = db.load_active_records()?;
    println!("[+] Indexed records loaded into RAM: {}", active_records.len());

    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut buffer = String::new();

    loop {
        print!("\nsgk-search> ");
        stdout.flush()?;
        buffer.clear();
        if stdin.read_line(&mut buffer)? == 0 {
            break;
        }

        let query = buffer.trim();
        if query.is_empty() {
            continue;
        }
        if query.eq_ignore_ascii_case("exit") || query.eq_ignore_ascii_case("quit") {
            break;
        }

        let start = Instant::now();
        let query_vec = embedder.embed_record(query)?;
        let query_lower = query.to_lowercase();

        let mut scored = Vec::new();
        for (proj, vec) in &active_records {
            let mut score = cosine_similarity(&query_vec, vec);
            if proj.name.to_lowercase().contains(&query_lower) || proj.slang.to_lowercase().contains(&query_lower) {
                score += 0.40;
            }
            if score >= 0.45 {
                scored.push((proj, score));
            }
        }

        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
        let elapsed = start.elapsed();

        println!("Found {} results in {:.2?}:", scored.len(), elapsed);
        for (i, (p, score)) in scored.iter().take(10).enumerate() {
            println!(
                " {:2}. [{:.3}] {} (★) [{}]",
                i + 1, score, p.name, p.category
            );
            println!("     URL:  {}", p.link);
            println!("     DESC: {}", p.description);
        }
    }

    Ok(())
}