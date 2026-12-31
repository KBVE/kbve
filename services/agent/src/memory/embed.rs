//! Embeddings from an OpenAI-compatible `/embeddings` endpoint, on the server's own key.

use std::time::Duration;

use serde_json::{Value, json};

use super::Fail;

/// `memory.notes.embedding` is `halfvec(2048)`.
pub const DIMENSIONS: usize = 2048;

pub struct Embedder {
    url: String,
    key: String,
    model: String,
    http: reqwest::Client,
}

impl Embedder {
    pub fn new(url: &str, key: String, model: String) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .expect("reqwest client");
        Self {
            url: format!("{}/embeddings", url.trim_end_matches('/')),
            key,
            model,
            http,
        }
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    /// `text` as a `halfvec` literal.
    pub async fn embed(&self, text: &str) -> Result<String, Fail> {
        let res = self
            .http
            .post(&self.url)
            .bearer_auth(&self.key)
            .json(&json!({
                "model": self.model,
                "input": text,
                "dimensions": DIMENSIONS,
                "encoding_format": "float",
            }))
            .send()
            .await
            .map_err(|e| Fail::embedder(e.without_url()))?;
        let status = res.status();
        if !status.is_success() {
            return Err(Fail::embedder(format_args!("status {status}")));
        }
        let body: Value = res
            .json()
            .await
            .map_err(|e| Fail::embedder(e.without_url()))?;
        let values = body["data"][0]["embedding"]
            .as_array()
            .ok_or_else(|| Fail::embedder("no embedding in the answer"))?;
        let vector: Vec<f64> = values.iter().filter_map(Value::as_f64).collect();
        halfvec(&vector).ok_or_else(|| {
            Fail::embedder(format_args!(
                "{} values, wanted {DIMENSIONS} finite and nonzero",
                values.len()
            ))
        })
    }
}

/// Cosine search needs every value finite, half precision's range, and a
/// vector with length.
fn halfvec(v: &[f64]) -> Option<String> {
    let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    let fits = v.len() == DIMENSIONS && v.iter().all(|x| x.is_finite() && x.abs() <= 65504.0);
    if !fits || norm <= 0.001 {
        return None;
    }
    let parts: Vec<String> = v.iter().map(|x| (*x as f32).to_string()).collect();
    Some(format!("[{}]", parts.join(",")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_usable_vector_is_stored() {
        let mut v = vec![0.0; DIMENSIONS];
        assert!(halfvec(&v).is_none());
        v[3] = 1.0;
        let lit = halfvec(&v).unwrap();
        assert!(lit.starts_with("[0,0,0,1,0"));
        assert_eq!(lit.matches(',').count(), DIMENSIONS - 1);
        assert!(halfvec(&v[..DIMENSIONS - 1]).is_none());
        v[4] = f64::NAN;
        assert!(halfvec(&v).is_none());
        v[4] = 1e6;
        assert!(halfvec(&v).is_none());
    }
}
