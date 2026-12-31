//! Screenshots as `kbve.media.v1` MDX under the site's `content/media`: what is
//! measured is written from in the game, the words are people's.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use bevy::math::{DVec3, Vec3};
use kbve_proto::kbve::common::v1::Vec3D;
use kbve_proto::kbve::media::v1::{
    Camera, Media, MediaKind, Moment, Screenshot, Stand, Take, Weather,
};
use sha2::{Digest, Sha256};

const MESSAGE: &str = "kbve.media.v1.Media";
const PROJECT: &str = "rentearth";
/// What the city is drawn from, under the assets.
pub const SCENE: [&str; 2] = ["city/mega_city/city.json", "city/mega_city/scene.json"];

pub fn dir() -> PathBuf {
    crate::base::dev::get("RENTEARTH_MEDIA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../web/astro/src/content/media"
            ))
        })
}

/// A place in the world kept as it lies on home's plane, so a picture's
/// place is found again however the world is laid out then.
pub fn vec(at: Vec3) -> Vec3D {
    let at = crate::world::planet::now().to_home(at);
    Vec3D {
        x: at.x,
        y: at.y,
        z: at.z,
    }
}

pub fn at(said: &Vec3D) -> Vec3 {
    crate::world::planet::now().from_home_place(DVec3::new(said.x, said.y, said.z))
}

/// A velocity, which is no place: kept as it is.
pub fn way(v: Vec3) -> Vec3D {
    let v = v.as_dvec3();
    Vec3D {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}

pub fn way_of(said: &Vec3D) -> Vec3 {
    DVec3::new(said.x, said.y, said.z).as_vec3()
}

pub fn weather(name: &str) -> Option<Weather> {
    Weather::from_str_name(&format!("WEATHER_{}", name.to_uppercase()))
        .filter(|weather| *weather != Weather::Unspecified)
}

pub fn word(weather: Weather) -> String {
    weather
        .as_str_name()
        .trim_start_matches("WEATHER_")
        .to_lowercase()
}

pub fn parse(name: &str, text: &str) -> Result<Media, String> {
    let media: Media = kbve_registry::reflect::row(MESSAGE, Media::default(), name, text)
        .map_err(|why| why.to_string())?;
    check(&media).map_err(|why| format!("{name}: {why}"))?;
    Ok(media)
}

/// What the message cannot say of itself. A take's words may still be unwritten.
fn check(media: &Media) -> Result<(), String> {
    let Some(shot) = &media.screenshot else {
        return Err("a screenshot with no screenshot block".into());
    };
    if media.kind() != MediaKind::Screenshot {
        return Err("kind is not screenshot".into());
    }
    if media.r#ref.is_empty() || media.project != PROJECT {
        return Err(format!("wants a ref, and project: {PROJECT}"));
    }
    let Some(camera) = &shot.camera else {
        return Err("no camera".into());
    };
    if camera.from.is_none() || !(1.0..=170.0).contains(&camera.fov) {
        return Err("a camera wants a from, and a fov of 1 to 170".into());
    }
    if let Some(stand) = shot.cast.iter().find(|s| s.at.is_none()) {
        return Err(format!("{} stands nowhere", stand.who));
    }
    if shot.takes.is_empty() {
        return Err("no takes".into());
    }
    let mut named = std::collections::HashSet::new();
    for take in &shot.takes {
        let slug = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if take.name.is_empty() || !take.name.chars().all(slug) {
            return Err(format!("take '{}' is not lower case and dashes", take.name));
        }
        if !named.insert(&take.name) {
            return Err(format!("two takes named {}", take.name));
        }
        let moment = take.moment.as_ref();
        if !moment.is_some_and(|m| {
            (0.0..24.0).contains(&m.hour)
                && m.moon.is_none_or(|moon| (0.0..=1.0).contains(&moon))
                && m.weather() != Weather::Unspecified
        }) {
            return Err(format!("take {} wants an hour and a weather", take.name));
        }
    }
    Ok(())
}

pub fn read(dir: &Path, name: &str) -> Result<Media, String> {
    let path = dir.join(format!("{name}.mdx"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let media = parse(name, &text)?;
    match media.r#ref == name {
        true => Ok(media),
        false => Err(format!("{name}.mdx has ref {}", media.r#ref)),
    }
}

/// Every one there is; none where there is no directory.
pub fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some(entry.file_name().to_str()?.strip_suffix(".mdx")?.to_owned()))
        .collect();
    names.sort();
    names
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "’").replace('\n', " "))
}

