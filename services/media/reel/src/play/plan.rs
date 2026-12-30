//! What a file can be played as, and where each rendition is cut.

use super::probe::{MediaInfo, Track};
use std::fmt::Write;

const SEGMENT: f64 = 4.0;
const SUBTITLE_SEGMENT: f64 = 60.0;
/// Past this a copied segment costs more to wait for than an encode.
const MAX_GAP: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rendition {
    Source,
    Encoded(u32),
    Audio(usize),
    Subtitle(usize),
    /// A subtitle file beside the video.
    Sidecar(usize),
}

impl std::fmt::Display for Rendition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Source => write!(f, "source"),
            Self::Encoded(h) => write!(f, "v{h}"),
            Self::Audio(n) => write!(f, "a{n}"),
            Self::Subtitle(n) => write!(f, "s{n}"),
            Self::Sidecar(n) => write!(f, "x{n}"),
        }
    }
}

impl std::str::FromStr for Rendition {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, ()> {
        if s == "source" {
            return Ok(Self::Source);
        }
        let (kind, n) = s.split_at_checked(1).ok_or(())?;
        if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
            return Err(());
        }
        match kind {
            "v" => n.parse().map(Self::Encoded).map_err(|_| ()),
            "a" => n.parse().map(Self::Audio).map_err(|_| ()),
            "s" => n.parse().map(Self::Subtitle).map_err(|_| ()),
            "x" => n.parse().map(Self::Sidecar).map_err(|_| ()),
            _ => Err(()),
        }
    }
}

/// Kept on disk with the segments: a rendition must be cut the same way for as
/// long as any player holds its playlist.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    pub info: MediaInfo,
    /// Segment starts, in seconds from the beginning.
    pub starts: Vec<f64>,
    pub copy: bool,
    /// Made without the keyframes, which the landed file may still give.
    #[serde(default)]
    pub provisional: bool,
    /// When the source's first picture is shown, which is often after its sound.
    #[serde(default)]
    pub first: f64,
}

/// Height, and the bits a second it is capped at.
pub const LADDER: &[(u32, u64)] = &[(1080, 6_000_000), (720, 3_000_000), (480, 1_400_000)];

pub fn bitrate(height: u32) -> u64 {
    LADDER
        .iter()
        .find(|(h, _)| height >= *h)
        .map_or(800_000, |(_, b)| *b)
}

fn uniform(duration: f64, step: f64) -> Vec<f64> {
    let n = ((duration / step).ceil() as usize).max(1);
    trim((0..n).map(|i| i as f64 * step).collect(), duration)
}

/// A last segment too short to be sure of holding a frame joins the one before.
fn trim(mut starts: Vec<f64>, duration: f64) -> Vec<f64> {
    while starts.len() > 1 && starts.last().is_some_and(|s| duration - s < 1.0) {
        starts.pop();
    }
    starts
}

impl Plan {
    /// `keys` are the video's keyframes, from the beginning of the file.
    pub fn new(info: MediaInfo, keys: Option<Vec<f64>>) -> Self {
        let copyable = info.video.as_ref().is_some_and(|v| v.copyable());
        let first = keys.as_ref().and_then(|k| k.first()).copied();
        let mut starts = vec![0.0];
        if let Some(keys) = keys.filter(|_| copyable) {
            for k in keys.into_iter().filter(|k| *k < info.duration) {
                if k - starts[starts.len() - 1] >= SEGMENT {
                    starts.push(k);
                }
            }
        }
        let starts = trim(starts, info.duration);
        let ends = starts[1..].iter().copied().chain([info.duration]);
        let copy =
            copyable && starts.len() > 1 && starts.iter().zip(ends).all(|(s, e)| e - s <= MAX_GAP);
        Self {
            starts: if copy {
                starts
            } else {
                uniform(info.duration, SEGMENT)
            },
            copy,
            provisional: false,
            first: first.filter(|f| copy && *f < 2.0).unwrap_or(0.0),
            info,
        }
    }

    /// Names the cuts, so a player holding an older playlist is served by it.
    pub fn grid(&self) -> String {
        let cuts: String = self
            .starts
            .iter()
            .map(|s| format!("{:.0},", s * 1000.0))
            .collect();
        super::file_key(&format!("{}{cuts}", self.copy))
    }

