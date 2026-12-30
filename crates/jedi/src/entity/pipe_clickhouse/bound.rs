use serde_json::Value;

use crate::error::JediError;
use crate::state::sidecar::ClickHouseConfig;

/// SQL whose `{name:Type}` placeholders are filled from `params`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoundSql {
    pub sql: String,
    pub params: Vec<(&'static str, String)>,
}

impl BoundSql {
    pub async fn select(&self, config: &ClickHouseConfig) -> Result<Vec<Value>, JediError> {
        let params: Vec<(&str, &str)> = self.params.iter().map(|(k, v)| (*k, v.as_str())).collect();
        config.execute_select_params(&self.sql, &params).await
    }
}

impl From<String> for BoundSql {
    fn from(sql: String) -> Self {
        Self {
            sql,
            params: Vec::new(),
        }
    }
}

impl From<&str> for BoundSql {
    fn from(sql: &str) -> Self {
        sql.to_string().into()
    }
}

#[derive(Default)]
pub(super) struct Conditions {
    terms: Vec<String>,
    params: Vec<(&'static str, String)>,
}

impl Conditions {
    pub fn push(&mut self, term: impl Into<String>) {
        self.terms.push(term.into());
    }

    pub fn bind(&mut self, name: &'static str, term: impl Into<String>, value: impl Into<String>) {
        self.push(term);
        self.params.push((name, value.into()));
    }

    /// `column = value`, or nothing when the value is absent or empty.
    pub fn eq(&mut self, column: &'static str, value: Option<&str>) {
        if let Some(v) = value.filter(|v| !v.is_empty()) {
            self.bind(column, format!("{column} = {{{column}:String}}"), v);
        }
    }

    /// Ends in a space, and is empty when there are no terms.
    pub fn where_clause(&self) -> String {
        if self.terms.is_empty() {
            String::new()
        } else {
            format!("WHERE {} ", self.terms.join(" AND "))
        }
    }

    pub fn into_bound(self, sql: String) -> BoundSql {
        BoundSql {
            sql,
            params: self.params,
        }
    }
}

#[cfg(test)]
pub(super) fn bound<'a>(q: &'a BoundSql, name: &str) -> &'a str {
    assert!(
        q.sql.contains(&format!("{{{name}:String}}")),
        "no placeholder for {name}: {}",
        q.sql
    );
    let mut values = q.params.iter().filter(|(n, _)| *n == name);
    let (_, value) = values.next().expect("a bound value");
    assert!(values.next().is_none(), "{name} is bound twice");
    value
}
