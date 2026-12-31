//! The way out that an altar below sells: a deed that is let through only where one may go.

use kbve_proto::kbve::chuckrpg::v1::{ZoneDeed, ZoneDeedKind};

use crate::live::Afoot;
use crate::sheet::altar_fee;

/// Who such a deed is done by, as `ALTAR` in src/altar.ts.
const BY: &str = "altar";

pub fn asked(deed: &ZoneDeed) -> bool {
    deed.kind() == ZoneDeedKind::Used && deed.by == BY
}

/// Why someone may not go out from where and as they are, if so.
pub fn denies(deed: &ZoneDeed, afoot: &Afoot) -> Option<&'static str> {
    let fee = -i64::from(altar_fee());
    let paid = matches!(&deed.changes[..], [c] if c.r#ref == "coin" && i64::from(c.by) == fee);
    if !(paid && deed.from.is_none()) {
        Some("an altar is paid otherwise")
    } else if !afoot.place.is_some_and(|at| at.below) {
        Some("there is no altar there")
    } else if afoot.down {
        Some("an altar takes nobody out who is dead")
    } else if afoot.fights {
        Some("an altar takes nobody out of a fight")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::Place;
    use kbve_proto::kbve::chuckrpg::v1::ZoneChange;

    fn pays(by: i32) -> ZoneDeed {
        ZoneDeed {
            seq: 1,
            kind: ZoneDeedKind::Used.into(),
            by: BY.into(),
            changes: vec![ZoneChange {
                r#ref: "coin".into(),
                by,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn only_the_living_below_who_fight_nobody_and_pay_all_of_it_may_go() {
        let place = Some(Place {
            below: true,
            ..Place::default()
        });
        let calm = Afoot {
            place,
            ..Afoot::default()
        };
        assert!(asked(&pays(-50)));
        assert_eq!(denies(&pays(-50), &calm), None);
        for by in [-49, -51, 50, i32::MIN] {
            assert!(denies(&pays(by), &calm).is_some(), "{by}");
        }
        let odd = [
            Afoot::default(),
            Afoot {
                place: Some(Place::default()),
                ..Afoot::default()
            },
            Afoot {
                down: true,
                ..calm.clone()
            },
            Afoot {
                fights: true,
                ..calm.clone()
            },
        ];
        for afoot in odd {
            assert!(denies(&pays(-50), &afoot).is_some(), "{afoot:?}");
        }
    }
}
