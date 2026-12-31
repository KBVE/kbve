//! How the doors of the barrows stand.

use kbve_proto::kbve::chuckrpg::v1::ZoneGate;

/// How far from a door the one who tells of it may be, metres: those who go
/// with a player open doors too.
const REACH: f32 = 60.0;

pub struct Gates {
    all: Vec<([f32; 2], i32)>,
}

impl Default for Gates {
    fn default() -> Self {
        let at: Vec<[f32; 2]> = serde_json::from_str(include_str!("gates.json"))
            .expect("gates.json is baked by bake/valley.mjs");
        Self {
            all: at.into_iter().map(|at| (at, 0)).collect(),
        }
    }
}

impl Gates {
    /// Moves a door for one who stands at `foot`, and returns how it stands
    /// then: as it was, if they are too far off.
    pub fn swing(&mut self, [x, _, z]: [f32; 3], gate: &ZoneGate) -> Option<ZoneGate> {
        let (at, swung) = self.all.get_mut(gate.gate as usize)?;
        if (at[0] - x).hypot(at[1] - z) <= REACH {
            *swung = gate.swung.signum();
        }
        Some(ZoneGate {
            gate: gate.gate,
            swung: *swung,
        })
    }

    pub fn open(&self) -> Vec<ZoneGate> {
        (0..)
            .zip(&self.all)
            .filter(|(_, (_, swung))| *swung != 0)
            .map(|(gate, &(_, swung))| ZoneGate { gate, swung })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_door_moves_for_those_near_it_and_no_others() {
        let mut gates = Gates::default();
        let ([x, z], _) = gates.all[1];
        let to = |gate, swung| ZoneGate { gate, swung };
        assert_eq!(gates.swing([x, 0.0, z], &to(1, -7)), Some(to(1, -1)));
        assert_eq!(gates.swing([x + 99.0, 0.0, z], &to(1, 0)), Some(to(1, -1)));
        assert_eq!(gates.swing([x, 0.0, z], &to(99, 1)), None);
        assert_eq!(gates.open(), [to(1, -1)]);
        gates.swing([x, 0.0, z], &to(1, 0));
        assert_eq!(gates.open(), []);
    }
}
