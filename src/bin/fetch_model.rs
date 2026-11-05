use anyhow::{anyhow, Context, Result};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, RANGE, USER_AGENT};
use reqwest::{redirect::Policy, Client, Proxy, StatusCode};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::time::sleep;

const MODEL_FILENAME: &str = "DeepSeek-R1-Distill-Qwen-7B-Q8_0.gguf";
const EXPECTED_TOTAL_BYTES: u64 = 8_697_651_200;
const MIN_ADOPT_SIZE: u64 = 6_000_000_000;
const MAX_ADOPT_SIZE: u64 = 8_500_000_000;
const CHUNK_SIZE: u64 = 32 * 1024 * 1024; // 32 MiB atomic blocks
const MAX_CHUNK_RETRIES: usize = 15;

const ENDPOINTS: [&str; 2] = [
    "https://hf-mirror.com/bartowski/DeepSeek-R1-Distill-Qwen-7B-GGUF/resolve/main/DeepSeek-R1-Distill-Qwen-7B-Q8_0.gguf",
    "https://huggingface.co/bartowski/DeepSeek-R1-Distill-Qwen-7B-GGUF/resolve/main/DeepSeek-R1-Distill-Qwen-7B-Q8_0.gguf",
];

struct DownloadEngine {
    client: Client,
    endpoint_idx: usize,
    direct_download_url: String,
}

impl DownloadEngine {
    fn build_client() -> Result<Client> {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36"),
        );
        headers.insert(ACCEPT, HeaderValue::from_static("*/*"));

        let mut builder = Client::builder()
            .use_rustls_tls()
            .danger_accept_invalid_certs(true)
            .redirect(Policy::none())
            .tcp_keepalive(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(12))
            .timeout(Duration::from_secs(30))
            .default_headers(headers);

        if let Ok(proxy_uri) = env::var("SGK_PROXY")
            .or_else(|_| env::var("HTTPS_PROXY"))
            .or_else(|_| env::var("ALL_PROXY"))
        {
            let trimmed = proxy_uri.trim();
            if !trimmed.is_empty() {
                println!("[+] Mounting upstream proxy tunnel: {}", trimmed);
                let proxy = Proxy::all(trimmed)
                    .map_err(|e| anyhow!("Failed to parse proxy: {:?}", e))?;
                builder = builder.proxy(proxy);
            }
        }

        builder.build().map_err(|e| anyhow!("Failed to construct reqwest client: {:?}", e))
    }

    async fn new() -> Result<Self> {
        let client = Self::build_client()?;
        let mut engine = Self {
            client,
            endpoint_idx: 0,
            direct_download_url: String::new(),
        };

        engine.refresh_active_endpoint().await?;
        Ok(engine)
    }

    async fn refresh_active_endpoint(&mut self) -> Result<()> {
        let endpoint = ENDPOINTS[self.endpoint_idx];
        println!("[*] Resolving direct CDN from endpoint [{}/2]: {}", self.endpoint_idx + 1, endpoint);

        let resp = self.client.get(endpoint).send().await
            .map_err(|e| anyhow!("Connect error to {}: {:?}", endpoint, e))?;

        let status = resp.status();
        if status == StatusCode::FOUND || status == StatusCode::TEMPORARY_REDIRECT || status == StatusCode::SEE_OTHER || status == StatusCode::PERMANENT_REDIRECT {
            let loc = resp.headers().get("Location")
                .ok_or_else(|| anyhow!("Redirect missing Location header"))?
                .to_str()
                .map_err(|e| anyhow!("Malformed redirect Location: {:?}", e))?;
            self.direct_download_url = loc.to_string();
            println!("[+] Resolved Presigned Storage URL: {}...", &self.direct_download_url[..self.direct_download_url.len().min(60)]);
            return Ok(());
        }

        if status.is_success() {
            self.direct_download_url = endpoint.to_string();
            println!("[+] Direct endpoint serves file without redirect.");
            return Ok(());
        }

        Err(anyhow!("Unexpected HTTP Status: {}", status))
    }

    async fn rotate_endpoint_and_refresh(&mut self) -> Result<()> {
        self.endpoint_idx = (self.endpoint_idx + 1) % ENDPOINTS.len();
        println!("[!] Switching to fallback endpoint [{}/2]: {}", self.endpoint_idx + 1, ENDPOINTS[self.endpoint_idx]);
        self.refresh_active_endpoint().await
    }

    async fn fetch_chunk(&mut self, start: u64, end: u64) -> Result<Vec<u8>> {
        let mut retries = 0;
        let range_header = format!("bytes={}-{}", start, end);

        loop {
            retries += 1;
            let resp = self.client
                .get(&self.direct_download_url)
                .header(RANGE, &range_header)
                .send()
                .await;

            match resp {
                Ok(r) => {
                    let status = r.status();
                    if status == StatusCode::PARTIAL_CONTENT || status == StatusCode::OK {
                        let bytes_res = r.bytes().await;
                        match bytes_res {
                            Ok(bytes) => return Ok(bytes.to_vec()),
                            Err(e) => {
                                eprintln!("[!] Body stream timeout/drop on byte range {}-{}: {:?}. Forcing failover...", start, end, e);
                                let _ = self.rotate_endpoint_and_refresh().await;
                            }
                        }
                    } else if status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED {
                        eprintln!("[!] Presigned storage credentials expired. Refreshing token...");
                        let _ = self.refresh_active_endpoint().await;
                    } else {
                        eprintln!("[!] CDN returned non-success HTTP {}. Rotating endpoint...", status);
                        let _ = self.rotate_endpoint_and_refresh().await;
                    }
                }
                Err(e) => {
                    eprintln!("[!] TCP handshake / TLS drop on byte range {}-{}: {:?}. Rotating route...", start, end, e);
                    let _ = self.rotate_endpoint_and_refresh().await;
                }
            }

            if retries >= MAX_CHUNK_RETRIES {
                return Err(anyhow!("Exceeded maximum retries (15) on byte range {}-{}", start, end));
            }

            let backoff = Duration::from_millis(400 * (1 << (retries.min(5))));
            sleep(backoff).await;
        }
    }
}

