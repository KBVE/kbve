//! `timestamptz` columns as `jiff::Timestamp`, through diesel's raw microsecond form.

use diesel::deserialize::{self, FromSql};
use diesel::pg::data_types::PgTimestamp;
use diesel::pg::{Pg, PgValue};
use diesel::sql_types::{Nullable, Timestamptz};
use jiff::Timestamp;

/// Microseconds from the Unix epoch to the Postgres epoch, 2000-01-01T00:00:00Z.
const PG_EPOCH_MICROS: i64 = 946_684_800_000_000;

pub fn to_pg(ts: Timestamp) -> PgTimestamp {
    let micros = ts.as_microsecond();
    PgTimestamp(micros - PG_EPOCH_MICROS)
}

pub fn from_pg(pg: PgTimestamp) -> deserialize::Result<Timestamp> {
    let micros =
        pg.0.checked_add(PG_EPOCH_MICROS)
            .ok_or("timestamptz out of range")?;
    Ok(Timestamp::from_microsecond(micros)?)
}

/// Read side of a `Timestamptz` column: `#[diesel(deserialize_as = Ts)]`.
#[derive(Debug, Clone, Copy)]
pub struct Ts(pub Timestamp);

impl FromSql<Timestamptz, Pg> for Ts {
    fn from_sql(value: PgValue<'_>) -> deserialize::Result<Self> {
        from_pg(<PgTimestamp as FromSql<Timestamptz, Pg>>::from_sql(value)?).map(Ts)
    }
}

impl From<Ts> for Timestamp {
    fn from(ts: Ts) -> Self {
        ts.0
    }
}

/// Read side of a `Nullable<Timestamptz>` column.
#[derive(Debug, Clone, Copy)]
pub struct NullableTs(pub Option<Timestamp>);

impl FromSql<Nullable<Timestamptz>, Pg> for NullableTs {
    fn from_sql(value: PgValue<'_>) -> deserialize::Result<Self> {
        Ts::from_sql(value).map(|ts| NullableTs(Some(ts.0)))
    }

    fn from_nullable_sql(value: Option<PgValue<'_>>) -> deserialize::Result<Self> {
        match value {
            Some(v) => Self::from_sql(v),
            None => Ok(NullableTs(None)),
        }
    }
}

impl From<NullableTs> for Option<Timestamp> {
    fn from(ts: NullableTs) -> Self {
        ts.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pg_epoch_is_zero() {
        let epoch: Timestamp = "2000-01-01T00:00:00Z".parse().unwrap();
        assert_eq!(to_pg(epoch).0, 0);
        assert_eq!(from_pg(PgTimestamp(0)).unwrap(), epoch);
    }

    #[test]
    fn micros_round_trip() {
        let ts: Timestamp = "2026-11-26T12:00:00.123456Z".parse().unwrap();
        assert_eq!(from_pg(to_pg(ts)).unwrap(), ts);
    }

    #[test]
    fn pre_unix_epoch_and_timezone_offsets_preserve_the_instant() {
        let ts: Timestamp = "1970-01-01T00:59:59.999999+01:00".parse().unwrap();
        assert_eq!(to_pg(ts).0, -946_684_800_000_001);
        assert_eq!(from_pg(PgTimestamp(-946_684_800_000_001)).unwrap(), ts);
    }

    #[test]
    fn sql_null_stays_absent() {
        let value = NullableTs::from_nullable_sql(None).unwrap();
        assert_eq!(Option::<Timestamp>::from(value), None);
    }

    #[test]
    fn infinity_is_an_error() {
        assert!(from_pg(PgTimestamp(i64::MIN)).is_err());
        assert!(from_pg(PgTimestamp(i64::MAX)).is_err());
    }
}
