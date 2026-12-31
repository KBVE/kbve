//! Work handed to machines, in the service's file. One holder at most, under a
//! lease; every call first turns leases that ran out into `lost` tasks, and
//! frees their locks.

use std::sync::Arc;

use embeddb::{EmbedDb, EmbedRow, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::store::{Store, exists, int, opt_int, opt_text, text};

pub mod http;

/// Ten missed check-ins, one a minute.
pub const LEASE_SECS: i64 = 600;

pub const TABLES: &str = "
CREATE TABLE machine (
    id       INTEGER PRIMARY KEY,
    name     TEXT NOT NULL UNIQUE,
    key_hash TEXT NOT NULL UNIQUE,
    tags     TEXT NOT NULL CHECK (json_type(tags) = 'array'),
    status   TEXT,
    seen_at  INTEGER,
    revoked  INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE task (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    slug        TEXT NOT NULL,
    spec        TEXT NOT NULL,
    needs       TEXT NOT NULL CHECK (json_type(needs) = 'array'),
    heavy       INTEGER NOT NULL,
    state       TEXT NOT NULL DEFAULT 'queued'
                CHECK (state IN ('queued', 'held', 'done', 'failed', 'lost')),
    attempt     INTEGER NOT NULL DEFAULT 0,
    machine     INTEGER REFERENCES machine (id),
    lease_until INTEGER,
    question    TEXT,
    summary     TEXT,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    CHECK ((state = 'held') = (lease_until IS NOT NULL)),
    CHECK (state <> 'held' OR machine IS NOT NULL)
);
CREATE UNIQUE INDEX task_open_slug ON task (slug) WHERE state IN ('queued', 'held', 'lost');
CREATE UNIQUE INDEX task_heavy_slot ON task (machine) WHERE state = 'held' AND heavy;
CREATE TABLE lock (
    name TEXT PRIMARY KEY,
    task INTEGER NOT NULL REFERENCES task (id)
);
CREATE TABLE message (
    id     INTEGER PRIMARY KEY AUTOINCREMENT,
    task   INTEGER NOT NULL REFERENCES task (id),
    sender TEXT NOT NULL,
    body   TEXT NOT NULL,
    at     INTEGER NOT NULL
);
CREATE INDEX message_inbox ON message (task, id);
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub id: i64,
    pub name: String,
}

/// One attempt at a task. A newer attempt makes every call with this one a refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lease {
    pub machine: i64,
    pub task: i64,
    pub attempt: i64,
}

