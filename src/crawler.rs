use anyhow::{anyhow, Result};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION};
use reqwest::{Client, Proxy};
use serde::Deserialize;
use std::env;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::time::sleep;

#[derive(Debug, Deserialize, Clone)]
pub struct GithubOwner {
    pub login: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct GithubLicense {
    pub spdx_id: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct GithubRepoItem {
    pub id: i64,
    pub name: String,
    pub full_name: String,
    pub owner: GithubOwner,
    pub html_url: String,
    pub description: Option<String>,
    pub stargazers_count: i64,
    pub forks_count: i64,
    pub open_issues_count: i64,
    pub default_branch: String,
    pub license: Option<GithubLicense>,
    pub created_at: String,
    pub pushed_at: String,
}

#[derive(Debug, Deserialize)]
struct GithubSearchResponse {
    pub items: Vec<GithubRepoItem>,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseItem {
    pub id: i64,
    pub tag_name: String,
    pub draft: bool,
    pub prerelease: bool,
}

#[derive(Debug, Deserialize)]
struct GithubTreeItem {
    pub path: String,
    #[serde(rename = "type")]
    pub item_type: String,
}

#[derive(Debug, Deserialize)]
struct GithubTreeResponse {
    pub tree: Vec<GithubTreeItem>,
}

pub struct Crawler {
    client: Client,
    api_base: String,
}

impl Crawler {
    pub fn new(token: Option<&str>) -> Result<Self> {
        let mut headers = HeaderMap::new();
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.github.v3+json"),
        );

        if let Some(t) = token {
            let clean_token = t.trim();
            if !clean_token.is_empty() {
                let auth_val = if clean_token.to_lowercase().starts_with("bearer ") {
                    clean_token.to_string()
                } else {
                    format!("Bearer {}", clean_token)
                };
                headers.insert(
                    AUTHORIZATION,
                    HeaderValue::from_str(&auth_val)
                        .map_err(|e| anyhow!("Invalid authorization token format: {:?}", e))?,
                );
            }
        }

        // ====================================================================
        // TIER 1: ZERO-TRUST DNS BYPASS (NEUTRALIZE 87.228.47.198 POISONING)
        // ====================================================================
        // Direct routing to authentic Microsoft/GitHub Anycast edge networks.
        let genuine_api_github_addrs = [
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(140, 82, 121, 6)), 443),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(140, 82, 114, 6)), 443),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(140, 82, 113, 6)), 443),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(140, 82, 112, 6)), 443),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(20, 201, 28, 151)), 443),
        ];

        let genuine_raw_github_addrs = [
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(185, 199, 108, 133)), 443),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(185, 199, 109, 133)), 443),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(185, 199, 110, 133)), 443),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(185, 199, 111, 133)), 443),
        ];

        let mut builder = Client::builder()
            .user_agent("SearchGitKiller-Harvester/5.0")
            .use_rustls_tls()
            .danger_accept_invalid_certs(true)
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(10))
            .default_headers(headers)
            .resolve_to_addrs("api.github.com", &genuine_api_github_addrs)
            .resolve_to_addrs("raw.githubusercontent.com", &genuine_raw_github_addrs);

        // ====================================================================
        // TIER 2: OPTIONAL PROXY ROUTING (SOCKS5 / HTTP / HTTPS)
        // ====================================================================
        // Bypasses ISP-level SNI RST injection via local proxies if present.
        if let Ok(proxy_uri) = env::var("SGK_PROXY")
            .or_else(|_| env::var("HTTPS_PROXY"))
            .or_else(|_| env::var("ALL_PROXY"))
        {
            let trimmed = proxy_uri.trim();
            if !trimmed.is_empty() {
                println!("[+] Attaching upstream proxy tunnel: {}", trimmed);
                let proxy = Proxy::all(trimmed)
                    .map_err(|e| anyhow!("Failed to parse proxy URL '{}': {:?}", trimmed, e))?;
                builder = builder.proxy(proxy);
            }
        }

        let client = builder.build().map_err(|e| {
            eprintln!("[!] Failed to assemble reqwest client: {:?}", e);
            anyhow!("Client initialization error: {:?}", e)
        })?;

        // Support custom mirrors/workers if direct IPs are completely dropped
        let api_base = env::var("GITHUB_API_BASE_URL")
            .unwrap_or_else(|_| "https://api.github.com".to_string())
            .trim_end_matches('/')
            .to_string();

        Ok(Self { client, api_base })
    }

    pub async fn search_repositories(&self, query: &str) -> Result<Vec<GithubRepoItem>> {
        let url = format!(
            "{}/search/repositories?q={}&sort=stars&order=desc&per_page=50",
            self.api_base,
            urlencoding::encode(query)
        );

        let mut retries = 0;
        loop {
            let resp = match self.client.get(&url).send().await {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("Full network error querying '{}': {:?}", url, e);
                    retries += 1;
                    if retries > 3 {
                        return Err(anyhow!("Request transmission failed for '{}': {:?}", url, e));
                    }
                    sleep(Duration::from_secs(3)).await;
                    continue;
                }
            };

            let status = resp.status();
            if status == 403 || status == 429 {
                retries += 1;
                if retries > 5 {
                    return Err(anyhow!("GitHub API rate limit exhausted. HTTP {}", status));
                }
                eprintln!("[!] Rate limited by GitHub (HTTP {}). Backoff delay 60s...", status);
                sleep(Duration::from_secs(60)).await;
                continue;
            }

            if !status.is_success() {
                let err_body = resp.text().await.unwrap_or_default();
                eprintln!("Non-success status HTTP {}: {}", status, err_body);
                return Err(anyhow!("GitHub API query failed: HTTP {} - Body: {}", status, err_body));
            }

            match resp.json::<GithubSearchResponse>().await {
                Ok(data) => return Ok(data.items),
                Err(e) => {
                    eprintln!("JSON decode error: {:?}", e);
                    return Err(anyhow!("Failed to parse search response JSON: {:?}", e));
                }
            }
        }
    }

    pub async fn has_published_releases(&self, full_name: &str) -> bool {
        let url = format!(
            "{}/repos/{}/releases?per_page=1",
            self.api_base, full_name
        );

        match self.client.get(&url).send().await {
            Ok(resp) => {
                if !resp.status().is_success() {
                    return false;
                }
                match resp.json::<Vec<GithubReleaseItem>>().await {
                    Ok(releases) => !releases.is_empty(),
                    Err(e) => {
                        eprintln!("Failed to parse release payload for {}: {:?}", full_name, e);
                        false
                    }
                }
            }
            Err(e) => {
                eprintln!("Network error querying releases for {}: {:?}", full_name, e);
                false
            }
        }
    }

    pub async fn fetch_readme(&self, full_name: &str, default_branch: &str) -> Option<String> {
        let variants = ["README.md", "readme.md", "README.rst", "README"];
        for file in variants {
            let url = format!(
                "https://raw.githubusercontent.com/{}/{}/{}",
                full_name, default_branch, file
            );
            match self.client.get(&url).send().await {
                Ok(resp) => {
                    if resp.status().is_success() {
                        if let Ok(text) = resp.text().await {
                            if text.trim().len() >= 100 {
                                return Some(text);
                            }
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Network error fetching README from '{}': {:?}", url, e);
                }
            }
        }
        None
    }

    pub async fn fetch_file_tree(&self, full_name: &str, default_branch: &str) -> Vec<String> {
        let url = format!(
            "{}/repos/{}/git/trees/{}?recursive=1",
            self.api_base, full_name, default_branch
        );

        match self.client.get(&url).send().await {
            Ok(resp) => {
                if resp.status().is_success() {
                    match resp.json::<GithubTreeResponse>().await {
                        Ok(data) => {
                            return data
                                .tree
                                .into_iter()
                                .filter(|i| i.item_type == "blob")
                                .map(|i| i.path)
                                .collect();
                        }
                        Err(e) => {
                            eprintln!("Failed to parse file tree for {}: {:?}", full_name, e);
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("Network error querying tree for '{}': {:?}", url, e);
            }
        }
        Vec::new()
    }
}