    pub fn video(&self) -> Vec<Rendition> {
        let Some(v) = &self.info.video else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if self.copy {
            out.push(Rendition::Source);
        } else {
            out.push(Rendition::Encoded(v.height.min(1080) / 2 * 2));
        }
        let top = if self.copy {
            v.height
        } else {
            v.height.min(1080)
        };
        for (h, _) in LADDER.iter().filter(|(h, _)| *h < top) {
            out.push(Rendition::Encoded(*h));
        }
        out
    }

    pub fn has(&self, r: Rendition) -> bool {
        match r {
            Rendition::Audio(n) => n < self.info.audio.len(),
            Rendition::Subtitle(n) => n < self.info.subtitles.len(),
            Rendition::Sidecar(_) => false,
            v => self.video().contains(&v),
        }
    }

    pub fn starts(&self, r: Rendition) -> Vec<f64> {
        match r {
            Rendition::Subtitle(_) => uniform(self.info.duration, SUBTITLE_SEGMENT),
            Rendition::Sidecar(_) => vec![0.0],
            _ => self.starts.clone(),
        }
    }

    /// Where segment `n` begins and ends.
    pub fn span(&self, r: Rendition, n: usize) -> Option<(f64, f64)> {
        let starts = self.starts(r);
        let start = *starts.get(n)?;
        Some((
            start,
            starts.get(n + 1).copied().unwrap_or(self.info.duration),
        ))
    }

    pub fn media_playlist(&self, r: Rendition) -> String {
        let starts = self.starts(r);
        let ends = starts[1..].iter().copied().chain([self.info.duration]);
        let lengths: Vec<f64> = starts.iter().zip(ends).map(|(s, e)| e - s).collect();
        let target = lengths.iter().copied().fold(1.0, f64::max).ceil();
        let ext = extension(r);
        let mut out = format!(
            "#EXTM3U\n#EXT-X-VERSION:4\n#EXT-X-TARGETDURATION:{target}\n\
             #EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-INDEPENDENT-SEGMENTS\n"
        );
        for (n, l) in lengths.iter().enumerate() {
            let _ = write!(out, "#EXTINF:{l:.6},\n{n}.{ext}\n");
        }
        out.push_str("#EXT-X-ENDLIST\n");
        out
    }