#[derive(Debug)]
pub struct Taken {
    pub lease: Lease,
    pub slug: String,
    pub spec: String,
    pub until: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Message {
    pub id: i64,
    pub sender: String,
    pub body: String,
    pub at: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct CheckedIn {
    pub until: i64,
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Failed,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Locked {
    Yes,
    /// The task that has it.
    By(i64),
    /// The lease is over.
    Over,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskRow {
    pub id: i64,
    pub slug: String,
    pub state: String,
    pub attempt: i64,
    pub machine: Option<String>,
    pub lease_until: Option<i64>,
    pub question: Option<String>,
    pub summary: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineRow {
    pub name: String,
    pub tags: Vec<String>,
    pub status: Option<String>,
    pub seen_at: Option<i64>,
    pub revoked: bool,
}

pub struct NewTask<'a> {
    pub slug: &'a str,
    /// What the runner is given; not read here.
    pub spec: &'a str,
    /// Tags a machine must all have.
    pub needs: &'a [&'a str],
    /// Takes its machine's one slot for rareicon, rentearth and unreal builds.
    pub heavy: bool,
}

pub struct Tasks {
    store: Arc<Store>,
}

impl Tasks {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }

    async fn write<T>(&self, now: i64, f: impl AsyncFnOnce(&EmbedDb) -> Result<T>) -> Result<T> {
        self.store
            .tx(async |db| {
                expire(db, now).await?;
                f(db).await
            })
            .await
    }

    /// The machine's key, shown once; only its hash is kept. `None` for a name in use.
    pub async fn add_machine(&self, name: &str, tags: &[&str], now: i64) -> Result<Option<String>> {
        let key = format!(
            "kbvem_{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let added = self
            .write(now, async |db| {
                db.execute(
                    "INSERT INTO machine (name, key_hash, tags) VALUES (?1, ?2, ?3)
                     ON CONFLICT (name) DO NOTHING",
                    (name, hash(&key), json(tags)),
                )
                .await
            })
            .await?;
        Ok((added == 1).then_some(key))
    }

    /// Its key stops working and what it holds is lost at once.
    pub async fn revoke_machine(&self, name: &str, now: i64) -> Result<bool> {
        self.write(now, async |db| {
            let revoked = db
                .execute(
                    "UPDATE machine SET revoked = 1 WHERE name = ?1 AND NOT revoked",
                    (name,),
                )
                .await?;
            db.execute(
                "UPDATE task SET lease_until = 0 WHERE state = 'held'
                 AND machine = (SELECT id FROM machine WHERE name = ?1)",
                (name,),
            )
            .await?;
            expire(db, now).await?;
            Ok(revoked == 1)
        })
        .await
    }

    pub async fn machine(&self, key: &str) -> Result<Option<Machine>> {
        let db = self.store.read().await;
        Ok(db
            .query_one(
                "SELECT id, name FROM machine WHERE key_hash = ?1 AND NOT revoked",
                (hash(key),),
            )
            .await?
            .map(|r| Machine {
                id: int(&r, 0),
                name: text(&r, 1),
            }))
    }

    /// Every machine, by name.
    pub async fn machines(&self) -> Result<Vec<MachineRow>> {
        let db = self.store.read().await;
        Ok(db
            .query_rows(
                "SELECT name, tags, status, seen_at, revoked FROM machine ORDER BY name",
                (),
            )
            .await?
            .iter()
            .map(|r| MachineRow {
                name: text(r, 0),
                tags: serde_json::from_str(&text(r, 1)).unwrap_or_default(),
                status: opt_text(r, 2),
                seen_at: opt_int(r, 3),
                revoked: int(r, 4) != 0,
            })
            .collect())
    }

    /// What a runner holding no task is doing, for the board.
    pub async fn report(&self, machine: i64, status: &str, now: i64) -> Result<()> {
        self.write(now, async |db| {
            db.execute(
                "UPDATE machine SET seen_at = ?2, status = ?3 WHERE id = ?1",
                (machine, now, status),
            )
            .await?;
            Ok(())
        })
        .await
    }

    /// The task's id, or `None` while another with this slug is open.
    pub async fn add(&self, new: &NewTask<'_>, now: i64) -> Result<Option<i64>> {
        self.write(now, async |db| {
            Ok(db
                .query_one(
                    "INSERT INTO task (slug, spec, needs, heavy, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5)
                     ON CONFLICT DO NOTHING RETURNING id",
                    (new.slug, new.spec, json(new.needs), new.heavy, now),
                )
                .await?
                .map(|r| int(&r, 0)))
        })
        .await
    }

    /// The oldest queued task this machine can do, now leased to it.
    pub async fn take(&self, machine: i64, now: i64) -> Result<Option<Taken>> {
        let until = now + LEASE_SECS;
        self.write(now, async |db| {
            db.execute("UPDATE machine SET seen_at = ?2 WHERE id = ?1", (machine, now))
                .await?;
            Ok(db
                .query_one(
                    "UPDATE task SET state = 'held', attempt = attempt + 1, machine = ?1,
                            lease_until = ?2, question = NULL, summary = NULL, updated_at = ?3
                     WHERE id = (
                         SELECT t.id FROM task t JOIN machine m ON m.id = ?1 AND NOT m.revoked
                         WHERE t.state = 'queued'
                           AND NOT EXISTS (SELECT 1 FROM json_each(t.needs) n
                                           WHERE n.value NOT IN (SELECT value FROM json_each(m.tags)))
                           AND NOT (t.heavy AND EXISTS (SELECT 1 FROM task h WHERE h.machine = ?1
                                                        AND h.state = 'held' AND h.heavy))
                         ORDER BY t.id LIMIT 1)
                     RETURNING id, attempt, slug, spec",
                    (machine, until, now),
                )
                .await?
                .map(|r| Taken {
                    lease: Lease {
                        machine,
                        task: int(&r, 0),
                        attempt: int(&r, 1),
                    },
                    slug: text(&r, 2),
                    spec: text(&r, 3),
                    until,
                }))
        })
        .await
    }

    /// Renews the lease and returns messages past `seen`; `None` once the lease is
    /// over, when the runner stops. An answer lost on the way is read again by the same `seen`.
    pub async fn check_in(
        &self,
        lease: Lease,
        seen: i64,
        status: Option<&str>,
        now: i64,
    ) -> Result<Option<CheckedIn>> {
        let until = now + LEASE_SECS;
        self.write(now, async |db| {
            db.execute(
                "UPDATE machine SET seen_at = ?2, status = COALESCE(?3, status) WHERE id = ?1",
                (lease.machine, now, status),
            )
            .await?;
            if !held(db, lease).await? {
                return Ok(None);
            }
            db.execute(
                "UPDATE task SET lease_until = ?2 WHERE id = ?1",
                (lease.task, until),
            )
            .await?;
            Ok(Some(CheckedIn {
                until,
                messages: messages(db, lease.task, seen).await?,
            }))
        })
        .await
    }

    /// Asks the owner; the task stays held, and the next message to it is the answer.
    pub async fn ask(&self, lease: Lease, question: &str, now: i64) -> Result<bool> {
        self.write(now, async |db| {
            Ok(held(db, lease).await?
                && db
                    .execute(
                        "UPDATE task SET question = ?2, updated_at = ?3 WHERE id = ?1",
                        (lease.task, question, now),
                    )
                    .await?
                    == 1)
        })
        .await
    }

    /// False for a lease that is over, whose result is dropped.
    pub async fn finish(
        &self,
        lease: Lease,
        outcome: Outcome,
        summary: &str,
        now: i64,
    ) -> Result<bool> {
        let state = match outcome {
            Outcome::Done => "done",
            Outcome::Failed => "failed",
        };
        self.write(now, async |db| {
            Ok(held(db, lease).await? && close(db, lease.task, state, summary, now).await?)
        })
        .await
    }

    /// Ends an open task; its runner learns at its next check-in.
    pub async fn cancel(&self, task: i64, why: &str, now: i64) -> Result<bool> {
        self.write(now, async |db| close(db, task, "failed", why, now).await)
            .await
    }

    /// Queues a lost or failed task again. False while another with its slug is open.
    pub async fn requeue(&self, task: i64, now: i64) -> Result<bool> {
        self.write(now, async |db| {
            Ok(db
                .execute(
                    "UPDATE OR IGNORE task SET state = 'queued', machine = NULL, updated_at = ?2
                     WHERE id = ?1 AND state IN ('lost', 'failed')",
                    (task, now),
                )
                .await?
                == 1)
        })
        .await
    }

    /// Taking a lock already held by this task succeeds.
    pub async fn lock(&self, lease: Lease, name: &str, now: i64) -> Result<Locked> {
        self.write(now, async |db| {
            if !held(db, lease).await? {
                return Ok(Locked::Over);
            }
            db.execute(
                "INSERT INTO lock (name, task) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                (name, lease.task),
            )
            .await?;
            let by = db
                .query_one("SELECT task FROM lock WHERE name = ?1", (name,))
                .await?
                .map_or(0, |r| int(&r, 0));
            Ok(if by == lease.task {
                Locked::Yes
            } else {
                Locked::By(by)
            })
        })
        .await
    }

    pub async fn unlock(&self, lease: Lease, name: &str, now: i64) -> Result<bool> {
        self.write(now, async |db| {
            Ok(held(db, lease).await?
                && db
                    .execute(
                        "DELETE FROM lock WHERE name = ?1 AND task = ?2",
                        (name, lease.task),
                    )
                    .await?
                    == 1)
        })
        .await
    }

    /// Leaves a message for an open task and clears its question.
    pub async fn say(&self, task: i64, sender: &str, body: &str, now: i64) -> Result<bool> {
        self.write(now, async |db| {
            let open = db
                .execute(
                    "UPDATE task SET question = NULL, updated_at = ?2
                     WHERE id = ?1 AND state IN ('queued', 'held', 'lost')",
                    (task, now),
                )
                .await?;
            if open == 1 {
                db.execute(
                    "INSERT INTO message (task, sender, body, at) VALUES (?1, ?2, ?3, ?4)",
                    (task, sender, body, now),
                )
                .await?;
            }
            Ok(open == 1)
        })
        .await
    }

    /// Newest first.
    pub async fn list(&self, limit: u32, now: i64) -> Result<Vec<TaskRow>> {
        self.write(now, async |db| {
            Ok(db
                .query_rows(
                    "SELECT t.id, t.slug, t.state, t.attempt, m.name, t.lease_until, t.question,
                            t.summary, t.updated_at
                     FROM task t LEFT JOIN machine m ON m.id = t.machine
                     ORDER BY t.id DESC LIMIT ?1",
                    (limit,),
                )
                .await?
                .iter()
                .map(|r| TaskRow {
                    id: int(r, 0),
                    slug: text(r, 1),
                    state: text(r, 2),
                    attempt: int(r, 3),
                    machine: opt_text(r, 4),
                    lease_until: opt_int(r, 5),
                    question: opt_text(r, 6),
                    summary: opt_text(r, 7),
                    updated_at: int(r, 8),
                })
                .collect())
        })
        .await
    }
}

async fn expire(db: &EmbedDb, now: i64) -> Result<()> {
    db.execute(
        "UPDATE task SET state = 'lost', lease_until = NULL, updated_at = ?1
         WHERE state = 'held' AND lease_until <= ?1",
        (now,),
    )
    .await?;
    db.execute(
        "DELETE FROM lock WHERE task IN (SELECT id FROM task WHERE state <> 'held')",
        (),
    )
    .await?;
    Ok(())
}

async fn held(db: &EmbedDb, lease: Lease) -> Result<bool> {
    exists(
        db,
        "SELECT EXISTS (SELECT 1 FROM task WHERE id = ?1 AND attempt = ?2 AND machine = ?3
                        AND state = 'held')",
        (lease.task, lease.attempt, lease.machine),
    )
    .await
}

async fn close(db: &EmbedDb, task: i64, state: &str, summary: &str, now: i64) -> Result<bool> {
    let closed = db
        .execute(
            "UPDATE task SET state = ?2, summary = ?3, lease_until = NULL, question = NULL,
                    updated_at = ?4
             WHERE id = ?1 AND state IN ('queued', 'held', 'lost')",
            (task, state, summary, now),
        )
        .await?;
    db.execute("DELETE FROM lock WHERE task = ?1", (task,))
        .await?;
    Ok(closed == 1)
}

async fn messages(db: &EmbedDb, task: i64, seen: i64) -> Result<Vec<Message>> {
    Ok(db
        .query_rows(
            "SELECT id, sender, body, at FROM message WHERE task = ?1 AND id > ?2 ORDER BY id",
            (task, seen),
        )
        .await?
        .iter()
        .map(message)
        .collect())
}

fn message(r: &EmbedRow) -> Message {
    Message {
        id: int(r, 0),
        sender: text(r, 1),
        body: text(r, 2),
        at: int(r, 3),
    }
}

fn json(list: &[&str]) -> String {
    serde_json::Value::from(list).to_string()
}

/// Plain SHA-256: the key is 244 random bits, so there is nothing to guess.
fn hash(key: &str) -> String {
    hex::encode(Sha256::digest(key.as_bytes()))
}

#[cfg(test)]
mod tests;