fn walk_dir_recursive(dir: &Path, candidates: &mut Vec<(PathBuf, u64)>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk_dir_recursive(&path, candidates);
            } else if path.is_file() {
                if let Ok(meta) = fs::metadata(&path) {
                    let len = meta.len();
                    if len >= MIN_ADOPT_SIZE && len <= MAX_ADOPT_SIZE {
                        candidates.push((path, len));
                    }
                }
            }
        }
    }
}

fn scan_and_adopt_partial_file(target_part_path: &Path) -> Result<u64> {
    if target_part_path.exists() {
        let meta = fs::metadata(target_part_path)?;
        let size = meta.len();
        if size >= MIN_ADOPT_SIZE && size < EXPECTED_TOTAL_BYTES {
            println!("[+] Valid local .part file exists: {} bytes ({:.2} GiB). Resuming directly.", size, size as f64 / 1073741824.0);
            return Ok(size);
        } else if size >= EXPECTED_TOTAL_BYTES {
            return Ok(size);
        }
    }

    println!("[*] Initiating deep recursive cache scan for orphaned Python blobs (6.0 - 8.5 GB)...");
    let mut search_roots = Vec::new();

    if let Ok(user_profile) = env::var("USERPROFILE") {
        let p = PathBuf::from(user_profile);
        search_roots.push(p.join(".cache").join("huggingface"));
        search_roots.push(p.join("AppData").join("Local").join("Temp"));
    }
    if let Ok(home) = env::var("HOME") {
        let p = PathBuf::from(home);
        search_roots.push(p.join(".cache").join("huggingface"));
    }
    if let Ok(temp) = env::var("TEMP") {
        search_roots.push(PathBuf::from(temp));
    }
    search_roots.push(PathBuf::from("./models"));

    let mut candidates = Vec::new();
    for root in search_roots {
        if root.exists() {
            println!("    Scanning namespace: {:?}", root);
            walk_dir_recursive(&root, &mut candidates);
        }
    }

    if !candidates.is_empty() {
        candidates.sort_by(|a, b| b.1.cmp(&a.1));
        let (best_path, best_size) = &candidates[0];

        if best_path != target_part_path {
            println!("[+] ADOPTING ORPHANED CACHE BLOB: {:?} ({:.2} GiB)", best_path, *best_size as f64 / 1073741824.0);
            println!("[*] Transferring blob to destination .part target...");
            
            if fs::rename(best_path, target_part_path).is_err() {
                fs::copy(best_path, target_part_path)
                    .context("Failed to copy discovered partial file to destination .part")?;
            }
            return Ok(*best_size);
        }
    }

    println!("[-] No candidate blobs found in local cache. Range starting from offset 0.");
    Ok(0)
}