fn number(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0 + 0.0
}

fn vector(out: &mut String, indent: usize, key: &str, at: &Vec3D) {
    let pad = " ".repeat(indent);
    let (x, y, z) = (number(at.x), number(at.y), number(at.z));
    let _ = writeln!(
        out,
        "{pad}{key}:\n{pad}  x: {x}\n{pad}  y: {y}\n{pad}  z: {z}"
    );
}

/// What is measured: the lines from `place_ref` to the takes.
fn measured(shot: &Screenshot) -> String {
    let mut out = String::new();
    if let Some(place) = &shot.place_ref {
        let _ = writeln!(out, "  place_ref: {}", quoted(place));
    }
    if let Some(version) = &shot.place_version {
        let _ = writeln!(out, "  place_version: {}", quoted(version));
    }
    let Camera {
        from,
        yaw,
        pitch,
        fov,
    } = shot.camera.unwrap_or_default();
    out.push_str("  camera:\n");
    vector(&mut out, 4, "from", &from.unwrap_or_default());
    let (yaw, pitch, fov) = (number(yaw), number(pitch), number(fov));
    let _ = writeln!(out, "    yaw: {yaw}\n    pitch: {pitch}\n    fov: {fov}");
    if !shot.cast.is_empty() {
        out.push_str("  cast:\n");
    }
    for stand in &shot.cast {
        let _ = writeln!(out, "    - who: {}", quoted(&stand.who));
        if let Some(row) = &stand.r#ref {
            let _ = writeln!(out, "      ref: {}", quoted(row));
        }
        vector(&mut out, 6, "at", &stand.at.unwrap_or_default());
        let _ = writeln!(out, "      yaw: {}", number(stand.yaw));
        for (key, value) in [("pitch", stand.pitch), ("roll", stand.roll)] {
            if let Some(value) = value {
                let _ = writeln!(out, "      {key}: {}", number(value));
            }
        }
        if let Some(outfit) = &stand.outfit {
            let _ = writeln!(out, "      outfit: {}", quoted(outfit));
        }
        if let Some(velocity) = &stand.velocity {
            vector(&mut out, 6, "velocity", velocity);
        }
    }
    if let Some(scene) = &shot.scene {
        let _ = writeln!(
            out,
            "  scene:\n    dialogue_ref: {}\n    step: {}",
            quoted(&scene.dialogue_ref),
            scene.step
        );
        if !scene.picks.is_empty() {
            let _ = writeln!(out, "    picks: {:?}", scene.picks);
        }
    }
    out
}

fn taken(take: &Take) -> String {
    let mut out = format!("    - name: {}\n", quoted(&take.name));
    if let Some(slot) = &take.slot {
        let _ = writeln!(out, "      slot: {}", quoted(slot));
    }
    let moment = take.moment.unwrap_or_default();
    let _ = writeln!(out, "      moment:\n        hour: {}", number(moment.hour));
    if let Some(moon) = moment.moon {
        let _ = writeln!(out, "        moon: {}", number(moon));
    }
    let _ = writeln!(out, "        weather: {}", word(moment.weather()));
    let _ = writeln!(out, "      alt: {}", quoted(&take.alt));
    if let Some(line) = &take.line {
        let _ = writeln!(out, "      line: {}", quoted(line));
    }
    out
}

