//! Words that come up on a screen a letter at a time, or decrypted out of
//! noise; after Bevypunk's text animators (MIT/Apache).

use bevy::prelude::*;
use unicode_segmentation::UnicodeSegmentation;

/// The noise a letter not yet decrypted shows, and how often it changes.
const NOISE: &[u8] = b"0123456789ABCDEF#%&*+<>/\\=";
const FLICKERS: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Letters come up one after another.
    Typed,
    /// Every Latin letter shows as noise until its turn; other scripts are
    /// typed, as scrambling them would break their letters.
    Decrypted,
}

/// Words on a `Text` coming up over `secs` after `wait`.
#[derive(Component, Clone, Debug)]
#[require(Text)]
pub struct Reveal {
    words: String,
    how: How,
    secs: f32,
    t: f32,
}

impl Reveal {
    pub fn new(words: impl Into<String>, how: How, secs: f32) -> Self {
        Self {
            words: words.into(),
            how,
            secs: secs.max(0.01),
            t: 0.0,
        }
    }

    pub fn after(mut self, wait: f32) -> Self {
        self.t = -wait;
        self
    }

    fn done(&self) -> bool {
        self.t >= self.secs
    }

    fn shown(&self) -> String {
        shown(
            &self.words,
            self.how,
            (self.t / self.secs).clamp(0.0, 1.0),
            self.t,
        )
    }
}

/// `words` at `progress` of the way in, noise picked by the time `t`.
fn shown(words: &str, how: How, progress: f32, t: f32) -> String {
    let letters: Vec<&str> = words.graphemes(true).collect();
    let ready = (progress * letters.len() as f32).floor() as usize;
    let tick = (t.max(0.0) * FLICKERS) as u32;
    let mut out = String::with_capacity(words.len());
    for (nth, letter) in letters.iter().enumerate() {
        if nth < ready || progress >= 1.0 {
            out.push_str(letter);
            continue;
        }
        match how {
            How::Typed => break,
            How::Decrypted if letter.chars().all(|c| c.is_ascii_whitespace()) => {
                out.push_str(letter)
            }
            How::Decrypted if letter.is_ascii() => {
                out.push(NOISE[noise(nth as u32, tick) % NOISE.len()] as char)
            }
            How::Decrypted => break,
        }
    }
    out
}

fn noise(nth: u32, tick: u32) -> usize {
    let mut x = nth.wrapping_mul(0x9E37_79B9) ^ tick.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    (x ^ (x >> 12)) as usize
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, reveal);
}

fn reveal(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut words: Query<(Entity, &mut Reveal, &mut Text)>,
) {
    let dt = match super::still() {
        true => f32::INFINITY,
        false => time.delta_secs().min(0.1),
    };
    for (entity, mut reveal, mut text) in &mut words {
        reveal.t += dt;
        let now = reveal.shown();
        if text.0 != now {
            text.0 = now;
        }
        if reveal.done() {
            commands.entity(entity).remove::<Reveal>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_words_come_up_a_letter_at_a_time() {
        assert_eq!(shown("PLAY", How::Typed, 0.0, 0.0), "");
        assert_eq!(shown("PLAY", How::Typed, 0.5, 0.0), "PL");
        assert_eq!(shown("PLAY", How::Typed, 1.0, 0.0), "PLAY");
    }

    #[test]
    fn decrypted_words_keep_their_length_and_spaces_until_done() {
        let half = shown("NEW GAME", How::Decrypted, 0.5, 0.3);
        assert_eq!(half.chars().count(), 8);
        assert!(half.starts_with("NEW "));
        assert_eq!(shown("NEW GAME", How::Decrypted, 1.0, 0.3), "NEW GAME");
    }

    #[test]
    fn other_scripts_are_typed_whole_letters_never_scrambled() {
        let hindi = "खेलें";
        let whole: Vec<String> = hindi
            .graphemes(true)
            .scan(String::new(), |cut, letter| {
                cut.push_str(letter);
                Some(cut.clone())
            })
            .collect();
        for step in 0..=10 {
            let part = shown(hindi, How::Decrypted, step as f32 / 10.0, step as f32);
            assert!(
                part.is_empty() || whole.contains(&part),
                "{part:?} ends between letters of {hindi:?}"
            );
        }
        let japanese = shown("あそぶ", How::Decrypted, 0.34, 1.0);
        assert_eq!(japanese, "あ");
    }
}
