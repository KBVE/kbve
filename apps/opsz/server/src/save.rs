use std::error::Error;
use std::fs;
use std::path::Path;

use embeddb::EmbedDb;
use simgrid::SavedPlayer;
use tokio::sync::mpsc;

type Fault = Box<dyn Error + Send + Sync>;

pub struct SaveDb {
    db: EmbedDb,
    seed: u64,
}

impl SaveDb {
    pub async fn open(path: &Path, requested_seed: Option<u64>) -> Result<Self, Fault> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let db = EmbedDb::open(path).await?;
        db.execute(
            "CREATE TABLE IF NOT EXISTS world (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                seed TEXT NOT NULL
            )",
            (),
        )
        .await?;
        db.execute(
            "CREATE TABLE IF NOT EXISTS characters (
                username TEXT PRIMARY KEY,
                version INTEGER NOT NULL,
                state TEXT NOT NULL
            )",
            (),
        )
        .await?;
        let existing = db
            .query_one("SELECT seed FROM world WHERE id = 1", ())
            .await?;
        let seed = match existing {
            Some(row) => {
                let stored = row
                    .as_str(0)
                    .ok_or_else(|| std::io::Error::other("stored world seed is not text"))?;
                let seed: u64 = stored.parse()?;
                if requested_seed.is_some_and(|requested| requested != seed) {
                    return Err(std::io::Error::other(
                        "OPSZ_SEED differs from the seed stored in OPSZ_DB_PATH",
                    )
                    .into());
                }
                seed
            }
            None => {
                let seed = requested_seed.unwrap_or(0x2E7A);
                db.execute(
                    "INSERT INTO world (id, seed) VALUES (1, ?1)",
                    (seed.to_string(),),
                )
                .await?;
                seed
            }
        };
        Ok(Self { db, seed })
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub async fn load_all(&self) -> Result<Vec<(String, SavedPlayer)>, Fault> {
        let rows = self
            .db
            .query_rows("SELECT username, version, state FROM characters", ())
            .await?;
        let mut players = Vec::with_capacity(rows.len());
        for row in rows {
            let name = row
                .as_str(0)
                .ok_or_else(|| std::io::Error::other("stored username is not text"))?;
            let version = row
                .as_i64(1)
                .ok_or_else(|| std::io::Error::other("stored save version is not an integer"))?;
            let state = row
                .as_str(2)
                .ok_or_else(|| std::io::Error::other("stored character state is not text"))?;
            if version != 1 {
                return Err(std::io::Error::other(format!(
                    "unsupported save version {version} for {name}"
                ))
                .into());
            }
            players.push((name.to_string(), serde_json::from_str(state)?));
        }
        Ok(players)
    }

    async fn save(&self, name: &str, player: &SavedPlayer) -> Result<(), Fault> {
        let state = serde_json::to_string(player)?;
        self.db
            .execute(
                "INSERT INTO characters (username, version, state) VALUES (?1, 1, ?2)
                 ON CONFLICT(username) DO UPDATE SET version = 1, state = excluded.state",
                (name, state.as_str()),
            )
            .await?;
        Ok(())
    }

    pub async fn write_from(
        self,
        mut rx: mpsc::Receiver<(String, SavedPlayer)>,
    ) -> Result<(), Fault> {
        while let Some((name, player)) = rx.recv().await {
            self.save(&name, &player).await?;
        }
        self.db.close().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn saved_character_and_seed_survive_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/opsz.sqlite3");
        let db = SaveDb::open(&path, Some(77)).await.unwrap();
        let player = SavedPlayer {
            hp: 41,
            xp: 12,
            ..SavedPlayer::default()
        };
        let (tx, rx) = mpsc::channel(8);
        let writer = tokio::spawn(db.write_from(rx));
        tx.send(("Ada".into(), player)).await.unwrap();
        tx.send((
            "Ada".into(),
            SavedPlayer {
                hp: 35,
                xp: 12,
                ..SavedPlayer::default()
            },
        ))
        .await
        .unwrap();
        drop(tx);
        writer.await.unwrap().unwrap();

        let reopened = SaveDb::open(&path, None).await.unwrap();
        assert_eq!(reopened.seed(), 77);
        let players = reopened.load_all().await.unwrap();
        assert_eq!(players.len(), 1);
        assert_eq!(players[0].0, "Ada");
        assert_eq!(players[0].1.hp, 35);
        assert_eq!(players[0].1.xp, 12);
        assert!(SaveDb::open(&path, Some(78)).await.is_err());
    }
}
