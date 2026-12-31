//! What every sound measures, in place of an ear. A WAV of each is written
//! to the folder `SOUND_OUT` names, if it is set.

use super::bank::*;
use super::mix::*;
use super::synth::*;
use bevy::math::Vec3;

fn bank() -> &'static Bank {
    static BANK: std::sync::OnceLock<Bank> = std::sync::OnceLock::new();
    BANK.get_or_init(Bank::make)
}

/// How loud each of `bands` is, between its hertz, by Goertzel at a spread
/// of pitches in it.
fn shares(made: &[f32], bands: &[(f32, f32)]) -> Vec<f32> {
    const WINDOW: usize = 4_096;
    let sums: Vec<f32> = bands
        .iter()
        .map(|(from, to)| {
            let mut sum = 0.0;
            for n in 0..24 {
                let hertz = from * (to / from).powf((n as f32 + 0.5) / 24.0);
                let c = 2.0 * (std::f32::consts::TAU * hertz / RATE as f32).cos();
                for window in made.chunks(WINDOW).take(60) {
                    let (mut a, mut b) = (0.0f32, 0.0f32);
                    for x in window {
                        (a, b) = (x + c * a - b, a);
                    }
                    sum += (a * a + b * b - c * a * b) * hertz;
                }
            }
            sum
        })
        .collect();
    let all: f32 = sums.iter().sum();
    sums.iter().map(|sum| sum / all.max(1e-12)).collect()
}

/// Of the differences between one sample and the next, the furthest out,
/// and the one over the loop's seam.
fn seam(made: &[f32]) -> (f32, f32) {
    let most = made
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    (most, (made[0] - made[made.len() - 1]).abs())
}