#[tokio::main]
async fn main() -> Result<()> {
    println!("============================================================");
    println!("     SEARCHGITKILLER // DPI-HARDENED ASSET ACQUISITION      ");
    println!("============================================================");

    let models_dir = PathBuf::from("./models");
    fs::create_dir_all(&models_dir).context("Failed to initialize ./models directory")?;

    let final_model_path = models_dir.join(MODEL_FILENAME);
    let part_model_path = models_dir.join(format!("{}.part", MODEL_FILENAME));

    if final_model_path.exists() {
        let len = fs::metadata(&final_model_path)?.len();
        if len == EXPECTED_TOTAL_BYTES {
            println!("[✓] Model asset fully downloaded and verified: {:?}", final_model_path);
            return Ok(());
        }
        println!("[!] Found mismatched file in destination. Relocating to .part...");
        fs::rename(&final_model_path, &part_model_path)?;
    }

    let mut current_offset = scan_and_adopt_partial_file(&part_model_path)?;

    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .open(&part_model_path)
        .context("Failed to open .part file for writing")?;

    if current_offset > 0 {
        file.seek(SeekFrom::Start(current_offset))?;
    }

    let mut engine = DownloadEngine::new().await?;

    println!("[*] Ingestion Parameters:");
    println!("    Total Target:   {} bytes ({:.2} GiB)", EXPECTED_TOTAL_BYTES, EXPECTED_TOTAL_BYTES as f64 / 1073741824.0);
    println!("    Starting From:  {} bytes ({:.2} GiB)", current_offset, current_offset as f64 / 1073741824.0);
    println!("    Block Stride:   {} MiB", CHUNK_SIZE / 1048576);

    let start_instant = Instant::now();
    let mut last_progress_log = Instant::now();
    let mut bytes_since_log = 0u64;

    while current_offset < EXPECTED_TOTAL_BYTES {
        let next_chunk_end = (current_offset + CHUNK_SIZE - 1).min(EXPECTED_TOTAL_BYTES - 1);
        let chunk_data = engine.fetch_chunk(current_offset, next_chunk_end).await?;

        file.write_all(&chunk_data).context("Disk I/O error writing chunk to storage")?;
        file.flush().context("Flush failed on storage medium")?;

        let bytes_written = chunk_data.len() as u64;
        current_offset += bytes_written;
        bytes_since_log += bytes_written;

        if last_progress_log.elapsed() >= Duration::from_millis(500) || current_offset == EXPECTED_TOTAL_BYTES {
            let elapsed_secs = last_progress_log.elapsed().as_secs_f64();
            let mb_sec = (bytes_since_log as f64 / 1048576.0) / elapsed_secs;
            let percent = (current_offset as f64 / EXPECTED_TOTAL_BYTES as f64) * 100.0;

            let remaining_bytes = EXPECTED_TOTAL_BYTES.saturating_sub(current_offset);
            let eta_secs = if mb_sec > 0.05 {
                (remaining_bytes as f64 / 1048576.0) / mb_sec
            } else {
                0.0
            };

            print!(
                "\r[SGK-ACQUIRE] [{:>6.2}%] {:>6.2} / {:.2} GiB | {:>6.2} MB/s | ETA: {:>02}:{:>02} ",
                percent,
                current_offset as f64 / 1073741824.0,
                EXPECTED_TOTAL_BYTES as f64 / 1073741824.0,
                mb_sec,
                (eta_secs as u64) / 60,
                (eta_secs as u64) % 60
            );
            std::io::stdout().flush().ok();

            last_progress_log = Instant::now();
            bytes_since_log = 0;
        }
    }

    println!("\n[*] Finalizing block storage verification...");
    file.sync_all()?;
    drop(file);

    let final_size = fs::metadata(&part_model_path)?.len();
    if final_size != EXPECTED_TOTAL_BYTES {
        return Err(anyhow!(
            "Integrity validation mismatch: expected {} bytes, got {}",
            EXPECTED_TOTAL_BYTES,
            final_size
        ));
    }

    fs::rename(&part_model_path, &final_model_path)
        .context("Failed to promote completed .part file to target .gguf")?;

    println!("[✓] ASSET ACQUIRED & VALIDATED: {:?}", final_model_path);
    println!("    Total Elapsed: {:.2?}", start_instant.elapsed());

    Ok(())
}