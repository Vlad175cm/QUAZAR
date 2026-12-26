//! Rebuildable SQLite + FTS5 search index.

use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::error::{QuazarError, Result};
use crate::markdown::plain_text;
use crate::model::{DocType, Document};
use crate::universe::Universe;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS docs(
    id TEXT PRIMARY KEY,
    doc_type TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    tags TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    project_id TEXT,
    constellation_id TEXT,
    daily_date TEXT
);
CREATE VIRTUAL TABLE IF NOT EXISTS docs_fts USING fts5(
    id UNINDEXED,
    title,
    body,
    tags,
    tokenize='unicode61 remove_diacritics 2'
);
";

/// Private SQLite index handle owned by a [`Universe`].
pub(crate) struct Index {
    conn: Connection,
}

impl Index {
    fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(2))?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
        conn.execute_batch(SCHEMA)?;
        // Force a read to surface corruption ("file is not a database") early.
        let _: i64 = conn.query_row("SELECT count(*) FROM docs", [], |row| row.get(0))?;
        Ok(Self { conn })
    }

    fn insert_doc(&self, doc: &Document) -> Result<()> {
        let id = doc.id.to_string();
        let tags_json = serde_json::to_string(&doc.tags)?;
        let fts_tags = doc.tags.join(" ");
        let fts_body = plain_text(&doc.body);
        self.conn.execute(
            "INSERT OR REPLACE INTO docs
             (id, doc_type, title, body, tags, updated_at, project_id, constellation_id, daily_date)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                doc.doc_type.as_str(),
                doc.title,
                doc.body,
                tags_json,
                doc.updated_at.to_rfc3339(),
                doc.project_id.map(|u| u.to_string()),
                doc.constellation_id.map(|u| u.to_string()),
                doc.daily_date.map(|d| d.to_string()),
            ],
        )?;
        self.conn.execute(
            "INSERT INTO docs_fts (id, title, body, tags) VALUES (?1, ?2, ?3, ?4)",
            params![id, doc.title, fts_body, fts_tags],
        )?;
        Ok(())
    }

    fn upsert_doc(&self, doc: &Document) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let id = doc.id.to_string();
        self.conn
            .execute("DELETE FROM docs WHERE id = ?1", params![id])?;
        self.conn
            .execute("DELETE FROM docs_fts WHERE id = ?1", params![id])?;
        self.insert_doc(doc)?;
        tx.commit()?;
        Ok(())
    }

    fn delete_doc(&self, id: Uuid) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let id = id.to_string();
        self.conn
            .execute("DELETE FROM docs WHERE id = ?1", params![id])?;
        self.conn
            .execute("DELETE FROM docs_fts WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    /// Delete and re-insert every document in one transaction.
    fn sync(&self, docs: &[Document]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute("DELETE FROM docs", [])?;
        self.conn.execute("DELETE FROM docs_fts", [])?;
        for doc in docs {
            self.insert_doc(doc)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Drop both tables, recreate the schema and insert every document.
    fn rebuild(&self, docs: &[Document]) -> Result<()> {
        self.conn
            .execute_batch("DROP TABLE IF EXISTS docs_fts; DROP TABLE IF EXISTS docs;")?;
        self.conn.execute_batch(SCHEMA)?;
        self.sync(docs)
    }

    /// Run an FTS5 prefix query over title/body/tags; returns matching ids.
    /// When `filter` is set, the document type is filtered in SQL *before*
    /// the row limit so other types cannot crowd out matching documents.
    pub(crate) fn search_ids(&self, query: &str, filter: Option<DocType>) -> Result<Vec<Uuid>> {
        let fts_query = build_fts_query(query);
        if fts_query.is_empty() {
            return Err(QuazarError::InvalidInput(
                "query has no searchable tokens".to_string(),
            ));
        }
        let filter_str = filter.map(DocType::as_str);
        let mut stmt = self.conn.prepare(
            "SELECT id FROM docs_fts
             WHERE docs_fts MATCH ?1
               AND (?2 IS NULL OR id IN (SELECT id FROM docs WHERE doc_type = ?2))
             ORDER BY rank LIMIT 200",
        )?;
        let rows = stmt.query_map(params![fts_query, filter_str], |row| {
            row.get::<_, String>(0)
        })?;
        let mut ids = Vec::new();
        for row in rows {
            if let Ok(id) = Uuid::parse_str(&row?) {
                ids.push(id);
            }
        }
        Ok(ids)
    }
}

/// Build a safe FTS5 MATCH expression from free-form user input.
///
/// Each whitespace-separated token is split into runs of alphanumeric or
/// underscore characters; every run becomes a prefix term (`run*`). This makes
/// queries like `don't`, `readme.md` or `2026-12-26` match how the FTS
/// tokenizer indexes those strings (`don` + `t`, `readme` + `md`,
/// `2026` + `12` + `26`). Operators such as `OR`, `NOT`, `NEAR`, quotes,
/// parentheses or minus signs cannot reach FTS5 syntax because the output
/// only contains `run*` terms joined by spaces (implicitly ANDed).
fn build_fts_query(query: &str) -> String {
    let mut terms: Vec<String> = Vec::new();
    for token in query.split_whitespace() {
        let mut current = String::new();
        for ch in token.chars() {
            if ch.is_alphanumeric() || ch == '_' {
                current.push(ch);
            } else if !current.is_empty() {
                terms.push(format!("{current}*"));
                current.clear();
            }
        }
        if !current.is_empty() {
            terms.push(format!("{current}*"));
        }
    }
    terms.join(" ")
}

fn remove_index_files(db_path: &Path) {
    let _ = std::fs::remove_file(db_path);
    for suffix in ["-wal", "-shm"] {
        let mut os = db_path.as_os_str().to_os_string();
        os.push(suffix);
        let _ = std::fs::remove_file(os);
    }
}

fn open_and_build(db_path: &Path, docs: &[Document]) -> Result<Index> {
    let index = Index::open(db_path)?;
    index.rebuild(docs)?;
    Ok(index)
}

impl Universe {
    /// Rebuild the SQLite/FTS5 index from the in-memory documents. Drops and
    /// recreates both tables. If the database file is corrupt or unopenable it
    /// is deleted and recreated.
    pub fn rebuild_index(&mut self) -> Result<()> {
        let db_path = self.index_path();
        self.index = None; // drop the connection before touching the file
        match open_and_build(&db_path, &self.docs) {
            Ok(index) => {
                self.index = Some(index);
                Ok(())
            }
            Err(_) => {
                remove_index_files(&db_path);
                match open_and_build(&db_path, &self.docs) {
                    Ok(index) => {
                        self.index = Some(index);
                        Ok(())
                    }
                    Err(err) => {
                        self.index = None;
                        Err(err)
                    }
                }
            }
        }
    }

    /// Synchronize the index contents with the in-memory documents without
    /// dropping the tables (all rows are replaced inside one transaction).
    pub fn sync_index(&mut self) -> Result<()> {
        let db_path = self.index_path();
        if let Some(index) = &self.index {
            if index.sync(&self.docs).is_ok() {
                return Ok(());
            }
            self.index = None;
        }
        match open_and_build(&db_path, &self.docs) {
            Ok(index) => {
                self.index = Some(index);
                Ok(())
            }
            Err(_) => {
                remove_index_files(&db_path);
                match open_and_build(&db_path, &self.docs) {
                    Ok(index) => {
                        self.index = Some(index);
                        Ok(())
                    }
                    Err(err) => {
                        self.index = None;
                        Err(err)
                    }
                }
            }
        }
    }

    /// Incrementally update one document in the index. If the index write
    /// fails, the index is rebuilt from the in-memory documents.
    pub(crate) fn index_upsert_doc(&mut self, doc: &Document) {
        let failed = match &self.index {
            Some(index) => index.upsert_doc(doc).is_err(),
            None => false,
        };
        if failed {
            let _ = self.rebuild_index();
        }
    }

    /// Incrementally remove one document from the index.
    pub(crate) fn index_delete_doc(&mut self, id: Uuid) {
        let failed = match &self.index {
            Some(index) => index.delete_doc(id).is_err(),
            None => false,
        };
        if failed {
            let _ = self.rebuild_index();
        }
    }
}
