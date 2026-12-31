//! What moves in a face that is held: when its lids come down, and the shape
//! its mouth makes for what is being said. `bake/held.py` draws both.

/// Seconds a picture is up, as `bake/perform.py` acts.
pub const TICK: f32 = 1.0 / 12.0;
/// Letters a second a line is spoken at, whatever it is typed at.
pub const SPOKEN: f32 = 17.0;
/// Seconds from one blink to the next: at least, and how many more it may be.
const OPEN: (f32, f32) = (2.2, 3.2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lids {
    Half,
    Shut,
}

impl Lids {
    /// What each is drawn as.
    pub const NAMES: [&'static str; 2] = ["half", "shut"];
    const BLINK: [Self; 3] = [Self::Half, Self::Shut, Self::Half];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouth {
    A,
    E,
    O,
    M,
}

impl Mouth {
    pub const NAMES: [&'static str; 4] = ["a", "e", "o", "m"];

    fn of(letter: char) -> Option<Self> {
        Some(match letter.to_lowercase().next()? {
            'a' | 'á' | 'à' | 'â' | 'ã' | 'ä' => Self::A,
            'e' | 'é' | 'è' | 'ê' | 'i' | 'í' | 'y' => Self::E,
            'o' | 'ó' | 'ô' | 'õ' | 'ö' | 'u' | 'ú' | 'ü' | 'w' | '0' => Self::O,
            'm' | 'b' | 'p' | 'f' | 'v' => Self::M,
            _ => return None,
        })
    }

    /// The shape made `spoken` letters into a line, two letters to a shape;
    /// none between words and once it has been said.
    pub fn saying(line: &str, spoken: f32) -> Option<Self> {
        let at = spoken.max(0.0) as usize / 2 * 2;
        let mut pair = line.chars().skip(at).take(2);
        let (first, next) = (pair.next()?, pair.next());
        if !first.is_alphanumeric() {
            return None;
        }
        // A script these are not letters of is spoken all the same.
        let other = match first.is_ascii() {
            true => Self::E,
            false => [Self::A, Self::E, Self::O][first as usize % 3],
        };
        Some(Self::of(first).or_else(|| Self::of(next?)).unwrap_or(other))
    }
}

/// When someone's lids come down, in seconds of their own.
#[derive(Clone, Debug)]
pub struct Blinks {
    next: f32,
    made: u32,
    seed: f32,
}

impl Blinks {
    /// Nobody blinks in time with anybody else.
    pub fn of(who: &str) -> Self {
        let sum = who
            .bytes()
            .fold(0_u32, |sum, b| sum.wrapping_mul(31).wrapping_add(b.into()));
        let mut blinks = Self {
            next: 0.0,
            made: 0,
            seed: (sum % 997) as f32 / 997.0,
        };
        blinks.put_off(0.0);
        blinks
    }

    fn put_off(&mut self, from: f32) {
        self.made += 1;
        let more = (self.seed + self.made as f32 * 0.618).fract();
        self.next = from + OPEN.0 + OPEN.1 * more;
    }

    /// A face is changed behind lids already shut.
    pub fn hide(&mut self, now: f32) {
        self.next = now - TICK;
    }

    pub fn tick(&mut self, now: f32) {
        if now >= self.next + TICK * Lids::BLINK.len() as f32 {
            self.put_off(now);
        }
    }

    pub fn lids(&self, now: f32) -> Option<Lids> {
        let into = now - self.next;
        if into < 0.0 {
            return None;
        }
        Lids::BLINK.get((into / TICK) as usize).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lids_come_down_and_up_and_stay_up_a_while() {
        let mut blinks = Blinks::of("lucky");
        let (mut seen, mut shut) = (Vec::new(), 0);
        for n in 0..3600 {
            let now = n as f32 / 60.0;
            blinks.tick(now);
            let lids = blinks.lids(now);
            shut += usize::from(lids.is_some());
            if seen.last() != Some(&lids) {
                seen.push(lids);
            }
        }
        use Lids::{Half, Shut};
        assert_eq!(seen[..4], [None, Some(Half), Some(Shut), Some(Half)]);
        assert!(
            shut < 3600 / 8,
            "open most of a minute, shut {shut} of 3600"
        );
        assert!(seen.len() > 4 * 8, "and blinking all through it");
    }

    #[test]
    fn a_face_changes_behind_shut_lids() {
        let mut blinks = Blinks::of("lucky");
        blinks.hide(7.0);
        assert_eq!(blinks.lids(7.0 + TICK * 0.5), Some(Lids::Shut));
        assert_eq!(blinks.lids(7.0 + TICK * 2.5), None);
    }

    #[test]
    fn a_mouth_follows_a_line_and_shuts_between_its_words_and_after() {
        let shapes: Vec<_> = (0..12)
            .map(|n| Mouth::saying("mama no", n as f32))
            .collect();
        assert_eq!(shapes[0], Some(Mouth::M));
        assert_eq!(shapes[4], None, "between words");
        assert_eq!(shapes[6], Some(Mouth::O));
        assert_eq!(shapes[8], None, "said");
        assert!(Mouth::saying("समय", 0.0).is_some());
        assert_eq!(Mouth::saying("...", 0.0), None);
    }
}
