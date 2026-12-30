//! Times on the wire and in tokio-postgres rows, as `jiff::Timestamp`.

use std::error::Error;
use std::time::SystemTime;

use jedi::state::pg::tokio_postgres::types::{FromSql, IsNull, ToSql, Type, to_sql_checked};
use jiff::Timestamp;

type BoxError = Box<dyn Error + Sync + Send>;

/// The wire form clients already hold and send back as cursors: `+00:00`, and
/// fractional digits in groups of three, dropped when zero.
pub(crate) fn rfc3339(ts: Timestamp) -> String {
    let ns = ts.subsec_nanosecond();
    let z = if ns == 0 {
        format!("{ts:.0}")
    } else if ns % 1_000_000 == 0 {
        format!("{ts:.3}")
    } else if ns % 1_000 == 0 {
        format!("{ts:.6}")
    } else {
        format!("{ts:.9}")
    };
    format!("{}+00:00", z.strip_suffix('Z').unwrap_or(&z))
}

/// A `timestamptz` column or parameter. postgres-types has no jiff 1 support,
/// so this goes through `SystemTime`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PgTs(pub Timestamp);

impl<'a> FromSql<'a> for PgTs {
    fn from_sql(ty: &Type, raw: &'a [u8]) -> Result<Self, BoxError> {
        Ok(PgTs(Timestamp::try_from(SystemTime::from_sql(ty, raw)?)?))
    }

    fn accepts(ty: &Type) -> bool {
        *ty == Type::TIMESTAMPTZ
    }
}

impl ToSql for PgTs {
    fn to_sql(&self, ty: &Type, out: &mut bytes::BytesMut) -> Result<IsNull, BoxError> {
        SystemTime::try_from(self.0)?.to_sql(ty, out)
    }

    fn accepts(ty: &Type) -> bool {
        *ty == Type::TIMESTAMPTZ
    }

    to_sql_checked!();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    #[test]
    fn the_wire_form_is_unchanged() {
        for (input, out) in [
            (
                "2026-11-26T12:00:00.123456Z",
                "2026-11-26T12:00:00.123456+00:00",
            ),
            ("2026-11-26T12:00:00Z", "2026-11-26T12:00:00+00:00"),
            ("2026-11-26T12:00:00.5Z", "2026-11-26T12:00:00.500+00:00"),
            (
                "2026-11-26T12:00:00.12345Z",
                "2026-11-26T12:00:00.123450+00:00",
            ),
            (
                "2026-11-26T12:00:00.000000001Z",
                "2026-11-26T12:00:00.000000001+00:00",
            ),
            (
                "2026-11-26T07:00:00.123456-05:00",
                "2026-11-26T12:00:00.123456+00:00",
            ),
        ] {
            assert_eq!(rfc3339(ts(input)), out, "{input}");
        }
    }

    #[test]
    fn a_cursor_round_trips() {
        let t = ts("2026-11-26T12:00:00.123456Z");
        assert_eq!(ts(&rfc3339(t)), t);
    }

    #[test]
    fn a_column_round_trips() {
        let t = PgTs(ts("2026-11-26T12:00:00.123456Z"));
        let mut buf = bytes::BytesMut::new();
        t.to_sql(&Type::TIMESTAMPTZ, &mut buf).unwrap();
        assert_eq!(PgTs::from_sql(&Type::TIMESTAMPTZ, &buf).unwrap(), t);
    }
}
