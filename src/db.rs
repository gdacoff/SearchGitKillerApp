use crate::inference::EvaluatedMetadata;
use crate::model::Project;
use anyhow::Result;
use rusqlite::{params, Connection, OpenFlags};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct CuratedRepoParams<'a> {
    pub github_id: i64,
    pub full_name: &'a str,
    pub owner: &'a str,
    pub html_url: &'a str,
    pub stars: i64,
    pub forks: i64,
    pub open_issues: i64,
    pub default_branch: &'a str,
    pub license: Option<&'a str>,
    pub created_at: &'a str,
    pub pushed_at: &'a str,
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;

        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA mmap_size = 536870912;
            PRAGMA temp_store = MEMORY;

            CREATE TABLE IF NOT EXISTS projects (
                id                  INTEGER PRIMARY KEY AUTOINCREMENT,
                github_id           INTEGER UNIQUE,
                full_name           TEXT UNIQUE,
                name                TEXT NOT NULL,
                owner               TEXT DEFAULT '',
                html_url            TEXT DEFAULT '',
                description         TEXT NOT NULL,
                desc_en             TEXT DEFAULT '',
                tags                TEXT NOT NULL,
                tags_en             TEXT DEFAULT '',
                category            TEXT NOT NULL,
                slang               TEXT DEFAULT '',
                stars               INTEGER DEFAULT 0,
                forks               INTEGER DEFAULT 0,
                open_issues         INTEGER DEFAULT 0,
                license             TEXT,
                default_branch      TEXT DEFAULT 'main',
                trust_score         INTEGER DEFAULT 0,
                ai_verdict          TEXT DEFAULT '',
                tech_stack          TEXT DEFAULT '[]',
                vector              BLOB,
                created_at_github   TEXT DEFAULT '',
                pushed_at_github    TEXT DEFAULT '',
                harvested_at        DATETIME DEFAULT CURRENT_TIMESTAMP,
                status              TEXT DEFAULT 'quarantine'
            );

            CREATE INDEX IF NOT EXISTS idx_projects_status ON projects(status);
            CREATE INDEX IF NOT EXISTS idx_projects_github_id ON projects(github_id);
            "#,
        )?;

        Ok(Self { conn })
    }

    pub fn repository_exists(&self, github_id: i64) -> Result<bool> {
        let mut stmt = self
            .conn
            .prepare("SELECT 1 FROM projects WHERE github_id = ?1 LIMIT 1")?;
        Ok(stmt.exists(params![github_id])?)
    }

    /// Ingests candidate codebase into the quarantine queue with status = 'quarantine'
    pub fn insert_curated_project(
        &mut self,
        repo: &CuratedRepoParams<'_>,
        meta: &EvaluatedMetadata,
        vector: &[f32],
    ) -> Result<i64> {
        let raw_vector: &[u8] = bytemuck::cast_slice(vector);
        let tech_stack_json = serde_json::to_string(&meta.tech_stack)?;

        self.conn.execute(
            r#"
            INSERT INTO projects (
                github_id, full_name, name, owner, html_url,
                description, desc_en, tags, tags_en, category,
                slang, stars, forks, open_issues, license,
                default_branch, trust_score, ai_verdict, tech_stack,
                vector, created_at_github, pushed_at_github, status
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5,
                ?6, ?7, ?8, ?9, ?10,
                ?11, ?12, ?13, ?14, ?15,
                ?16, ?17, ?18, ?19, ?20,
                ?21, ?22, 'quarantine'
            )
            ON CONFLICT(github_id) DO UPDATE SET
                name = excluded.name,
                description = excluded.description,
                desc_en = excluded.desc_en,
                tags = excluded.tags,
                tags_en = excluded.tags_en,
                category = excluded.category,
                slang = excluded.slang,
                stars = excluded.stars,
                forks = excluded.forks,
                open_issues = excluded.open_issues,
                trust_score = excluded.trust_score,
                ai_verdict = excluded.ai_verdict,
                tech_stack = excluded.tech_stack,
                vector = excluded.vector,
                status = 'quarantine'
            "#,
            params![
                repo.github_id,
                repo.full_name,
                meta.name,
                repo.owner,
                repo.html_url,
                meta.desc_ru,
                meta.desc_en,
                meta.tags_ru,
                meta.tags_en,
                meta.category,
                meta.slang,
                repo.stars,
                repo.forks,
                repo.open_issues,
                repo.license,
                repo.default_branch,
                meta.trust_score,
                meta.verdict,
                tech_stack_json,
                raw_vector,
                repo.created_at,
                repo.pushed_at,
            ],
        )?;

        Ok(self.conn.last_insert_rowid())
    }

    /// Fetches all records currently held in quarantine
    pub fn get_quarantine_records(&self) -> Result<Vec<Project>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT
                id,
                name,
                description,
                COALESCE(desc_en, '') AS desc_en,
                tags,
                COALESCE(tags_en, '') AS tags_en,
                category,
                COALESCE(html_url, '') AS link,
                COALESCE(slang, '') AS slang
            FROM projects
            WHERE status = 'quarantine'
            ORDER BY id DESC
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            Ok(Project {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                desc_en: row.get(3)?,
                tags: row.get(4)?,
                tags_en: row.get(5)?,
                category: row.get(6)?,
                link: row.get(7)?,
                slang: row.get(8)?,
            })
        })?;

        let mut results = Vec::new();
        for r in rows {
            results.push(r?);
        }
        Ok(results)
    }

    /// Updates record with human-verified corrections, recalculates vector, and transitions status to 'approved'
    pub fn approve_project(
        &mut self,
        id: i64,
        name: &str,
        description: &str,
        tags: &str,
        category: &str,
        vector: Option<&[f32]>,
    ) -> Result<()> {
        if let Some(vec) = vector {
            let raw_vector: &[u8] = bytemuck::cast_slice(vec);
            self.conn.execute(
                r#"
                UPDATE projects
                SET name = ?1, description = ?2, tags = ?3, category = ?4, vector = ?5, status = 'approved'
                WHERE id = ?6
                "#,
                params![name, description, tags, category, raw_vector, id],
            )?;
        } else {
            self.conn.execute(
                r#"
                UPDATE projects
                SET name = ?1, description = ?2, tags = ?3, category = ?4, status = 'approved'
                WHERE id = ?5
                "#,
                params![name, description, tags, category, id],
            )?;
        }
        Ok(())
    }

    /// Completely purges candidate record from the system
    pub fn reject_project(&mut self, id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM projects WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    pub fn load_active_records(&self) -> Result<Vec<(Project, Vec<f32>)>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT
                id,
                name,
                description,
                COALESCE(desc_en, '') AS desc_en,
                tags,
                COALESCE(tags_en, '') AS tags_en,
                category,
                COALESCE(html_url, '') AS link,
                COALESCE(slang, '') AS slang,
                vector
            FROM projects
            WHERE status = 'approved' AND vector IS NOT NULL
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            let id: i64 = row.get(0)?;
            let name: String = row.get(1)?;
            let description: String = row.get(2)?;
            let desc_en: String = row.get(3)?;
            let tags: String = row.get(4)?;
            let tags_en: String = row.get(5)?;
            let category: String = row.get(6)?;
            let link: String = row.get(7)?;
            let slang: String = row.get(8)?;
            let blob: Vec<u8> = row.get(9)?;

            let vector: Vec<f32> = if blob.len() % 4 == 0 {
                blob.chunks_exact(4)
                    .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
                    .collect()
            } else {
                Vec::new()
            };

            Ok((
                Project {
                    id,
                    name,
                    description,
                    desc_en,
                    tags,
                    tags_en,
                    category,
                    link,
                    slang,
                },
                vector,
            ))
        })?;

        let mut results = Vec::new();
        for r in rows {
            results.push(r?);
        }

        Ok(results)
    }
}