    pub fn master_playlist(&self, sidecars: &[Track]) -> String {
        let mut out = String::from("#EXTM3U\n#EXT-X-VERSION:4\n#EXT-X-INDEPENDENT-SEGMENTS\n");
        // A player that starts before the first picture has to jump to it, and
        // Safari may not get going again.
        if self.first > 0.02 {
            let _ = writeln!(out, "#EXT-X-START:TIME-OFFSET={:.3}", self.first + 0.03);
        }
        let grid = self.grid();
        let default = |tracks: &[Track]| tracks.iter().position(|t| t.default).unwrap_or(0);
        let video = self.video();
        if video.is_empty() {
            let n = default(&self.info.audio);
            let _ = write!(
                out,
                "#EXT-X-STREAM-INF:BANDWIDTH=260000,CODECS=\"mp4a.40.2\",NAME=\"{}\"\n{grid}/a{n}/index.m3u8\n",
                label(&self.info.audio[n], n, "Audio"),
            );
            return out;
        }
        let chosen = default(&self.info.audio);
        for (n, t) in self.info.audio.iter().enumerate() {
            let on = if n == chosen { "YES" } else { "NO" };
            let _ = writeln!(
                out,
                "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio\",NAME=\"{}\",{}DEFAULT={on},AUTOSELECT=YES,CHANNELS=\"2\",URI=\"{grid}/a{n}/index.m3u8\"",
                label(t, n, "Audio"),
                language(t),
            );
        }
        let own = self
            .info
            .subtitles
            .iter()
            .enumerate()
            .map(|(n, t)| ('s', n, t));
        let beside = sidecars.iter().enumerate().map(|(n, t)| ('x', n, t));
        for (at, (kind, n, t)) in own.chain(beside).enumerate() {
            let forced = if t.forced { "YES" } else { "NO" };
            let _ = writeln!(
                out,
                "#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subs\",NAME=\"{}\",{}DEFAULT=NO,AUTOSELECT=YES,FORCED={forced},URI=\"{grid}/{kind}{n}/index.m3u8\"",
                label(t, at, "Subtitles"),
                language(t),
            );
        }
        let groups = [
            (!self.info.audio.is_empty()).then_some(",AUDIO=\"audio\""),
            (self.info.subtitles.len() + sidecars.len() > 0).then_some(",SUBTITLES=\"subs\""),
        ]
        .into_iter()
        .flatten()
        .collect::<String>();
        let audio_codec = if self.info.audio.is_empty() {
            ""
        } else {
            ",mp4a.40.2"
        };
        let v = self.info.video.as_ref().expect("checked above");
        for r in video {
            let (w, h, bits, codec, name) = match r {
                Rendition::Encoded(h) => (
                    (u64::from(v.width) * u64::from(h) / u64::from(v.height) / 2 * 2) as u32,
                    h,
                    bitrate(h) * 11 / 10 + 260_000,
                    encoded_codec(h).to_string(),
                    format!("{h}p"),
                ),
                _ => (
                    v.width,
                    v.height,
                    self.info.bit_rate.max(bitrate(v.height)) * 6 / 5,
                    v.codec_string(),
                    "Original".to_string(),
                ),
            };
            let _ = write!(
                out,
                "#EXT-X-STREAM-INF:BANDWIDTH={bits},RESOLUTION={w}x{h},FRAME-RATE={:.3},CODECS=\"{codec}{audio_codec}\",NAME=\"{name}\"{groups}\n{grid}/{r}/index.m3u8\n",
                v.fps.min(60.0),
            );
        }
        out
    }
}

pub fn encoded_level(height: u32) -> &'static str {
    match height {
        721.. => "4.2",
        481.. => "4.0",
        _ => "3.1",
    }
}

fn encoded_codec(height: u32) -> &'static str {
    match height {
        721.. => "avc1.64002a",
        481.. => "avc1.640028",
        _ => "avc1.64001f",
    }
}

pub fn extension(r: Rendition) -> &'static str {
    match r {
        Rendition::Subtitle(_) | Rendition::Sidecar(_) => "vtt",
        _ => "ts",
    }
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && *c != '"')
        .take(80)
        .collect()
}

fn language(t: &Track) -> String {
    t.lang
        .as_deref()
        .map(|l| crate::subtitles::code(l).map_or_else(|| clean(l), String::from))
        .map(|l| format!("LANGUAGE=\"{l}\","))
        .unwrap_or_default()
}

/// Numbered, because players tell tracks apart by name.
fn label(t: &Track, n: usize, kind: &str) -> String {
    let what = match (t.title.as_deref(), t.lang.as_deref()) {
        (Some(title), _) => clean(title),
        (None, Some(lang)) => crate::subtitles::code(lang)
            .and_then(crate::subtitles::name)
            .map_or_else(|| clean(lang), String::from),
        (None, None) => kind.to_string(),
    };
    format!("{} · {what}", n + 1)
}

#[cfg(test)]
mod tests {
    use super::super::probe::{Video, parse};
    use super::*;

    fn info(height: u32, codec: &str, duration: f64) -> MediaInfo {
        let mut m = parse(&serde_json::json!({
            "streams": [
                {"index":1,"codec_type":"audio","codec_name":"ac3","channels":6,"tags":{"language":"eng","title":"Say \"hi\""}},
                {"index":2,"codec_type":"audio","codec_name":"aac","channels":2,"tags":{"language":"fra"},"disposition":{"default":1}},
                {"index":3,"codec_type":"subtitle","codec_name":"ass","tags":{"language":"eng"}}
            ],
            "format": {"duration": duration.to_string()},
        }))
        .unwrap();
        m.video = Some(Video {
            index: 0,
            codec: codec.into(),
            profile: "High".into(),
            level: 40,
            pix_fmt: "yuv420p".into(),
            width: height * 16 / 9,
            height,
            fps: 24.0,
            hdr: None,
            interlaced: false,
        });
        m
    }

