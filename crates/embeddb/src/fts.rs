//! Full-text search over Turso's `USING fts` index, for files opened with `full_text`.

use crate::{EmbedDb, EmbedError, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct FtsHit {
    pub rowid: i64,
    /// BM25 score; 0 for a hit found only by the substring fallback.
    pub score: f64,
}

const MAX_TERMS: usize = 32;

/// Free text as an FTS query: each word quoted, so `:`, `(`, `-` and `AND` are
/// searched as text rather than parsed as query syntax. None when no word remains.
pub fn fts_terms(text: &str) -> Option<String> {
    let mut words: Vec<String> = Vec::new();
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        let word = word.to_lowercase();
        if !words.contains(&word) {
            words.push(word);
        }
        if words.len() == MAX_TERMS {
            break;
        }
    }
    (!words.is_empty()).then(|| {
        words
            .iter()
            .map(|w| format!("\"{w}\""))
            .collect::<Vec<_>>()
            .join(" ")
    })
}

fn ident(name: &str) -> Result<&str> {
    let mut chars = name.chars();
    let ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(name)
    } else {
        Err(EmbedError::Identifier(name.to_string()))
    }
}

fn column_list(columns: &[&str]) -> Result<String> {
    if columns.is_empty() {
        return Err(EmbedError::Identifier("no columns".into()));
    }
    Ok(columns
        .iter()
        .map(|c| ident(c))
        .collect::<Result<Vec<_>>>()?
        .join(", "))
}

fn like_pattern(text: &str) -> String {
    let mut out = String::from("%");
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

impl EmbedDb {
    /// Indexes `columns` of `table` for full-text search, as `{table}_fts`.
    pub async fn fts_index(&self, table: &str, columns: &[&str]) -> Result<()> {
        let table = ident(table)?;
        let sql = format!(
            "CREATE INDEX IF NOT EXISTS {table}_fts ON {table} USING fts ({})",
            column_list(columns)?
        );
        self.execute(&sql, ()).await.map(|_| ())
    }

    /// The rows of `table` that best match `text` in `columns`, by BM25. When no
    /// word matches, falls back to rows holding `text` as a substring, so a part
    /// of a word or a path still finds something.
    pub async fn fts_search(
        &self,
        table: &str,
        columns: &[&str],
        text: &str,
        limit: u32,
    ) -> Result<Vec<FtsHit>> {
        let table = ident(table)?;
        let cols = column_list(columns)?;
        let limit = i64::from(limit.max(1));
        if let Some(query) = fts_terms(text) {
            let sql = format!(
                "SELECT rowid, fts_score({cols}, ?1) AS score FROM {table} \
                 WHERE fts_match({cols}, ?1) ORDER BY score DESC LIMIT ?2"
            );
            let hits = self.hits(&sql, (query, limit)).await?;
            if !hits.is_empty() {
                return Ok(hits);
            }
        }
        let needle = text.trim();
        if needle.is_empty() {
            return Ok(Vec::new());
        }
        let any = columns
            .iter()
            .map(|c| format!("{c} LIKE ?1 ESCAPE '\\'"))
            .collect::<Vec<_>>()
            .join(" OR ");
        let sql = format!("SELECT rowid, 0.0 FROM {table} WHERE {any} LIMIT ?2");
        self.hits(&sql, (like_pattern(needle), limit)).await
    }

    async fn hits(&self, sql: &str, params: impl turso::IntoParams) -> Result<Vec<FtsHit>> {
        let rows = self.query(sql, params).await?;
        Ok(rows
            .rows
            .iter()
            .filter_map(|r| {
                Some(FtsHit {
                    rowid: r.as_i64(0)?,
                    score: r.as_f64(1).unwrap_or(0.0),
                })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_are_quoted_words_never_syntax() {
        assert_eq!(
            fts_terms("src/lib.rs:42 AND feat(rareicon)").as_deref(),
            Some("\"src\" \"lib\" \"rs\" \"42\" \"and\" \"feat\" \"rareicon\"")
        );
        assert_eq!(fts_terms("  -- :: ").as_deref(), None);
        assert_eq!(fts_terms("Walk walk WALK").as_deref(), Some("\"walk\""));
        assert_eq!(fts_terms(&"w ".repeat(10)).as_deref(), Some("\"w\""));
    }

    #[test]
    fn identifiers_and_like_patterns_are_safe() {
        assert!(ident("chunks").is_ok() && ident("_c1").is_ok());
        assert!(ident("1x").is_err() && ident("a;drop").is_err() && ident("").is_err());
        assert_eq!(like_pattern("50%_a\\b"), "%50\\%\\_a\\\\b%");
    }
}