fn write(media: &Media) -> String {
    let shot = media.screenshot.clone().unwrap_or_default();
    let takes: String = shot.takes.iter().map(taken).collect();
    format!(
        "---\nref: {}\ntitle: {}\nproject: {PROJECT}\nkind: screenshot\nscreenshot:\n{}  takes:\n{takes}---\n",
        quoted(&media.r#ref),
        quoted(&media.title),
        measured(&shot)
    )
}

/// Checked as it will be read, and put there whole or not at all.
fn put(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    parse(name, text)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let part = dir.join(format!("{name}.mdx.part"));
    std::fs::write(&part, text)
        .and_then(|()| std::fs::rename(&part, dir.join(format!("{name}.mdx"))))
        .map_err(|e| format!("{}: {e}", dir.display()))
}

pub fn add(dir: &Path, media: &Media) -> Result<(), String> {
    match dir.join(format!("{}.mdx", media.r#ref)).exists() {
        true => Err(format!("{} is there already", media.r#ref)),
        false => put(dir, &media.r#ref, &write(media)),
    }
}

fn text(dir: &Path, name: &str) -> Result<String, String> {
    read(dir, name)?;
    std::fs::read_to_string(dir.join(format!("{name}.mdx"))).map_err(|e| e.to_string())
}

/// Another look at one that is there. Its other lines are left as they are.
pub fn another(dir: &Path, name: &str, take: &Take) -> Result<(), String> {
    let text = text(dir, name)?;
    let end = fence(&text)?;
    if !text[..end].contains("\n  takes:\n") {
        return Err(format!("{name}.mdx has no takes of its own line"));
    }
    let takes = text[..end].rfind("\n  takes:\n").unwrap_or_default() + "\n  takes:\n".len();
    if text[takes..end]
        .lines()
        .any(|line| !line.starts_with("    "))
    {
        return Err(format!("{name}.mdx has lines after its takes"));
    }
    put(
        dir,
        name,
        &format!("{}{}{}", &text[..end], taken(take), &text[end..]),
    )
}

/// One framed again: what is measured is written anew, the words are kept.
pub fn again(dir: &Path, name: &str, shot: &Screenshot) -> Result<(), String> {
    let text = text(dir, name)?;
    let end = fence(&text)?;
    let open = text[..end]
        .find("\nscreenshot:\n")
        .map(|at| at + "\nscreenshot:\n".len());
    let takes = text[..end].find("\n  takes:\n").map(|at| at + 1);
    match (open, takes) {
        (Some(open), Some(takes)) if open <= takes => put(
            dir,
            name,
            &format!("{}{}{}", &text[..open], measured(shot), &text[takes..]),
        ),
        _ => Err(format!("{name}.mdx is not laid out as the game writes it")),
    }
}

/// Where the frontmatter's closing fence begins.
fn fence(text: &str) -> Result<usize, String> {
    text.get(3..)
        .and_then(|rest| rest.find("\n---"))
        .map(|at| at + 4)
        .ok_or_else(|| "no frontmatter".into())
}

/// The city as it is now: its files' digests, or those an LFS pointer names.
pub fn version(assets: &Path) -> Option<String> {
    let mut all = Sha256::new();
    for file in SCENE {
        let bytes = std::fs::read(assets.join(file)).ok()?;
        all.update(oid(&bytes).as_bytes());
    }
    Some(hex(&all.finalize())[..12].to_owned())
}

fn oid(bytes: &[u8]) -> String {
    let pointer = bytes.starts_with(b"version https://git-lfs");
    std::str::from_utf8(bytes)
        .ok()
        .filter(|_| pointer)
        .and_then(|text| text.lines().find_map(|l| l.strip_prefix("oid sha256:")))
        .map(str::to_owned)
        .unwrap_or_else(|| hex(&Sha256::digest(bytes)))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A moment's name, where none is given: its part of the day, and its weather.
pub fn called(moment: &Moment) -> String {
    let part = match moment.hour {
        h if !(5.0..20.5).contains(&h) => "night",
        h if h < 7.5 => "dawn",
        h if h < 17.5 => "day",
        _ => "dusk",
    };
    format!("{part}-{}", word(moment.weather()))
}

pub fn stand(who: &str, at: Vec3, yaw: f32) -> Stand {
    Stand {
        who: who.into(),
        at: Some(vec(at)),
        yaw: yaw.to_degrees().rem_euclid(360.0) as f64,
        ..Stand::default()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use kbve_proto::kbve::media::v1::Scene;

    pub fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rentearth-media-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub fn take(name: &str, hour: f64, weather: Weather) -> Take {
        Take {
            name: name.into(),
            moment: Some(Moment {
                hour,
                moon: Some(0.5),
                weather: weather as i32,
            }),
            slot: Some("hero".into()),
            ..Take::default()
        }
    }

    pub fn media(name: &str) -> Media {
        Media {
            r#ref: name.into(),
            title: "The Grand Deck".into(),
            project: PROJECT.into(),
            kind: MediaKind::Screenshot as i32,
            screenshot: Some(Screenshot {
                place_ref: Some("cirrus-grand-deck".into()),
                place_version: Some("abc".into()),
                camera: Some(Camera {
                    from: Some(vec(Vec3::new(907.25, 3506.5, -126.0))),
                    yaw: 12.5,
                    pitch: -30.0,
                    fov: 30.0,
                }),
                cast: vec![
                    stand("player", Vec3::new(907.0, 3500.0, 117.0), 3.0),
                    Stand {
                        r#ref: Some("cyber-brute".into()),
                        outfit: Some("skin-2".into()),
                        velocity: Some(vec(Vec3::X)),
                        roll: Some(-4.0),
                        ..stand("beast", Vec3::Y, -1.0)
                    },
                ],
                scene: Some(Scene {
                    dialogue_ref: "zero-hour".into(),
                    step: 3,
                    picks: vec![1, 0],
                }),
                takes: vec![take("day-fair", 10.7, Weather::Fair)],
            }),
            ..Media::default()
        }
    }

    fn rounded(mut media: Media) -> Media {
        for stand in &mut media.screenshot.as_mut().unwrap().cast {
            stand.yaw = number(stand.yaw);
        }
        media
    }

    #[test]
    fn what_is_written_is_read_back_the_same() {
        let dir = dir("same");
        add(&dir, &media("grand-deck-1")).unwrap();
        assert_eq!(
            read(&dir, "grand-deck-1").unwrap(),
            rounded(media("grand-deck-1"))
        );
        assert_eq!(names(&dir), ["grand-deck-1"]);
        assert!(add(&dir, &media("grand-deck-1")).is_err());
    }

    #[test]
    fn another_take_goes_after_the_rest_and_leaves_what_people_wrote() {
        let dir = dir("another");
        add(&dir, &media("a")).unwrap();
        let path = dir.join("a.mdx");
        let edited = std::fs::read_to_string(&path)
            .unwrap()
            .replace("alt: ''", "alt: 'Two on the deck'")
            + "\nSome words.\n";
        std::fs::write(&path, &edited).unwrap();
        another(&dir, "a", &take("night-rain", 23.0, Weather::Rain)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with("---\n\nSome words.\n"));
        let shot = read(&dir, "a").unwrap().screenshot.unwrap();
        assert_eq!(shot.takes[0].alt, "Two on the deck");
        assert_eq!(shot.takes[1], take("night-rain", 23.0, Weather::Rain));
        assert!(another(&dir, "a", &take("night-rain", 1.0, Weather::Fair)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn framed_again_only_what_is_measured_changes() {
        let dir = dir("again");
        add(&dir, &media("a")).unwrap();
        let path = dir.join("a.mdx");
        let edited = std::fs::read_to_string(&path)
            .unwrap()
            .replace("alt: ''", "alt: 'Kept' # mine");
        std::fs::write(&path, &edited).unwrap();
        let mut shot = media("a").screenshot.unwrap();
        shot.cast.clear();
        shot.scene = None;
        shot.camera.as_mut().unwrap().fov = 55.0;
        again(&dir, "a", &shot).unwrap();
        let read = read(&dir, "a").unwrap().screenshot.unwrap();
        assert_eq!((read.camera.unwrap().fov, read.cast.len()), (55.0, 0));
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("alt: 'Kept' # mine")
        );
    }

    #[test]
    fn what_is_wrong_is_refused() {
        let text = write(&media("a"));
        parse("a", &text).unwrap();
        for (from, to) in [
            ("weather: fair", "weather: rainy"),
            ("hour: 10.7", "hour: 24"),
            ("kind: screenshot", "kind: painting"),
            ("fov: 30", "fov: 0"),
            ("fov: 30", "zoom: 30"),
            ("name: 'day-fair'", "name: 'Day'"),
            ("project: rentearth", "project: rareicon"),
        ] {
            assert!(parse("a", &text.replace(from, to)).is_err(), "{to}");
        }
    }

    #[test]
    fn a_pointer_and_the_file_it_names_are_one_version() {
        let dir = dir("version");
        std::fs::create_dir_all(dir.join("city/mega_city")).unwrap();
        for file in SCENE {
            std::fs::write(dir.join(file), "{}").unwrap();
        }
        let whole = version(&dir).unwrap();
        let pointer = format!(
            "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 2\n",
            hex(&Sha256::digest("{}"))
        );
        std::fs::write(dir.join(SCENE[0]), pointer).unwrap();
        assert_eq!(version(&dir).unwrap(), whole);
        std::fs::write(dir.join(SCENE[0]), "{ }").unwrap();
        assert_ne!(version(&dir).unwrap(), whole);
    }

    #[test]
    fn the_sites_own_are_read() {
        let dir = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../web/astro/src/content/media"
        ));
        for name in names(dir) {
            read(dir, &name).unwrap();
        }
    }
}