    #[test]
    fn copied_segments_start_on_keyframes_at_least_four_seconds_apart() {
        let keys = vec![0.0, 1.3, 5.0, 6.0, 8.9, 10.0, 19.7];
        let p = Plan::new(info(1080, "h264", 20.0), Some(keys));
        assert!(p.copy);
        assert!(!p.master_playlist(&[]).contains("EXT-X-START"));
        let late = Plan::new(info(1080, "h264", 20.0), Some(vec![0.083, 5.0, 10.0]));
        assert!(
            late.master_playlist(&[])
                .contains("#EXT-X-START:TIME-OFFSET=0.113")
        );
        // 8.9 is too soon after 5.0, and 19.7 leaves too little for a segment.
        assert_eq!(p.starts, vec![0.0, 5.0, 10.0]);
        assert_eq!(p.span(Rendition::Source, 2), Some((10.0, 20.0)));
        assert_eq!(p.span(Rendition::Source, 3), None);
    }

    #[test]
    fn a_source_that_cannot_be_cut_is_encoded_on_a_fixed_grid() {
        for (codec, keys) in [
            ("hevc", Some(vec![0.0, 5.0])),
            ("h264", None),
            ("h264", Some(vec![0.0, 45.0])),
        ] {
            let p = Plan::new(info(1080, codec, 88.5), keys);
            assert!(!p.copy);
            assert_eq!(p.starts.len(), 22, "the half second joins the last");
            assert_eq!(p.video()[0], Rendition::Encoded(1080));
        }
    }

    #[test]
    fn the_ladder_never_upscales() {
        let heights = |h, codec| {
            Plan::new(
                info(h, codec, 60.0),
                Some((0..12).map(|i| i as f64 * 5.0).collect()),
            )
            .video()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" ")
        };
        assert_eq!(heights(1080, "h264"), "source v720 v480");
        assert_eq!(heights(2160, "h264"), "source v1080 v720 v480");
        assert_eq!(heights(2160, "hevc"), "v1080 v720 v480");
        assert_eq!(heights(404, "hevc"), "v404");
        assert_eq!(heights(404, "h264"), "source");
    }

    #[test]
    fn playlists_cover_the_whole_file_and_name_every_track() {
        let p = Plan::new(info(1080, "hevc", 60.5), None);
        let media = p.media_playlist(Rendition::Encoded(720));
        let total: f64 = media
            .lines()
            .filter_map(|l| {
                l.strip_prefix("#EXTINF:")?
                    .strip_suffix(',')?
                    .parse::<f64>()
                    .ok()
            })
            .sum();
        assert!((total - 60.5).abs() < 0.001);
        assert!(media.ends_with("#EXT-X-ENDLIST\n"));
        let beside = Track {
            lang: Some("de".into()),
            ..p.info.subtitles[0].clone()
        };
        let master = p.master_playlist(&[beside]);
        assert!(master.contains("NAME=\"2 · German\",LANGUAGE=\"de\""));
        assert!(master.contains("/x0/index.m3u8\""));
        assert!(master.contains("NAME=\"1 · Say hi\",LANGUAGE=\"en\",DEFAULT=NO"));
        assert!(master.contains("NAME=\"2 · French\",LANGUAGE=\"fr\",DEFAULT=YES"));
        assert!(master.contains("TYPE=SUBTITLES"));
        assert!(master.contains("RESOLUTION=1280x720"));
        assert!(master.contains(&format!("\n{}/v480/index.m3u8\n", p.grid())));
    }

    #[test]
    fn rendition_names_round_trip_and_nothing_else_parses() {
        for r in [
            Rendition::Source,
            Rendition::Encoded(720),
            Rendition::Audio(3),
            Rendition::Subtitle(0),
            Rendition::Sidecar(2),
        ] {
            assert_eq!(r.to_string().parse(), Ok(r));
        }
        for bad in ["", "v", "y1", "../a", "v-1", "a+1", "é1"] {
            assert!(bad.parse::<Rendition>().is_err(), "{bad}");
        }
    }
}
