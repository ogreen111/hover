use crate::{model::Receipt, settings::private_dir, workflow::Workflow};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};

const SCHEMA_VERSION: i64 = 7;
const EXPIRE_RESEARCH: &str =
    "DELETE FROM saved_research WHERE saved_at NOT BETWEEN unixepoch()-86399 AND unixepoch()";
pub(crate) const RECOVERY_APPS: &[&str] = &[
    "Safari",
    "Google Chrome",
    "Firefox",
    "Microsoft Edge",
    "Brave Browser",
    "Arc",
    "Finder",
    "Preview",
    "Notes",
    "TextEdit",
];
const EMBED_MAGIC: &[u8; 4] = b"F32\0";

struct LogFile {
    file: std::fs::File,
    bytes: u64,
}

type TodayCache = Option<(String, (u64, u64, f64))>;

pub struct Store {
    conn: Mutex<Connection>,
    dir: PathBuf,
    log_writes: AtomicU64,
    log_file: Mutex<Option<LogFile>>,
    today_cache: Mutex<TodayCache>,
}
fn grams(s: &str) -> HashSet<[char; 3]> {
    let mut chars = Vec::with_capacity(s.len() + 2);
    chars.push(' ');
    for c in s.chars() {
        for lc in c.to_lowercase() {
            chars.push(lc);
        }
    }
    chars.push(' ');
    let mut set = HashSet::with_capacity(chars.len().saturating_sub(2));
    for w in chars.windows(3) {
        set.insert([w[0], w[1], w[2]]);
    }
    set
}
fn encode_embedding(v: &[f32]) -> Vec<u8> {
    if v.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(EMBED_MAGIC.len() + v.len() * 4);
    out.extend_from_slice(EMBED_MAGIC);
    for f in v {
        out.extend_from_slice(&f.to_le_bytes());
    }
    out
}
fn cosine_blob(query: &[f32], query_norm: f32, blob: &[u8]) -> f64 {
    if query.is_empty() || query_norm == 0. || blob.is_empty() {
        return 0.;
    }
    if let Some(raw) = blob.strip_prefix(EMBED_MAGIC) {
        if raw.len() != query.len() * 4 {
            return 0.;
        }
        let mut dot = 0.0f32;
        let mut norm_sq = 0.0f32;
        for (a, chunk) in query.iter().zip(raw.as_chunks::<4>().0) {
            let b = f32::from_le_bytes(*chunk);
            dot += a * b;
            norm_sq += b * b;
        }
        let scale = query_norm * norm_sq.sqrt();
        return if scale == 0. {
            0.
        } else {
            (dot / scale) as f64
        };
    }
    let Ok(parsed) = serde_json::from_slice::<Vec<f32>>(blob) else {
        return 0.;
    };
    if parsed.len() != query.len() {
        return 0.;
    }
    let mut dot = 0.0f32;
    let mut norm_sq = 0.0f32;
    for (a, b) in query.iter().zip(parsed.iter()) {
        dot += a * b;
        norm_sq += b * b;
    }
    let scale = query_norm * norm_sq.sqrt();
    if scale == 0. {
        0.
    } else {
        (dot / scale) as f64
    }
}
fn utc_today() -> String {
    let d = time::OffsetDateTime::now_utc().date();
    format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())
}
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        private_dir(path)?;
        let c = Connection::open(path.join("workspace.sqlite"))?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA busy_timeout=5000;
             PRAGMA temp_store=MEMORY;
             PRAGMA cache_size=-16000;
             PRAGMA secure_delete=ON;",
        )?;
        let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < SCHEMA_VERSION {
            c.execute_batch("
                CREATE TABLE IF NOT EXISTS facts(id INTEGER PRIMARY KEY,body TEXT UNIQUE NOT NULL, created TEXT NOT NULL,embedding BLOB);
                CREATE VIRTUAL TABLE IF NOT EXISTS terms USING fts5(body,content='facts',content_rowid='id',tokenize='porter unicode61');
                CREATE TRIGGER IF NOT EXISTS fact_add AFTER INSERT ON facts BEGIN
                    INSERT INTO terms(rowid,body) VALUES(new.id,new.body);END;
                CREATE TRIGGER IF NOT EXISTS fact_del AFTER DELETE ON facts BEGIN
                    INSERT INTO terms(terms,rowid,body) VALUES('delete',old.id,old.body);END;
                CREATE TABLE IF NOT EXISTS journal(id INTEGER PRIMARY KEY, payload TEXT NOT NULL);
                CREATE TABLE IF NOT EXISTS usage(id INTEGER PRIMARY KEY, at TEXT NOT NULL, model TEXT NOT NULL, input INTEGER NOT NULL,output INTEGER NOT NULL, cost REAL NOT NULL);
                CREATE INDEX IF NOT EXISTS usage_at ON usage(at, input, output, cost);")?;
            let fresh = !c.table_exists(None, "conversation")?;
            let tx = c.unchecked_transaction()?;
            tx.execute_batch("CREATE TABLE IF NOT EXISTS conversation(id INTEGER PRIMARY KEY, payload TEXT NOT NULL, chat_id INTEGER NOT NULL DEFAULT 1);")?;
            let threaded: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('conversation') WHERE name='chat_id')",
                [],
                |row| row.get(0),
            )?;
            if !threaded {
                tx.execute_batch(
                    "ALTER TABLE conversation ADD COLUMN chat_id INTEGER NOT NULL DEFAULT 1;",
                )?;
            }
            tx.execute_batch("CREATE INDEX IF NOT EXISTS conversation_chat ON conversation(chat_id, id);
                CREATE TABLE IF NOT EXISTS chats(id INTEGER PRIMARY KEY);
                CREATE TABLE IF NOT EXISTS active_chat(slot INTEGER PRIMARY KEY CHECK(slot=1), chat_id INTEGER NOT NULL);
                INSERT OR IGNORE INTO chats(id) VALUES(1);
                INSERT OR IGNORE INTO active_chat(slot,chat_id) VALUES(1,1);")?;
            // Older builds only wrote receipts. Show what they recorded, never invent a reply.
            if fresh {
                let mut q = tx.prepare("SELECT payload FROM journal ORDER BY id DESC LIMIT 120")?;
                let mut seen = std::collections::HashMap::new();
                let mut turns = Vec::new();
                for row in q.query_map([], |r| r.get::<_, String>(0))? {
                    let Ok(r) = serde_json::from_str::<Receipt>(&row?) else {
                        continue;
                    };
                    let last = seen.entry(r.req_id.clone()).or_insert_with(|| r.clone());
                    if r.sequence == 1
                        && r.phase == "routing"
                        && r.reason.is_empty()
                        && last.sequence > 1
                    {
                        turns.push(json!({"id":r.req_id,"at":r.at,"goal":r.message,"via":"Earlier activity",
                            "text":format!("{} · {} {}",last.phase,last.message,last.reason).trim(),
                            "error": matches!(last.phase.as_str(),"stopped"|"unverified"|"dispatched")}));
                    }
                }
                for turn in turns.iter().take(30).rev() {
                    tx.execute(
                        "INSERT INTO conversation(payload) VALUES (?)",
                        [turn.to_string()],
                    )?;
                }
            }
            tx.execute_batch("CREATE TABLE IF NOT EXISTS saved_research(chat_id INTEGER PRIMARY KEY, saved_at INTEGER NOT NULL, payload TEXT NOT NULL);
                CREATE TABLE IF NOT EXISTS pending_launches(slot INTEGER PRIMARY KEY CHECK(slot=1), apps TEXT NOT NULL);
                CREATE TABLE IF NOT EXISTS workflows(name TEXT PRIMARY KEY COLLATE NOCASE,payload TEXT NOT NULL);
                CREATE TABLE IF NOT EXISTS workflow_repetitions(signature TEXT PRIMARY KEY, runs INTEGER NOT NULL);")?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS recovery_opt_in(slot INTEGER PRIMARY KEY CHECK(slot=1));
                 CREATE TABLE IF NOT EXISTS recovery_scores(
                    app TEXT PRIMARY KEY NOT NULL, score INTEGER NOT NULL CHECK(score BETWEEN -3 AND 3)
                 );
                 CREATE TABLE IF NOT EXISTS recovery_preferences(
                    app TEXT PRIMARY KEY NOT NULL, preference TEXT NOT NULL CHECK(preference IN ('early','standard'))
                 );
                 CREATE TABLE IF NOT EXISTS recovery_outcomes(
                    workflow_id INTEGER PRIMARY KEY,
                    verified INTEGER NOT NULL CHECK(verified BETWEEN 0 AND 100),
                    unverified INTEGER NOT NULL CHECK(unverified BETWEEN 0 AND 100)
                 );
                 CREATE TRIGGER IF NOT EXISTS reset_workflow_outcome AFTER UPDATE OF payload ON workflows
                 WHEN old.payload <> new.payload BEGIN
                    DELETE FROM recovery_outcomes WHERE workflow_id=old.rowid;
                 END;
                 CREATE TRIGGER IF NOT EXISTS delete_workflow_outcome AFTER DELETE ON workflows BEGIN
                    DELETE FROM recovery_outcomes WHERE workflow_id=old.rowid;
                 END;",
            )?;
            tx.execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION};"))?;
            tx.commit()?;
        }
        c.execute(EXPIRE_RESEARCH, [])?;
        Ok(Self {
            conn: Mutex::new(c),
            dir: path.to_owned(),
            log_writes: AtomicU64::new(0),
            log_file: Mutex::new(None),
            today_cache: Mutex::new(None),
        })
    }
    pub fn save(&self, text: &str, embedding: &[f32]) -> Result<i64> {
        let c = self.conn.lock().unwrap();
        let text = text.trim();
        ensure!(
            !text.is_empty() && text.len() <= 4096,
            "Keep a memory under 4 KB"
        );
        let blob = encode_embedding(embedding);
        c.prepare_cached("INSERT INTO facts(body,created,embedding) VALUES(?1,?2,?3) ON CONFLICT(body) DO UPDATE SET embedding=excluded.embedding")?
            .execute(params![text,time::OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339)?,blob])?;
        let id: i64 = c
            .prepare_cached("SELECT id FROM facts WHERE body=?")?
            .query_row([text], |r| r.get(0))?;
        Ok(id)
    }
    pub fn remove(&self, id: i64) -> Result<bool> {
        Ok(self
            .conn
            .lock()
            .unwrap()
            .prepare_cached("DELETE FROM facts WHERE id=?")?
            .execute([id])?
            == 1)
    }
    pub fn recall(&self, query: &str, embedding: &[f32]) -> Result<Vec<Value>> {
        let c = self.conn.lock().unwrap();
        if query.is_empty() {
            let mut q =
                c.prepare_cached("SELECT id,body,created FROM facts ORDER BY id DESC LIMIT 100")?;
            let mut rows = q.query([])?;
            let mut hits = Vec::new();
            while let Some(row) = rows.next()? {
                let id: i64 = row.get(0)?;
                let body: String = row.get(1)?;
                let at: String = row.get(2)?;
                hits.push(json!({"id":id,"body":body,"at":at,"score":0.0}));
            }
            return Ok(hits);
        }
        let g = grams(query);
        let g_denom = g.len().max(1) as f64;
        let query_norm = embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
        let expr = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .take(20)
            .map(|s| format!("\"{s}\"*"))
            .collect::<Vec<_>>()
            .join(" OR ");
        let mut matches = HashSet::new();
        if !expr.is_empty() {
            for id in c
                .prepare_cached(
                    "SELECT rowid FROM terms WHERE terms MATCH ? ORDER BY rank LIMIT 100",
                )?
                .query_map([expr], |r| r.get::<_, i64>(0))?
            {
                matches.insert(id?);
            }
        }
        let mut hits = vec![];
        let mut q = if embedding.is_empty() {
            c.prepare_cached("SELECT id,body,created,NULL FROM facts ORDER BY id DESC LIMIT 10000")?
        } else {
            c.prepare_cached(
                "SELECT id,body,created,embedding FROM facts ORDER BY id DESC LIMIT 10000",
            )?
        };
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let body: String = row.get(1)?;
            let at: String = row.get(2)?;
            let gb = grams(&body);
            let overlap = g.intersection(&gb).count() as f64 / g_denom;
            let semantic = if embedding.is_empty() {
                0.
            } else {
                let blob: Option<Vec<u8>> = row.get(3)?;
                blob.as_deref()
                    .map_or(0., |b| cosine_blob(embedding, query_norm, b))
            };
            let score = 0.47 * overlap
                + 0.35 * (matches.contains(&id) as u8 as f64)
                + 0.65 * semantic.max(0.);
            if score > 0.18 {
                hits.push((score, json!({"id":id,"body":body,"at":at,"score":score})))
            }
        }
        hits.sort_by(|a, b| b.0.total_cmp(&a.0));
        Ok(hits.into_iter().take(12).map(|(_, v)| v).collect())
    }
    pub fn log(&self, rec: &Receipt) -> Result<()> {
        let line = serde_json::to_string(rec)?;
        {
            let c = self.conn.lock().unwrap();
            let count = self.log_writes.fetch_add(1, Ordering::Relaxed) + 1;
            if count.is_multiple_of(50) {
                let tx = c.unchecked_transaction()?;
                tx.prepare_cached("INSERT INTO journal(payload) VALUES(?)")?
                    .execute([&line])?;
                tx.prepare_cached(
                    "DELETE FROM journal WHERE id <= (SELECT max(id)-500 FROM journal)",
                )?
                .execute([])?;
                tx.commit()?;
            } else {
                c.prepare_cached("INSERT INTO journal(payload) VALUES(?)")?
                    .execute([&line])?;
            }
        }
        let mut guard = self.log_file.lock().unwrap();
        let log_path = self.dir.join("actions.jsonl");
        let needs_rotate = guard.as_ref().is_some_and(|lf| lf.bytes > 8_000_000);
        if needs_rotate {
            *guard = None;
            let _ = std::fs::rename(&log_path, self.dir.join("previous.jsonl"));
        }
        if guard.is_none() {
            if std::fs::metadata(&log_path).is_ok_and(|m| m.len() > 8_000_000) {
                std::fs::rename(&log_path, self.dir.join("previous.jsonl"))?;
            }
            let file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log_path)?;
            let bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
            *guard = Some(LogFile { file, bytes });
        }
        if let Some(lf) = guard.as_mut() {
            writeln!(lf.file, "{line}")?;
            lf.bytes += line.len() as u64 + 1;
        }
        Ok(())
    }
    pub fn read_action_log(&self) -> Result<Vec<u8>> {
        let mut guard = self.log_file.lock().unwrap();
        if let Some(lf) = guard.as_mut() {
            let _ = lf.file.flush();
        }
        let log_path = self.dir.join("actions.jsonl");
        Ok(std::fs::read(&log_path).unwrap_or_default())
    }
    pub(crate) fn save_research(&self, payload: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        let tx = c.unchecked_transaction()?;
        tx.execute(EXPIRE_RESEARCH, [])?;
        let changed = tx.execute(
            "INSERT OR IGNORE INTO saved_research SELECT chat_id, unixepoch(), ? FROM active_chat",
            [payload],
        )?;
        ensure!(
            changed == 1,
            "Restore or discard this chat’s saved research first."
        );
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn saved_research(&self) -> Result<String> {
        let c = self.conn.lock().unwrap();
        c.execute(EXPIRE_RESEARCH, [])?;
        c.query_row(
            "SELECT payload FROM saved_research JOIN active_chat USING(chat_id)",
            [],
            |r| r.get(0),
        )
        .optional()?
        .context("No saved research in this chat. Checkpoints expire after 24 hours.")
    }

    pub(crate) fn consume_research(&self, payload: &str) -> Result<()> {
        let changed = self.conn.lock().unwrap().execute(
            "DELETE FROM saved_research WHERE chat_id=(SELECT chat_id FROM active_chat)
             AND payload=? AND saved_at BETWEEN unixepoch()-86399 AND unixepoch()",
            [payload],
        )?;
        ensure!(changed == 1, "Saved research changed or expired.");
        Ok(())
    }

    pub(crate) fn save_launches(&self, apps: &[&str]) -> Result<()> {
        let changed = self.conn.lock().unwrap().execute(
            "INSERT OR IGNORE INTO pending_launches(slot, apps) VALUES(1, ?)",
            [serde_json::to_string(apps)?],
        )?;
        ensure!(
            changed == 1,
            "A saved app plan already exists. Restore or discard it first."
        );
        Ok(())
    }

    pub(crate) fn pending_launches(&self) -> Result<Option<String>> {
        Ok(self
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT apps FROM pending_launches WHERE slot=1",
                [],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub(crate) fn consume_launches(&self, apps: &str) -> Result<()> {
        let changed = self.conn.lock().unwrap().execute(
            "DELETE FROM pending_launches WHERE slot=1 AND apps=?",
            [apps],
        )?;
        ensure!(changed == 1, "The saved app plan changed. No apps opened.");
        Ok(())
    }

    pub(crate) fn recovery_enabled(&self) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        Ok(
            c.query_row("SELECT EXISTS(SELECT 1 FROM recovery_opt_in)", [], |r| {
                r.get(0)
            })?,
        )
    }

    pub(crate) fn set_recovery_enabled(&self, enabled: bool) -> Result<()> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        if enabled {
            tx.execute("INSERT OR IGNORE INTO recovery_opt_in(slot) VALUES(1)", [])?;
        } else {
            tx.execute("DELETE FROM recovery_opt_in", [])?;
            tx.execute("DELETE FROM recovery_scores", [])?;
            tx.execute("DELETE FROM recovery_preferences", [])?;
            tx.execute("DELETE FROM recovery_outcomes", [])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn recovery_scores(&self) -> Result<Vec<(String, i64)>> {
        let c = self.conn.lock().unwrap();
        let mut q = c.prepare(
            "SELECT app,score FROM recovery_scores WHERE EXISTS(SELECT 1 FROM recovery_opt_in) ORDER BY app",
        )?;
        let mut rows = q.query([])?;
        let mut scores = Vec::new();
        while let Some(row) = rows.next()? {
            let app: String = row.get(0)?;
            if RECOVERY_APPS.contains(&app.as_str()) {
                scores.push((app, row.get(1)?));
            }
        }
        Ok(scores)
    }

    pub(crate) fn record_recovery(&self, app: &str, visual: bool) -> Result<()> {
        if !RECOVERY_APPS.contains(&app) {
            return Ok(());
        }
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO recovery_scores(app,score)
             SELECT ?1,?2 WHERE EXISTS(SELECT 1 FROM recovery_opt_in)
             ON CONFLICT(app) DO UPDATE SET score=max(-3,min(3,score+excluded.score))",
            params![app, if visual { 1 } else { -1 }],
        )?;
        Ok(())
    }

    pub(crate) fn set_point_preference(&self, app: &str, preference: &str) -> Result<()> {
        ensure!(RECOVERY_APPS.contains(&app), "Unsupported app");
        ensure!(
            matches!(preference, "early" | "standard" | "auto"),
            "Invalid point preference"
        );
        let c = self.conn.lock().unwrap();
        if preference == "auto" {
            c.execute(
                "DELETE FROM recovery_preferences WHERE app=? AND EXISTS(SELECT 1 FROM recovery_opt_in)",
                [app],
            )?;
        } else {
            c.execute(
                "INSERT INTO recovery_preferences(app,preference)
                 SELECT ?1,?2 WHERE EXISTS(SELECT 1 FROM recovery_opt_in)
                 ON CONFLICT(app) DO UPDATE SET preference=excluded.preference",
                [app, preference],
            )?;
        }
        Ok(())
    }

    pub(crate) fn point_preferences(&self) -> Result<Vec<(String, String)>> {
        let c = self.conn.lock().unwrap();
        let mut q = c.prepare(
            "SELECT app,preference FROM recovery_preferences
             WHERE EXISTS(SELECT 1 FROM recovery_opt_in) ORDER BY app",
        )?;
        let mut rows = q.query([])?;
        let mut preferences = Vec::new();
        while let Some(row) = rows.next()? {
            let app: String = row.get(0)?;
            if RECOVERY_APPS.contains(&app.as_str()) {
                preferences.push((app, row.get(1)?));
            }
        }
        Ok(preferences)
    }

    pub(crate) fn forget_point_app(&self, app: &str) -> Result<()> {
        ensure!(RECOVERY_APPS.contains(&app), "Unsupported app");
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        tx.execute(
            "DELETE FROM recovery_preferences WHERE app=? AND EXISTS(SELECT 1 FROM recovery_opt_in)",
            [app],
        )?;
        tx.execute(
            "DELETE FROM recovery_scores WHERE app=? AND EXISTS(SELECT 1 FROM recovery_opt_in)",
            [app],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn record_workflow_outcome(
        &self,
        workflow: &Workflow,
        verified: bool,
    ) -> Result<()> {
        let c = self.conn.lock().unwrap();
        c.execute(
            "INSERT INTO recovery_outcomes(workflow_id,verified,unverified)
             SELECT rowid,?3,1-?3 FROM workflows
             WHERE name=?1 AND payload=?2 AND EXISTS(SELECT 1 FROM recovery_opt_in)
             ON CONFLICT(workflow_id) DO UPDATE SET
                verified=min(100,verified+excluded.verified),
                unverified=CASE WHEN excluded.verified THEN 0 ELSE min(100,unverified+1) END",
            params![workflow.name, serde_json::to_string(workflow)?, verified],
        )?;
        Ok(())
    }

    pub(crate) fn workflow_outcomes(&self) -> Result<Vec<(String, i64, i64)>> {
        let c = self.conn.lock().unwrap();
        let mut q = c.prepare(
            "SELECT w.name,o.verified,o.unverified FROM recovery_outcomes o
             JOIN workflows w ON w.rowid=o.workflow_id
             WHERE EXISTS(SELECT 1 FROM recovery_opt_in) ORDER BY w.name",
        )?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_workflow(&self, workflow: &Workflow) -> Result<()> {
        ensure!(
            !workflow.name.trim().is_empty()
                && workflow.name.chars().count() <= 100
                && !workflow.request.is_empty()
                && !workflow.steps.is_empty()
                && workflow.steps.len() <= 24
                && workflow.follow_up.len() <= 24,
            "Invalid saved workflow"
        );
        let payload = serde_json::to_string(workflow)?;
        ensure!(payload.len() <= 20_000, "Keep the workflow under 20 KB");
        self.conn
            .lock()
            .unwrap()
            .prepare_cached(
                "INSERT INTO workflows(name,payload) VALUES (?1,?2)
             ON CONFLICT(name) DO UPDATE SET name=excluded.name,payload=excluded.payload",
            )?
            .execute(params![workflow.name, payload])?;
        Ok(())
    }

    pub(crate) fn workflow_named(&self, name: &str) -> Result<Option<Workflow>> {
        let conn = self.conn.lock().unwrap();
        let mut query = conn.prepare_cached("SELECT payload FROM workflows WHERE name=?")?;
        let payload: Option<String> = query.query_row([name], |row| row.get(0)).optional()?;
        payload
            .map(|payload| serde_json::from_str(&payload))
            .transpose()
            .map_err(Into::into)
    }

    // Read each payload and its opt-in history in the same snapshot so a
    // concurrent replacement cannot inherit the previous procedure's wins.
    pub(crate) fn workflow_candidates(&self) -> Result<Vec<(Workflow, i64, i64)>> {
        let c = self.conn.lock().unwrap();
        let mut q = c.prepare_cached(
            "SELECT w.payload,coalesce(o.verified,0),coalesce(o.unverified,0)
             FROM workflows w LEFT JOIN recovery_outcomes o
             ON o.workflow_id=w.rowid AND EXISTS(SELECT 1 FROM recovery_opt_in)",
        )?;
        let mut saved = Vec::new();
        for row in q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?)))? {
            let (payload, wins, misses) = row?;
            saved.push((serde_json::from_str(&payload)?, wins, misses));
        }
        Ok(saved)
    }

    pub fn workflows(&self) -> Result<Vec<Workflow>> {
        let c = self.conn.lock().unwrap();
        let mut q = c.prepare_cached("SELECT payload FROM workflows ORDER BY name")?;
        let mut saved = Vec::new();
        for row in q.query_map([], |r| r.get::<_, String>(0))? {
            saved.push(serde_json::from_str(&row?)?);
        }
        Ok(saved)
    }

    pub(crate) fn count_workflow_run(&self, signature: &str) -> Result<u32> {
        let c = self.conn.lock().unwrap();
        let mut query = c.prepare_cached(
            "INSERT INTO workflow_repetitions(signature,runs) VALUES (?1,1)
             ON CONFLICT(signature) DO UPDATE SET runs=runs+1 RETURNING runs",
        )?;
        query
            .query_row([signature], |r| r.get(0))
            .map_err(Into::into)
    }

    pub fn save_turn(&self, turn: &Value) -> Result<()> {
        let c = self.conn.lock().unwrap();
        let tx = c.unchecked_transaction()?;
        tx.prepare_cached(
            "INSERT INTO conversation(payload, chat_id) SELECT ?, chat_id FROM active_chat",
        )?
        .execute([turn.to_string()])?;
        tx.prepare_cached(
            "DELETE FROM conversation WHERE chat_id=(SELECT chat_id FROM active_chat)
             AND id NOT IN (SELECT id FROM conversation WHERE chat_id=(SELECT chat_id FROM active_chat) ORDER BY id DESC LIMIT 30)",
        )?
        .execute([])?;
        tx.commit()?;
        Ok(())
    }
    pub fn conversation(&self) -> Result<Vec<Value>> {
        let c = self.conn.lock().unwrap();
        let mut q = c.prepare_cached("SELECT payload FROM conversation WHERE chat_id=(SELECT chat_id FROM active_chat) ORDER BY id")?;
        let mut turns = Vec::new();
        for row in q.query_map([], |r| r.get::<_, String>(0))? {
            turns.push(serde_json::from_str(&row?)?);
        }
        Ok(turns)
    }
    pub fn clear_conversation(&self) -> Result<()> {
        let c = self.conn.lock().unwrap();
        let tx = c.unchecked_transaction()?;
        tx.execute_batch(
            "DELETE FROM conversation WHERE chat_id=(SELECT chat_id FROM active_chat);
            DELETE FROM saved_research WHERE chat_id=(SELECT chat_id FROM active_chat);",
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn chat_index(&self) -> Result<Value> {
        let c = self.conn.lock().unwrap();
        let active: i64 = c
            .prepare_cached("SELECT chat_id FROM active_chat")?
            .query_row([], |r| r.get(0))?;
        let mut q = c.prepare_cached("SELECT id,
             (SELECT substr(json_extract(payload,'$.goal'),1,90) FROM conversation WHERE chat_id=chats.id ORDER BY conversation.id LIMIT 1)
             FROM chats WHERE id=? OR EXISTS(SELECT 1 FROM saved_research WHERE chat_id=chats.id) OR EXISTS(SELECT 1 FROM conversation WHERE chat_id=chats.id) ORDER BY id DESC")?;
        let items = q.query_map([active], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?))
        })?;
        let mut chats = Vec::new();
        for item in items {
            let (id, title) = item?;
            let filled = title.is_some();
            chats.push(json!({"id":id,"filled":filled,"title":title.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| "Current chat".into())}));
        }
        Ok(json!({"active":active,"chats":chats}))
    }
    pub fn switch_chat(&self, id: Option<i64>) -> Result<()> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        let target = if let Some(id) = id {
            tx.prepare_cached("SELECT id FROM chats WHERE id=?")?
                .query_row([id], |r| r.get::<_, i64>(0))?
        } else {
            tx.prepare_cached("INSERT INTO chats DEFAULT VALUES")?
                .execute([])?;
            tx.last_insert_rowid()
        };
        tx.prepare_cached("UPDATE active_chat SET chat_id=? WHERE slot=1")?
            .execute([target])?;
        tx.prepare_cached("DELETE FROM chats WHERE id<>? AND NOT EXISTS(SELECT 1 FROM saved_research WHERE chat_id=chats.id) AND NOT EXISTS(SELECT 1 FROM conversation WHERE chat_id=chats.id)")?
            .execute([target])?;
        tx.commit()?;
        Ok(())
    }
    pub fn history(&self) -> Result<Vec<Receipt>> {
        let c = self.conn.lock().unwrap();
        let mut q = c.prepare_cached("SELECT payload FROM journal ORDER BY id DESC LIMIT 120")?;
        let mut list = vec![];
        for row in q.query_map([], |r| r.get::<_, String>(0))? {
            list.push(serde_json::from_str(&row?)?)
        }
        list.reverse();
        Ok(list)
    }
    pub fn cost(&self, model: &str, input: u64, output: u64, cost: f64) -> Result<()> {
        ensure!(cost.is_finite() && cost >= 0., "Invalid usage cost");
        let day = utc_today();
        self.conn
            .lock()
            .unwrap()
            .prepare_cached("INSERT INTO usage(at,model,input,output,cost) VALUES(?1,?2,?3,?4,?5)")?
            .execute(params![
                day,
                model,
                i64::try_from(input)?,
                i64::try_from(output)?,
                cost
            ])?;
        if let Ok(mut cache) = self.today_cache.lock() {
            if let Some((cached_day, totals)) = cache.as_mut() {
                if *cached_day == day {
                    totals.0 = totals.0.saturating_add(input);
                    totals.1 = totals.1.saturating_add(output);
                    totals.2 += cost;
                } else {
                    *cache = None;
                }
            }
        }
        Ok(())
    }
    pub fn today(&self) -> Result<(u64, u64, f64)> {
        let day = utc_today();
        if let Ok(cache) = self.today_cache.lock() {
            if let Some((cached_day, totals)) = cache.as_ref() {
                if *cached_day == day {
                    return Ok(*totals);
                }
            }
        }
        let (input, output, cost): (i64, i64, f64) = self
            .conn
            .lock()
            .unwrap()
            .prepare_cached(
                "SELECT coalesce(sum(input),0),coalesce(sum(output),0),coalesce(sum(cost),0.0) FROM usage WHERE at=?1",
            )?
            .query_row([&day], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        let totals = (input.try_into()?, output.try_into()?, cost);
        if let Ok(mut cache) = self.today_cache.lock() {
            *cache = Some((day, totals));
        }
        Ok(totals)
    }
    pub fn clear_journal(&self) -> Result<()> {
        {
            let c = self.conn.lock().unwrap();
            c.execute("DELETE FROM journal", [])?;
        }
        *self.log_file.lock().unwrap() = None;
        for name in ["actions.jsonl", "previous.jsonl"] {
            let file = self.dir.join(name);
            if file.is_file() {
                std::fs::remove_file(file)?
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod chat_tests {
    use super::*;

    #[test]
    fn migrates_saved_turns_and_keeps_chats_separate_when_reopened_or_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let old = json!({"goal":"old discussion","text":"old reply"});
        {
            let db = Connection::open(dir.path().join("workspace.sqlite")).unwrap();
            db.execute_batch(
                "CREATE TABLE conversation(id INTEGER PRIMARY KEY, payload TEXT NOT NULL);",
            )
            .unwrap();
            db.execute(
                "INSERT INTO conversation(payload) VALUES(?)",
                [old.to_string()],
            )
            .unwrap();
        }
        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.conversation().unwrap(), std::slice::from_ref(&old));
        assert_eq!(store.chat_index().unwrap()["active"], 1);
        store.switch_chat(None).unwrap();
        assert!(store.conversation().unwrap().is_empty());
        let new = json!({"goal":"fresh topic","text":"another reply"});
        store.save_turn(&new).unwrap();
        let index = store.chat_index().unwrap();
        assert_eq!(index["chats"].as_array().unwrap().len(), 2);
        let new_id = index["active"].as_i64().unwrap();
        assert_ne!(new_id, 1);
        drop(store);
        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.conversation().unwrap(), [new]);
        store.clear_conversation().unwrap();
        store.switch_chat(Some(1)).unwrap();
        assert_eq!(store.conversation().unwrap(), [old]);
        assert!(store.switch_chat(Some(new_id)).is_err());
        assert_eq!(store.chat_index().unwrap()["active"], 1);
    }

    #[test]
    fn binary_and_legacy_json_embeddings_recall_identically_and_cache_today_cost() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let vec_a = [1.0f32, 0.0, 0.0, 0.0];
        let vec_b = [0.0f32, 1.0, 0.0, 0.0];
        store.save("Alpha rocket telemetry note", &vec_a).unwrap();
        // Insert a legacy JSON-encoded embedding directly to prove backwards compatibility.
        {
            let c = store.conn.lock().unwrap();
            c.execute(
                "INSERT INTO facts(body,created,embedding) VALUES(?1,?2,?3)",
                params![
                    "Legacy beta submarine note",
                    "2026-12-17T00:00:00Z",
                    serde_json::to_vec(&vec_b).unwrap()
                ],
            )
            .unwrap();
        }
        let empty = store.recall("", &[]).unwrap();
        assert_eq!(empty.len(), 2);
        let top_a = store.recall("rocket", &vec_a).unwrap();
        assert_eq!(top_a[0]["body"], "Alpha rocket telemetry note");
        let top_b = store.recall("submarine", &vec_b).unwrap();
        assert_eq!(top_b[0]["body"], "Legacy beta submarine note");
        assert_eq!(store.today().unwrap(), (0, 0, 0.0));
        store.cost("decision-2", 1200, 300, 0.015).unwrap();
        assert_eq!(store.today().unwrap(), (1200, 300, 0.015));
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;

    #[test]
    fn phase12_saved_research_migrates_and_is_scoped_to_one_chat() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store
            .conn
            .lock()
            .unwrap()
            .execute_batch("DROP TABLE saved_research; PRAGMA user_version=6;")?;
        drop(store);
        let store = Store::open(dir.path())?;
        store.save_research("first")?;
        assert!(store.save_research("replacement").is_err());
        store.switch_chat(None)?;
        assert!(store.saved_research().is_err());
        store.save_research("second")?;
        store.clear_conversation()?;
        assert!(store.saved_research().is_err());
        store.switch_chat(Some(1))?;
        drop(store);
        let store = Store::open(dir.path())?;
        assert_eq!(store.saved_research()?, "first");
        assert!(store.consume_research("wrong").is_err());
        store
            .conn
            .lock()
            .unwrap()
            .execute_batch("UPDATE saved_research SET saved_at=unixepoch()-86400")?;
        assert!(store.consume_research("first").is_err());
        assert!(store.saved_research().is_err());
        store.save_research("new")?;
        store.consume_research("new")?;
        assert!(store.saved_research().is_err());
        Ok(())
    }

    #[test]
    fn phase10_app_checkpoint_survives_reopen_once() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store
            .conn
            .lock()
            .unwrap()
            .execute_batch("DROP TABLE pending_launches; PRAGMA user_version=5;")?;
        drop(store);
        let store = Store::open(dir.path())?;
        store.save_launches(&["Calendar", "Preview"])?;
        assert!(store.save_launches(&["Notes"]).is_err());
        drop(store);
        let store = Store::open(dir.path())?;
        let saved = store.pending_launches()?.unwrap();
        assert_eq!(saved, r#"["Calendar","Preview"]"#);
        assert!(store.consume_launches("wrong").is_err());
        store.consume_launches(&saved)?;
        assert!(store.pending_launches()?.is_none());
        Ok(())
    }

    fn example_workflow() -> Workflow {
        Workflow {
            name: "Example".into(),
            request: "Open Notes".into(),
            steps: vec![crate::workflow::WorkflowStep::new(
                "open", "Notes", "visible",
            )],
            follow_up: vec![],
        }
    }

    #[test]
    fn workflow_selection_uses_persisted_opt_in_outcomes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let first = example_workflow();
        let mut second = first.clone();
        second.name = "Other".into();
        store.save_workflow(&first)?;
        store.save_workflow(&second)?;
        store.set_recovery_enabled(true)?;
        store.record_workflow_outcome(&second, true)?;
        drop(store);

        let store = Store::open(dir.path())?;
        let selected = || -> Result<Option<String>> {
            let saved = store.workflow_candidates()?;
            Ok(crate::workflow::matched("Open Notes", &saved).map(|w| w.name.clone()))
        };
        assert_eq!(selected()?, Some(second.name.clone()));
        store.record_workflow_outcome(&second, false)?;
        assert_eq!(selected()?, None);
        store.record_workflow_outcome(&second, false)?;
        store.record_workflow_outcome(&first, true)?;
        assert_eq!(selected()?, Some(first.name.clone()));
        store.record_workflow_outcome(&second, true)?;
        assert_eq!(selected()?, Some(second.name.clone()));
        store.set_recovery_enabled(false)?;
        assert_eq!(selected()?, None);
        assert_eq!(store.workflows()?.len(), 2);
        Ok(())
    }

    #[test]
    fn upgrade_from_v4_keeps_opt_in_scores_and_saved_workflows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = Store::open(dir.path())?;
        let workflow = example_workflow();
        old.save_workflow(&workflow)?;
        old.set_recovery_enabled(true)?;
        old.record_recovery("Notes", true)?;
        old.conn.lock().unwrap().execute_batch(
            "DROP TRIGGER reset_workflow_outcome; DROP TRIGGER delete_workflow_outcome;
             DROP TABLE recovery_outcomes; DROP TABLE recovery_preferences; PRAGMA user_version=4;",
        )?;
        drop(old);
        let store = Store::open(dir.path())?;
        assert_eq!(store.recovery_scores()?, [("Notes".into(), 1)]);
        assert!(store.point_preferences()?.is_empty());
        store.record_workflow_outcome(&workflow, true)?;
        assert_eq!(store.workflow_outcomes()?, [(workflow.name, 1, 0)]);
        Ok(())
    }

    #[test]
    fn disabled_recovery_discards_preferences_and_outcomes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        let workflow = example_workflow();
        store.save_workflow(&workflow)?;
        for enabled in [false, true] {
            store.set_recovery_enabled(enabled)?;
            store.set_point_preference("Notes", "early")?;
            store.record_workflow_outcome(&workflow, true)?;
            assert_eq!(store.point_preferences()?.is_empty(), !enabled);
            assert_eq!(store.workflow_outcomes()?.is_empty(), !enabled);
            store.set_recovery_enabled(false)?;
            store.set_recovery_enabled(true)?;
            assert!(store.point_preferences()?.is_empty());
            assert!(store.workflow_outcomes()?.is_empty());
            assert!(store.workflow_named(&workflow.name)?.is_some());
        }
        Ok(())
    }

    #[test]
    fn auto_keeps_scores_and_forget_clears_only_one_app() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store.set_recovery_enabled(true)?;
        assert!(store.set_point_preference("notes", "early").is_err());
        assert!(store.set_point_preference("Notes", "unknown").is_err());
        for app in ["Notes", "Safari"] {
            store.record_recovery(app, true)?;
            store.set_point_preference(app, "early")?;
        }
        store.set_point_preference("Notes", "auto")?;
        assert_eq!(
            store.point_preferences()?,
            [("Safari".into(), "early".into())]
        );
        store.set_point_preference("Notes", "standard")?;
        store.forget_point_app("Safari")?;
        assert_eq!(
            store.point_preferences()?,
            [("Notes".into(), "standard".into())]
        );
        assert_eq!(store.recovery_scores()?, [("Notes".into(), 1)]);
        Ok(())
    }

    #[test]
    fn outcomes_require_current_payload_and_saturate_independently() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store.set_recovery_enabled(true)?;
        let workflow = example_workflow();
        store.record_workflow_outcome(&workflow, true)?;
        store.save_workflow(&workflow)?;
        assert!(store.workflow_outcomes()?.is_empty());
        for verified in [true, false] {
            for _ in 0..105 {
                store.record_workflow_outcome(&workflow, verified)?;
            }
        }
        store.save_workflow(&workflow)?;
        assert_eq!(store.workflow_outcomes()?, [("Example".into(), 100, 100)]);
        store.record_workflow_outcome(&workflow, true)?;
        assert_eq!(store.workflow_outcomes()?, [("Example".into(), 100, 0)]);
        let mut replacement = workflow.clone();
        replacement.steps[0].check = "focused".into();
        store.save_workflow(&replacement)?;
        store.record_workflow_outcome(&workflow, true)?;
        assert!(store.workflow_outcomes()?.is_empty());
        store.record_workflow_outcome(&replacement, false)?;
        assert_eq!(store.workflow_outcomes()?, [(replacement.name, 0, 1)]);
        Ok(())
    }

    #[test]
    fn upgrade_preserves_existing_data_and_starts_disabled() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = Store::open(dir.path())?;
        old.count_workflow_run("example")?;
        old.conn.lock().unwrap().execute_batch(
            "DROP TRIGGER reset_workflow_outcome; DROP TRIGGER delete_workflow_outcome;
             DROP TABLE recovery_outcomes; DROP TABLE recovery_preferences;
             DROP TABLE recovery_opt_in; DROP TABLE recovery_scores; PRAGMA user_version=3;",
        )?;
        drop(old);
        let upgraded = Store::open(dir.path())?;
        assert!(!upgraded.recovery_enabled()?);
        assert!(upgraded.recovery_scores()?.is_empty());
        assert_eq!(upgraded.count_workflow_run("example")?, 2);
        Ok(())
    }

    #[test]
    fn opt_in_and_reset_persist_without_affecting_workflows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        assert!(!store.recovery_enabled()?);
        store.record_recovery("Safari", true)?;
        store.set_recovery_enabled(true)?;
        assert!(store.recovery_scores()?.is_empty());
        store.record_recovery("Safari", true)?;
        store.record_recovery("Arc", false)?;
        assert_eq!(store.count_workflow_run("example")?, 1);
        drop(store);

        let store = Store::open(dir.path())?;
        assert!(store.recovery_enabled()?);
        assert_eq!(
            store.recovery_scores()?,
            [("Arc".to_owned(), -1), ("Safari".to_owned(), 1)]
        );
        store.set_recovery_enabled(false)?;
        drop(store);

        let store = Store::open(dir.path())?;
        assert!(!store.recovery_enabled()?);
        store.set_recovery_enabled(true)?;
        assert!(store.recovery_scores()?.is_empty());
        assert_eq!(store.count_workflow_run("example")?, 2);
        Ok(())
    }

    #[test]
    fn recovery_only_records_and_returns_exact_allowed_names() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store.set_recovery_enabled(true)?;
        for app in ["safari", "Safari ", "Notes - document", ""] {
            store.record_recovery(app, true)?;
        }
        store.conn.lock().unwrap().execute(
            "INSERT INTO recovery_scores(app,score) VALUES('unknown',1)",
            [],
        )?;
        assert!(store.recovery_scores()?.is_empty());
        for app in RECOVERY_APPS {
            store.record_recovery(app, true)?;
        }
        let c = store.conn.lock().unwrap();
        let count: i64 = c.query_row("SELECT count(*) FROM recovery_scores", [], |r| r.get(0))?;
        assert_eq!(count, RECOVERY_APPS.len() as i64 + 1);
        Ok(())
    }

    #[test]
    fn scores_saturate_independently_and_can_reverse() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?;
        store.set_recovery_enabled(true)?;
        for _ in 0..8 {
            store.record_recovery("Finder", true)?;
            store.record_recovery("Notes", false)?;
        }
        assert_eq!(
            store.recovery_scores()?,
            [("Finder".to_owned(), 3), ("Notes".to_owned(), -3)]
        );
        store.record_recovery("Finder", false)?;
        store.record_recovery("Notes", true)?;
        assert_eq!(
            store.recovery_scores()?,
            [("Finder".to_owned(), 2), ("Notes".to_owned(), -2)]
        );
        Ok(())
    }
}