fn write(name: &str, made: &[f32], channels: u16) {
    let Some(out) = std::env::var_os("SOUND_OUT") else {
        return;
    };
    let mut bytes = Vec::with_capacity(44 + made.len() * 2);
    let long = (made.len() * 2) as u32;
    bytes.extend(b"RIFF");
    bytes.extend((36 + long).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(channels.to_le_bytes());
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * u32::from(channels) * 2).to_le_bytes());
    bytes.extend((channels * 2).to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(long.to_le_bytes());
    for x in made {
        bytes.extend(((x.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes());
    }
    let path = std::path::Path::new(&out).join(format!("{name}.wav"));
    std::fs::write(path, bytes).unwrap();
}

fn named(it: impl std::fmt::Debug) -> String {
    format!("{it:?}").replace(['(', ')'], "-")
}

#[test]
fn every_bed_goes_round_without_a_seam() {
    for (bed, made) in Bed::ALL.iter().zip(&bank().beds) {
        write(&format!("bed-{}", named(bed)), made, 1);
        assert!(made.iter().all(|x| x.is_finite()), "{bed:?}");
        let (most, over) = seam(made);
        assert!(over <= most, "{bed:?}: {over} over the seam, {most} within");
        assert!(peak(made) <= PEAK + 1e-3, "{bed:?} {}", peak(made));
        let loud = rms(made);
        assert!((BED * 0.8..BED * 1.1).contains(&loud), "{bed:?} {loud}");
        let mean = made.iter().sum::<f32>() / made.len() as f32;
        assert!(mean.abs() < 0.01, "{bed:?} off by {mean}");
        // Half a second either side of the seam as loud as each other.
        let n = samples(0.5);
        let (after, before) = (rms(&made[..n]), rms(&made[made.len() - n..]));
        assert!(
            (0.4..2.5).contains(&(after / before)),
            "{bed:?}: {before} then {after}"
        );
    }
}

#[test]
fn every_sound_begins_and_ends_at_nothing() {
    for (sound, made) in Sound::all().zip(&bank().sounds) {
        assert_eq!(made.len(), sound.plays().made, "{sound:?}");
        for (nth, clip) in made.iter().enumerate() {
            write(&format!("{}{nth}", named(sound)), clip, 1);
            assert!(clip.iter().all(|x| x.is_finite()), "{sound:?}");
            assert!((peak(clip) - PEAK).abs() < 1e-3, "{sound:?}");
            assert_eq!(clip[0], 0.0, "{sound:?}");
            assert!(clip[clip.len() - 1].abs() < 1e-3, "{sound:?}");
            let quiet = rms(&clip[clip.len() - samples(0.01)..]);
            assert!(quiet < 0.02, "{sound:?} cut off at {quiet}");
        }
        for pair in made.windows(2) {
            assert_ne!(pair[0][..], pair[1][..], "{sound:?} is made twice alike");
        }
    }
}

#[test]
fn each_sound_has_a_place_of_its_own() {
    let mut seen: Vec<usize> = Sound::all().map(Sound::index).collect();
    assert_eq!(seen, (0..Sound::COUNT).collect::<Vec<_>>());
    seen.dedup();
    assert_eq!(seen.len(), bank().sounds.len());
}

/// Where each bed's loudness lies: under 250 Hz, to 2 kHz, and over.
#[test]
fn every_bed_is_pitched_as_it_should_be() {
    const BANDS: [(f32, f32); 3] = [(30.0, 250.0), (250.0, 2_000.0), (2_000.0, 12_000.0)];
    let of = |bed: Bed| shares(&bank().beds[bed as usize], &BANDS);
    for bed in Bed::ALL {
        println!("{bed:?} {:.2?}", of(bed));
    }
    assert!(of(Bed::WindLow)[0] > 0.6);
    assert!(of(Bed::WindBody)[1] > 0.6);
    assert!(of(Bed::WindHigh)[0] < 0.05);
    assert!(of(Bed::EngineRumble)[0] > 0.5);
    assert!(of(Bed::EngineRoar)[1] > 0.5);
    for bed in [Bed::Rain, Bed::Downpour] {
        let [low, mid, high] = of(bed)[..] else {
            unreachable!()
        };
        assert!(
            low < 0.3 && mid > 0.6 && high < 0.05,
            "{bed:?} {low} {mid} {high}"
        );
    }
    assert!(of(Bed::City)[2] < 0.3);
}

/// Of `made`'s power at pitches a fiftieth of an octave apart, the most any
/// stands over the middle of those within a third of an octave of it, in dB.
fn tonal(made: &[f32]) -> (f32, f32) {
    const WINDOW: usize = 4_096;
    let hann: Vec<f32> = (0..WINDOW)
        .map(|n| 0.5 - 0.5 * (std::f32::consts::TAU * n as f32 / WINDOW as f32).cos())
        .collect();
    let pitches: Vec<f32> = (0..350)
        .map(|n| 80.0 * 2f32.powf(n as f32 / 50.0))
        .collect();
    let power: Vec<f32> = pitches
        .iter()
        .map(|hertz| {
            let c = 2.0 * (std::f32::consts::TAU * hertz / RATE as f32).cos();
            made.as_chunks::<WINDOW>()
                .0
                .iter()
                .take(40)
                .map(|window| {
                    let (mut a, mut b) = (0.0f32, 0.0f32);
                    for (x, w) in window.iter().zip(&hann) {
                        (a, b) = (x * w + c * a - b, a);
                    }
                    a * a + b * b - c * a * b
                })
                .sum()
        })
        .collect();
    (17..power.len() - 17).fold((0.0, 0.0), |most, n| {
        let mut near = power[n - 17..=n + 17].to_vec();
        near.sort_by(f32::total_cmp);
        let over = 10.0 * (power[n] / near[17].max(1e-20)).log10();
        if over > most.0 {
            (over, pitches[n])
        } else {
            most
        }
    })
}

#[test]
fn rain_is_dark() {
    for bed in [Bed::Rain, Bed::Downpour] {
        let high = shares(
            &bank().beds[bed as usize],
            &[(30.0, 4_000.0), (4_000.0, 16_000.0)],
        )[1];
        println!("{bed:?} {high:.3} over 4 kHz");
        assert!(high < 0.05, "{bed:?} {high}");
    }
}

#[test]
fn rain_and_a_companion_s_rotor_hold_no_note() {
    for bed in [Bed::Rain, Bed::Downpour, Bed::OwnRotor] {
        let (over, hertz) = tonal(&bank().beds[bed as usize]);
        println!("{bed:?} stands {over:.1} dB over its neighbours at {hertz:.0} Hz");
        assert!(over < 6.0, "{bed:?} holds a note at {hertz} Hz, {over} dB");
    }
    assert!(tonal(&bank().beds[Bed::Rotor as usize]).0 > 10.0);
}

/// `seconds` of `mixer`, its two ears by turns.
fn played(mixer: &mut Mixer, seconds: f32) -> Vec<f32> {
    mixer.take(samples(seconds) * 2).collect()
}

fn desk() -> Desk {
    let desk = Desk::default();
    desk.load(Bank {
        beds: bank().beds.clone(),
        sounds: bank().sounds.clone(),
    });
    desk
}

fn cue(sound: Sound, loud: f32, side: f32) -> Cue {
    Cue {
        sound,
        nth: 0,
        loud,
        rate: 1.0,
        side,
        tone: 17_000.0,
        after: 0.0,
    }
}

#[test]
fn with_nothing_asked_of_it_the_mixer_is_silent() {
    let mut mixer = Mixer::new(desk());
    assert!(played(&mut mixer, 0.5).iter().all(|x| x.abs() < 1e-9));
    let mut unmade = Mixer::new(Desk::default());
    assert!(played(&mut unmade, 0.1).iter().all(|x| x.abs() < 1e-9));
}

#[test]
fn everything_at_once_is_held_under_the_ceiling() {
    let desk = desk();
    desk.room(Room {
        echo: 0.6,
        close: 1.0,
        ..Room::default()
    });
    for bed in Bed::ALL {
        desk.bed(
            bed,
            Heard {
                loud: 1.5,
                ..Heard::default()
            },
        );
    }
    let mut mixer = Mixer::new(desk.clone());
    let mut all = Vec::new();
    for n in 0..20 {
        for sound in Sound::all() {
            desk.cue(cue(sound, 1.0, (n as f32 * 0.7).sin()));
        }
        all.extend(played(&mut mixer, 0.2));
    }
    assert!(mixer.playing() <= VOICES);
    assert!(peak(&all) <= 0.99, "{}", peak(&all));
    assert!(all.iter().all(|x| x.is_finite()));
    write("mix-everything", &all, 2);
}

#[test]
fn a_bed_comes_up_and_goes_without_a_click() {
    let desk = desk();
    let mut mixer = Mixer::new(desk.clone());
    let level = |loud: f32| {
        desk.bed(
            Bed::WindLow,
            Heard {
                loud,
                ..Heard::default()
            },
        );
    };
    let mut all = Vec::new();
    for loud in [1.0, 0.0, 1.0, 0.2, 0.0] {
        level(loud);
        all.extend(played(&mut mixer, 0.4));
    }
    let left: Vec<f32> = all.iter().step_by(2).copied().collect();
    // As still between its samples as the bed is by itself.
    let (within, _) = seam(&bank().beds[Bed::WindLow as usize]);
    let (most, _) = seam(&left);
    assert!(most <= within * 1.6, "{most} of {within}");
    assert!(peak(&left) > 0.1);
}

#[test]
fn a_sound_is_heard_from_its_side() {
    let desk = desk();
    let mut mixer = Mixer::new(desk.clone());
    desk.cue(cue(Sound::HitMetal, 1.0, 0.9));
    let all = played(&mut mixer, 0.3);
    let ear = |ear: usize| -> Vec<f32> { all.iter().skip(ear).step_by(2).copied().collect() };
    assert!(rms(&ear(1)) > rms(&ear(0)) * 4.0);
}

#[test]
fn a_shot_hushes_the_wind_and_lets_it_back() {
    let desk = desk();
    desk.bed(
        Bed::WindBody,
        Heard {
            loud: 1.0,
            ..Heard::default()
        },
    );
    let quiet = played(&mut Mixer::new(desk.clone()), 4.0);
    let mut mixer = Mixer::new(desk.clone());
    let mut all = played(&mut mixer, 1.0);
    desk.cue(cue(Sound::Rifle, 1.0, 0.0));
    all.extend(played(&mut mixer, 3.0));
    let last = samples(3.7) * 2;
    let (with, without) = (rms(&all[last..]), rms(&quiet[last..]));
    assert!((with / without - 1.0).abs() < 0.1, "{with} {without}");
    write("mix-shot", &all, 2);
}

/// Those that last.
const LONG: [Sound; 12] = [
    Sound::Thunder,
    Sound::Explosion,
    Sound::Falling,
    Sound::Rifle,
    Sound::ShieldDown,
    Sound::ShieldHit,
    Sound::Splash,
    Sound::ShipGun,
    Sound::BossWave,
    Sound::BossBlast,
    Sound::OreBreaks,
    Sound::HullHit,
];

#[test]
fn no_more_of_one_sound_plays_at_once_than_it_may() {
    let desk = desk();
    let mut mixer = Mixer::new(desk.clone());
    for n in 0..30 {
        for sound in Sound::all() {
            desk.cue(cue(sound, 0.3 + n as f32 * 0.02, 0.0));
        }
        played(&mut mixer, 0.03);
        for sound in Sound::all() {
            assert!(mixer.of(sound) <= sound.most(), "{sound:?}");
        }
    }
}

#[test]
fn a_screen_s_sound_asked_for_twice_at_once_plays_once() {
    let desk = desk();
    let mut mixer = Mixer::new(desk.clone());
    for _ in 0..2 {
        desk.cue(cue(Sound::UiClick, 1.0, 0.0));
    }
    played(&mut mixer, 0.01);
    assert_eq!(mixer.of(Sound::UiClick), 1);
}

/// The loudest 50 milliseconds of each sound as it is played, close by.
fn loudest(sound: Sound) -> f32 {
    let clip = &bank().sounds[sound.index()][0];
    let most = clip.chunks(samples(0.05)).map(rms).fold(0.0, f32::max);
    most * sound.plays().loud
}

#[test]
fn every_sound_is_about_as_loud_as_its_kind() {
    for sound in Sound::all() {
        let peak = PEAK * sound.plays().loud;
        println!("{sound:?} peak {peak:.3} rms {:.3}", loudest(sound));
    }
    let between = |sound: Sound, quieter: Sound, louder: Sound| {
        let (a, b, c) = (loudest(quieter), loudest(sound), loudest(louder));
        assert!(
            a * 0.7 <= b && b <= c * 1.3,
            "{sound:?} {b}, not {a} to {c}"
        );
    };
    for sound in [
        Sound::BossRises,
        Sound::BossWinds,
        Sound::BossBlast,
        Sound::BossWave,
        Sound::BossBlink,
        Sound::BossFalls,
        Sound::HullHit,
        Sound::ShotHome,
    ] {
        between(sound, Sound::HitMetal, Sound::Explosion);
    }
    for sound in [
        Sound::PickStrike,
        Sound::OreBreaks,
        Sound::PanDown,
        Sound::Ding,
        Sound::Burns,
    ] {
        between(sound, Sound::Step(Surface::Grass), Sound::HitBody);
    }
    for sound in [
        Sound::Taken,
        Sound::QuestTaken,
        Sound::QuestStep,
        Sound::QuestDone,
    ] {
        between(sound, Sound::UiHover, Sound::HitBody);
    }
}

/// A boss, a dogfight, rifles and the screens, all at their closest.
#[test]
fn a_whole_fight_at_once_is_not_clipped() {
    let desk = desk();
    desk.room(Room {
        echo: 0.3,
        ..Room::default()
    });
    for (bed, loud) in [
        (Bed::WindBody, 0.4),
        (Bed::City, 0.4),
        (Bed::EngineRoar, 0.8),
        (Bed::EngineRumble, 0.8),
        (Bed::Rotor, 0.9),
    ] {
        let heard = Heard {
            loud,
            ..Heard::default()
        };
        desk.bed(bed, heard);
    }
    /// Each with the seconds between one and the next.
    const FIGHT: [(Sound, f32); 18] = [
        (Sound::Rifle, 0.12),
        (Sound::Laser, 0.14),
        (Sound::ShipGun, 0.15),
        (Sound::HitBody, 0.2),
        (Sound::HitMetal, 0.17),
        (Sound::ShieldHit, 0.3),
        (Sound::ShieldDown, 2.4),
        (Sound::Explosion, 0.6),
        (Sound::Falling, 1.5),
        (Sound::BossRises, 4.0),
        (Sound::BossWinds, 1.1),
        (Sound::BossBlast, 0.18),
        (Sound::BossWave, 1.7),
        (Sound::BossBlink, 1.3),
        (Sound::BossFalls, 5.0),
        (Sound::HullHit, 0.25),
        (Sound::ShotHome, 0.13),
        (Sound::QuestDone, 2.0),
    ];
    let mut mixer = Mixer::new(desk.clone());
    let (mut all, mut least, mut most) = (Vec::new(), 1.0f32, 0);
    const TICK: f32 = 1.0 / 60.0;
    for n in 0..600 {
        let t = n as f32 * TICK;
        for (sound, every) in FIGHT {
            if (t / every) as u32 != ((t - TICK) / every).floor() as i32 as u32 {
                desk.cue(cue(sound, 1.0, (t * 3.0 + every).sin() * 0.6));
            }
        }
        all.extend(played(&mut mixer, TICK));
        least = least.min(mixer.held());
        most = most.max(mixer.playing());
    }
    let over = all.iter().filter(|x| x.abs() > 0.89).count();
    println!(
        "fight: peak {:.3} rms {:.3}, held to {least:.2}, {most} voices, {over} of {} over",
        peak(&all),
        rms(&all),
        all.len()
    );
    write("mix-fight", &all, 2);
    assert!(peak(&all) < 0.99);
    assert!(least > 0.25, "squashed to {least}");
    assert!(most <= VOICES);
}

#[test]
fn the_faintest_gives_way_when_too_many_play() {
    let desk = desk();
    let mut mixer = Mixer::new(desk.clone());
    for n in 0..VOICES + 12 {
        let sound = LONG[n % LONG.len()];
        desk.cue(cue(sound, 0.5 + n as f32 * 0.01, 0.0));
        played(&mut mixer, 0.005);
    }
    assert_eq!(mixer.playing(), VOICES);
}

#[test]
fn what_is_outside_is_muffled_out_of_the_air() {
    const BANDS: [(f32, f32); 2] = [(30.0, 500.0), (500.0, 12_000.0)];
    let through = |outside: f32| {
        let desk = desk();
        desk.room(Room {
            outside,
            ..Room::default()
        });
        desk.cue(cue(Sound::Rifle, 1.0, 0.0));
        let all = played(&mut Mixer::new(desk), 1.0);
        let left: Vec<f32> = all.into_iter().step_by(2).collect();
        shares(&left, &BANDS)[1]
    };
    assert!(through(280.0) < through(17_000.0) * 0.4);
}

/// How long a second of everything takes to mix, and the bank to make.
#[test]
#[ignore = "a measurement, to run by hand"]
fn costs() {
    let t = std::time::Instant::now();
    let made = Bank::make();
    let size: usize = made
        .beds
        .iter()
        .chain(made.sounds.iter().flatten())
        .map(|clip| clip.len() * 4)
        .sum();
    println!("made in {:?}, {} MB", t.elapsed(), size / 1_000_000);
    let desk = desk();
    for bed in Bed::ALL {
        desk.bed(
            bed,
            Heard {
                loud: 0.5,
                rate: 1.1,
                tone: 4_000.0,
                side: 0.3,
            },
        );
    }
    for _ in 0..VOICES {
        desk.cue(cue(Sound::Thunder, 1.0, 0.3));
    }
    let mut mixer = Mixer::new(desk);
    let t = std::time::Instant::now();
    played(&mut mixer, 5.0);
    println!("a second mixed in {:?}", t.elapsed() / 5);
}

/// Peak, loudness over all, the loudest 400 ms, all in dB of full scale, and
/// how far the limiter held it down.
fn levels(name: &str, all: &[f32], held: f32) {
    let db = |x: f32| 20.0 * x.max(1e-9).log10();
    let most = all.chunks(samples(0.4) * 2).map(rms).fold(0.0, f32::max);
    println!(
        "{name}: peak {:.1} dB, rms {:.1} dB, loudest 400 ms {:.1} dB, limiter down to {held:.2}",
        db(peak(all)),
        db(rms(all)),
        db(most)
    );
}

/// Half a minute of a storm as the game lays it, with a crack close by at
/// two seconds and a shot at ten: written whole as `storm`.
#[test]
fn a_storm_is_held_under_its_ceiling() {
    use crate::world::weathering::lightning::strike_in;
    let desk = desk();
    desk.room(Room {
        echo: 0.14,
        master: 0.64,
        ..Room::default()
    });
    for (bed, loud) in [
        (Bed::WindLow, 0.24),
        (Bed::WindBody, 0.24),
        (Bed::WindHigh, 0.04),
        (Bed::Rain, 0.6),
        (Bed::Downpour, 0.65),
    ] {
        let heard = Heard {
            loud,
            ..Heard::default()
        };
        desk.bed(bed, heard);
    }
    let left = |all: &[f32]| -> Vec<f32> { all.iter().step_by(2).copied().collect() };
    let mut mixer = Mixer::new(desk.clone());
    let rain = left(&played(&mut mixer, 2.0));
    const BANDS: [(f32, f32); 3] = [(30.0, 500.0), (500.0, 4_000.0), (4_000.0, 16_000.0)];
    let parts = shares(&rain, &BANDS);
    println!("rain alone {parts:.2?}");
    assert!(parts[2] < 0.25, "the rain hisses: {parts:?}");
    let ear = super::hear::Ear::default();
    let (mut all, mut least, mut world) = (Vec::new(), 1.0f32, 1.0f32);
    for n in 0..30 * 10 {
        let t = n as f32 / 10.0;
        for slot in 0..6 {
            let struck = strike_in(slot);
            if (struck.at * 10.0).round() as i32 == n {
                desk.cue(super::hear::thunder(struck.near, struck.toward, &ear));
            }
        }
        match n {
            20 => desk.cue(super::hear::thunder(1.0, Vec3::X, &ear)),
            100 => desk.cue(cue(Sound::Rifle, 0.4, -0.3)),
            _ => {}
        }
        let _ = t;
        all.extend(played(&mut mixer, 0.1));
        least = least.min(mixer.held());
        world = world.min(mixer.world_held());
    }
    levels("storm", &all, least);
    let at = |from: f32, to: f32| &all[samples(from) * 2..samples(to) * 2];
    levels("  rain alone, 0-2 s", at(0.0, 2.0), least);
    levels("  the crack close by, 2-9 s", at(2.0, 9.0), least);
    levels("  far thunder and a shot, 9-30 s", at(9.0, 30.0), least);
    println!("the world's own held down to {world:.2}");
    write("storm", &all, 2);
    assert!(peak(&all) < 0.89 * 0.9, "{}", peak(&all));
    let most = all.chunks(samples(0.4) * 2).map(rms).fold(0.0, f32::max);
    assert!(most < 0.17, "{most}");
}

/// A storm far off is heard late, low and soft; one close by cracks at once.
#[test]
fn thunder_far_off_is_late_low_and_soft() {
    let ear = super::hear::Ear::default();
    let far = super::hear::thunder(0.0, Vec3::X, &ear);
    let near = super::hear::thunder(0.8, Vec3::X, &ear);
    let close = super::hear::thunder(1.0, Vec3::X, &ear);
    assert_eq!(far.sound, Sound::Thunder);
    assert_eq!(close.sound, Sound::Crack);
    assert!(
        far.after > 20.0 && close.after < 1.0,
        "{} {}",
        far.after,
        close.after
    );
    assert!(far.tone < 600.0 && near.tone > far.tone);
    assert!(far.loud < near.loud && near.loud <= close.loud);
    assert!(near.side > 0.5, "from where it struck");
}

struct Weathered {
    name: &'static str,
    rain: f32,
    stormy: f32,
    breeze: fn(f32) -> f32,
    roofed: f32,
}

const WEATHERS: [Weathered; 4] = [
    Weathered {
        name: "light-rain",
        rain: 0.25,
        stormy: 0.1,
        breeze: |_| 1.0,
        roofed: 0.0,
    },
    Weathered {
        name: "heavy-rain",
        rain: 1.0,
        stormy: 0.5,
        breeze: |t| 1.1 + 0.3 * (t * 0.7).sin(),
        roofed: 0.0,
    },
    Weathered {
        name: "gusty-wind",
        rain: 0.0,
        stormy: 0.2,
        breeze: |t| 1.5 + 0.9 * (t * 0.9).sin() * (t * 0.23).cos(),
        roofed: 0.0,
    },
    Weathered {
        name: "indoors",
        rain: 1.0,
        stormy: 0.5,
        breeze: |t| 1.1 + 0.3 * (t * 0.7).sin(),
        roofed: 1.0,
    },
];

/// Twenty seconds of each weather as the game lays its beds, written as
/// `weather-<name>`.
#[test]
fn weather_beds_as_laid() {
    use super::hear::{Felt, Weather};
    for weather in WEATHERS {
        let desk = desk();
        desk.room(Room {
            echo: 0.14 + 0.36 * weather.roofed,
            close: weather.roofed,
            master: 0.64,
            ..Room::default()
        });
        let mut mixer = Mixer::new(desk.clone());
        let mut beds = Weather::default();
        let mut all = Vec::new();
        const TICK: f32 = 1.0 / 60.0;
        let felt = |t: f32| Felt {
            breeze: (weather.breeze)(t) + weather.stormy,
            rain: weather.rain,
            exposed: (0.3f32 + 200.0 / 1_500.0).min(1.0),
            carried: 1.0,
            roofed: weather.roofed,
            ..Felt::default()
        };
        for _ in 0..(30.0 / TICK) as usize {
            beds.heard(TICK, felt(0.0));
        }
        for n in 0..(21.0 / TICK) as usize {
            let t = n as f32 * TICK;
            for (bed, heard) in beds.heard(TICK, felt(t)) {
                desk.bed(bed, heard);
            }
            let block = played(&mut mixer, TICK);
            if t >= 1.0 {
                all.extend(block);
            }
        }
        levels(weather.name, &all, mixer.held());
        write(&format!("weather-{}", weather.name), &all, 2);
    }
}
