//! The road map as it ships: one binary file, points as half-metre deltas.

use crate::geo::{Geo, Plane};

const MAGIC: &[u8; 8] = b"GEOATLS1";
const STEP_M: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Class {
    Freeway,
    Primary,
    Secondary,
    Minor,
    Street,
    /// Inside an apartment complex, behind a shop.
    Lane,
}

impl Class {
    pub const ALL: [Class; 6] = [
        Class::Freeway,
        Class::Primary,
        Class::Secondary,
        Class::Minor,
        Class::Street,
        Class::Lane,
    ];

    pub fn of_highway(tag: &str) -> Option<Class> {
        Some(match tag {
            "motorway" | "motorway_link" | "trunk" | "trunk_link" => Class::Freeway,
            "primary" | "primary_link" => Class::Primary,
            "secondary" | "secondary_link" => Class::Secondary,
            "tertiary" | "tertiary_link" | "unclassified" => Class::Minor,
            "residential" | "living_street" | "road" => Class::Street,
            "service" => Class::Lane,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Road {
    pub class: Class,
    /// Into `Pack::names`; 0 is a road with no name.
    pub name: u32,
    pub points: Vec<[f32; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub origin: Geo,
    pub names: Vec<String>,
    pub roads: Vec<Road>,
}

impl Pack {
    pub fn plane(&self) -> Plane {
        Plane {
            origin: self.origin,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(self.origin.lat.to_le_bytes());
        out.extend(self.origin.lon.to_le_bytes());
        put(&mut out, self.names.len() as u64);
        for n in &self.names {
            put(&mut out, n.len() as u64);
            out.extend(n.as_bytes());
        }
        put(&mut out, self.roads.len() as u64);
        for r in &self.roads {
            out.push(r.class as u8);
            put(&mut out, u64::from(r.name));
            put(&mut out, r.points.len() as u64);
            let mut at = [0i64; 2];
            for p in &r.points {
                for axis in 0..2 {
                    let v = (p[axis] / STEP_M).round() as i64;
                    let d = v - at[axis];
                    put(&mut out, ((d << 1) ^ (d >> 63)) as u64);
                    at[axis] = v;
                }
            }
        }
        out
    }

    /// `None` for anything that is not a whole pack.
    pub fn decode(bytes: &[u8]) -> Option<Pack> {
        let mut r = Reader(bytes);
        if r.take(MAGIC.len())? != MAGIC {
            return None;
        }
        let origin = Geo {
            lat: r.f64()?,
            lon: r.f64()?,
        };
        let count = r.count()?;
        let mut names = Vec::with_capacity(count);
        for _ in 0..count {
            let len = r.count()?;
            names.push(std::str::from_utf8(r.take(len)?).ok()?.to_owned());
        }
        let count = r.count()?;
        let mut roads = Vec::with_capacity(count);
        for _ in 0..count {
            let class = *Class::ALL.get(usize::from(r.take(1)?[0]))?;
            let name = u32::try_from(r.varint()?).ok()?;
            names.get(name as usize)?;
            let len = r.count()?;
            let mut points = Vec::with_capacity(len);
            let mut at = [0i64; 2];
            for _ in 0..len {
                for v in &mut at {
                    *v = v.checked_add(r.signed()?)?;
                }
                points.push([at[0] as f32 * STEP_M, at[1] as f32 * STEP_M]);
            }
            roads.push(Road {
                class,
                name,
                points,
            });
        }
        r.0.is_empty().then_some(Pack {
            origin,
            names,
            roads,
        })
    }
}

pub fn put(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }

    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    pub fn varint(&mut self) -> Option<u64> {
        let mut v = 0;
        for shift in (0..64).step_by(7) {
            let b = self.take(1)?[0];
            v |= u64::from(b & 0x7f) << shift;
            if b < 0x80 {
                return Some(v);
            }
        }
        None
    }

    pub fn signed(&mut self) -> Option<i64> {
        let z = self.varint()?;
        Some((z >> 1) as i64 ^ -((z & 1) as i64))
    }

    /// A length, refused when longer than the bytes left could hold.
    pub fn count(&mut self) -> Option<usize> {
        let n = usize::try_from(self.varint()?).ok()?;
        (n <= self.0.len()).then_some(n)
    }
}

/// Drops points that bend a line by less than `within` metres.
pub fn simplify(points: &[[f32; 2]], within: f32) -> Vec<[f32; 2]> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut todo = vec![(0, points.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let far = (a + 1..b)
            .map(|i| (i, to_segment(points[i], points[a], points[b])))
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, d)) = far
            && d > within
        {
            keep[i] = true;
            todo.extend([(a, i), (i, b)]);
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

pub fn to_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let q = nearest_on(p, a, b);
    (p[0] - q[0]).hypot(p[1] - q[1])
}

pub fn nearest_on(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = d[0] * d[0] + d[1] * d[1];
    if len == 0.0 {
        return a;
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len).clamp(0.0, 1.0);
    [a[0] + d[0] * t, a[1] + d[1] * t]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack() -> Pack {
        Pack {
            origin: Geo {
                lat: 29.76,
                lon: -95.37,
            },
            names: vec![String::new(), "Main St".into()],
            roads: vec![Road {
                class: Class::Primary,
                name: 1,
                points: vec![[0.0, 0.0], [-1200.5, 40_000.0], [3.0, -7.5]],
            }],
        }
    }

    #[test]
    fn a_pack_survives_its_file() {
        assert_eq!(Pack::decode(&pack().encode()), Some(pack()));
    }

    #[test]
    fn a_cut_or_foreign_file_is_refused() {
        let bytes = pack().encode();
        for cut in 0..bytes.len() {
            assert_eq!(Pack::decode(&bytes[..cut]), None, "cut at {cut}");
        }
        assert_eq!(Pack::decode(b"not a map at all, sorry"), None);
    }

    #[test]
    fn simplifying_keeps_corners_and_drops_the_straight() {
        let line = [[0.0, 0.0], [50.0, 0.4], [100.0, 0.0], [100.0, 80.0]];
        assert_eq!(
            simplify(&line, 1.5),
            [[0.0, 0.0], [100.0, 0.0], [100.0, 80.0]]
        );
    }
}
