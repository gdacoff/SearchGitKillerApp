PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA mmap_size = 536870912; -- 512MB Memory-Mapped I/O
PRAGMA temp_store = MEMORY;
PRAGMA foreign_keys = ON;

-- Core curated project registry
CREATE TABLE IF NOT EXISTS projects (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    github_id           INTEGER UNIQUE NOT NULL,
    full_name           TEXT NOT NULL UNIQUE,       -- 'owner/repo'
    name                TEXT NOT NULL,
    owner               TEXT NOT NULL,
    html_url            TEXT NOT NULL,
    description         TEXT NOT NULL,
    desc_en             TEXT NOT NULL,
    tags                TEXT NOT NULL,              -- Comma-separated RU
    tags_en             TEXT NOT NULL,              -- Comma-separated EN
    category            TEXT NOT NULL,
    slang               TEXT NOT NULL,
    stars               INTEGER NOT NULL,
    forks               INTEGER NOT NULL,
    open_issues         INTEGER NOT NULL,
    license             TEXT,
    default_branch      TEXT NOT NULL,
    trust_score         INTEGER NOT NULL,           -- AI Judge Trust Index (0-100)
    ai_verdict          TEXT NOT NULL,              -- Detailed reason for approval
    tech_stack          TEXT NOT NULL,              -- JSON Array of detected languages/frameworks
    vector              BLOB NOT NULL,              -- 384/768-dim IEEE 754 f32 binary vector
    created_at_github   TEXT NOT NULL,
    pushed_at_github    TEXT NOT NULL,
    harvested_at        DATETIME DEFAULT CURRENT_TIMESTAMP,
    status              TEXT CHECK(status IN ('pending', 'approved', 'rejected')) NOT NULL DEFAULT 'approved'
);

-- Full-Text Search (FTS5) for hybrid lexical retrieval
CREATE VIRTUAL TABLE IF NOT EXISTS projects_fts USING fts5(
    full_name,
    name,
    description,
    desc_en,
    tags,
    tags_en,
    category,
    slang,
    content='projects',
    content_rowid='id',
    tokenize='unicode61 remove_diacritics 2'
);

-- Triggers for automatic FTS synchronization
CREATE TRIGGER IF NOT EXISTS projects_ai AFTER INSERT ON projects BEGIN
    INSERT INTO projects_fts(rowid, full_name, name, description, desc_en, tags, tags_en, category, slang)
    VALUES (new.id, new.full_name, new.name, new.description, new.desc_en, new.tags, new.tags_en, new.category, new.slang);
END;

CREATE TRIGGER IF NOT EXISTS projects_ad AFTER DELETE ON projects BEGIN
    INSERT INTO projects_fts(projects_fts, rowid, full_name, name, description, desc_en, tags, tags_en, category, slang)
    VALUES('delete', old.id, old.full_name, old.name, old.description, old.desc_en, old.tags, old.tags_en, old.category, old.slang);
END;

CREATE TRIGGER IF NOT EXISTS projects_au AFTER UPDATE ON projects BEGIN
    INSERT INTO projects_fts(projects_fts, rowid, full_name, name, description, desc_en, tags, tags_en, category, slang)
    VALUES('delete', old.id, old.full_name, old.name, old.description, old.desc_en, old.tags, old.tags_en, old.category, old.slang);
    INSERT INTO projects_fts(rowid, full_name, name, description, desc_en, tags, tags_en, category, slang)
    VALUES (new.id, new.full_name, new.name, new.description, new.desc_en, new.tags, new.tags_en, new.category, new.slang);
END;

-- Fast index structures
CREATE INDEX IF NOT EXISTS idx_projects_status_trust ON projects(status, trust_score DESC);
CREATE INDEX IF NOT EXISTS idx_projects_category ON projects(category);
CREATE INDEX IF NOT EXISTS idx_projects_stars ON projects(stars DESC);