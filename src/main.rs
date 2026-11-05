mod db;
mod embed;
mod error;
mod model;
mod similarity;
mod engine;

use engine::SearchEngine;
use error::Result;
use std::io::{self, Write};

fn main() -> Result<()> {
    dotenvy::dotenv().ok();

    println!("Initializing SearchGitKiller Native Engine...");
    let mut engine = SearchEngine::initialize("./projects.db")?;
    println!("Engine online. Direct native SIMD and ONNX runtime active.");

    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut input_buffer = String::new();



    loop {
        print!("\nsgk-query> ");
        stdout.flush()?;
        input_buffer.clear();

        if stdin.read_line(&mut input_buffer)? == 0 {
            break;
        }

        let query = input_buffer.trim();
        if query.eq_ignore_ascii_case("exit") || query.eq_ignore_ascii_case("quit") {
            break;
        }

        let start = std::time::Instant::now();
        match engine.search(query, 5) {
            Ok(results) => {
                let duration = start.elapsed();
                println!("Results for \"{}\" (in {:.2?}):", query, duration);
                if results.is_empty() {
                    println!("  [No matches exceeding threshold 0.43]");
                }
                for (idx, item) in results.iter().enumerate() {
                    println!(
                        "  {}. [{:.4}] {} ({}) - {}",
                        idx + 1,
                        item.score,
                        item.project.name,
                        item.project.category,
                        item.project.link
                    );
                    println!("     {}", item.project.description);
                }
            }
            Err(e) => eprintln!("Execution error: {}", e),
        }
    }

    Ok(())
}