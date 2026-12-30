use serde_json::Value;
use std::time::Duration;
use tokio::process::Command;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Video {
    pub index: u32,
    pub codec: String,
    pub profile: String,
    pub level: i64,
    pub pix_fmt: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// The transfer curve, when it is one browsers cannot show as it is.
    pub hdr: Option<String>,
    pub interlaced: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Track {
    pub index: u32,
    pub codec: String,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub default: bool,
    pub forced: bool,
    pub channels: u32,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MediaInfo {
    /// What the container calls zero.
    pub start: f64,
    pub duration: f64,
    pub bit_rate: u64,
    pub video: Option<Video>,
    pub audio: Vec<Track>,
    /// Text subtitles only: an image cannot become WebVTT.
    pub subtitles: Vec<Track>,
}

impl Video {
    /// Browsers decode 8-bit 4:2:0 progressive h264 and little else.
    pub fn copyable(&self) -> bool {
        self.codec == "h264"
            && matches!(self.pix_fmt.as_str(), "yuv420p" | "yuvj420p")
            && !self.interlaced
            && self.level <= 52
    }

    pub fn codec_string(&self) -> String {
        let profile = match self.profile.as_str() {
            "Constrained Baseline" => "42e0",
            "Baseline" => "4200",
            "Main" => "4d40",
            _ => "6400",
        };
        format!("avc1.{profile}{:02x}", self.level.clamp(10, 62))
    }
}

/// The stream's clock wraps soon after, and a file may claim anything.
const MAX_DURATION: f64 = 86_400.0;

fn text_subtitle(codec: &str) -> bool {
    matches!(
        codec,
        "subrip" | "srt" | "ass" | "ssa" | "mov_text" | "webvtt" | "text"
    )
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n: &f64| n.is_finite())
}

fn ratio(s: &str) -> Option<f64> {
    let (a, b) = s.split_once('/')?;
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    (b > 0.0 && a > 0.0).then_some(a / b)
}

fn track(s: &Value) -> Track {
    let tag = |k: &str| {
        s["tags"][k]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty() && *t != "und")
            .map(String::from)
    };
    Track {
        index: s["index"].as_u64().unwrap_or(0) as u32,
        codec: text(s, "codec_name"),
        lang: tag("language"),
        title: tag("title"),
        default: s["disposition"]["default"].as_i64() == Some(1),
        forced: s["disposition"]["forced"].as_i64() == Some(1),
        channels: s["channels"].as_u64().unwrap_or(0) as u32,
    }
}

pub fn parse(json: &Value) -> anyhow::Result<MediaInfo> {
    let empty = Vec::new();
    let streams = json["streams"].as_array().unwrap_or(&empty);
    let of = |kind: &'static str| {
        streams
            .iter()
            .filter(move |s| s["codec_type"] == kind && s["codec_name"].is_string())
    };
    let video = of("video")
        .find(|s| s["disposition"]["attached_pic"].as_i64() != Some(1))
        .map(|s| Video {
            index: s["index"].as_u64().unwrap_or(0) as u32,
            codec: text(s, "codec_name"),
            profile: text(s, "profile"),
            level: s["level"].as_i64().unwrap_or(0),
            pix_fmt: text(s, "pix_fmt"),
            width: s["width"].as_u64().unwrap_or(0) as u32,
            height: s["height"].as_u64().unwrap_or(0) as u32,
            fps: ratio(&text(s, "avg_frame_rate"))
                .or_else(|| ratio(&text(s, "r_frame_rate")))
                .unwrap_or(25.0),
            hdr: Some(text(s, "color_transfer"))
                .filter(|t| matches!(t.as_str(), "smpte2084" | "arib-std-b67")),
            interlaced: !matches!(
                text(s, "field_order").as_str(),
                "" | "progressive" | "unknown"
            ),
        })
        .filter(|v| v.width > 0 && v.height > 0);
    let audio: Vec<Track> = of("audio").map(track).collect();
    if video.is_none() && audio.is_empty() {
        anyhow::bail!("no audio or video stream");
    }
    let duration = number(&json["format"]["duration"])
        .filter(|d| *d > 0.0)
        .ok_or_else(|| anyhow::anyhow!("no duration"))?;
    if duration > MAX_DURATION {
        anyhow::bail!("claims to be longer than a day");
    }
    // A still has a duration of one frame.
    let video = video.filter(|_| duration >= 1.0);
    if video.is_none() && audio.is_empty() {
        anyhow::bail!("a still image");
    }
    Ok(MediaInfo {
        start: number(&json["format"]["start_time"]).unwrap_or(0.0),
        duration,
        bit_rate: number(&json["format"]["bit_rate"]).unwrap_or(0.0) as u64,
        video,
        audio,
        subtitles: of("subtitle")
            .map(track)
            .filter(|t| text_subtitle(&t.codec))
            .collect(),
    })
}

/// A torrent's file may be anything, whatever it is called: a playlist would
/// have ffmpeg open what it lists, here or on the network.
pub fn guard(input: &str) -> [&'static str; 4] {
    let protocols = if input.starts_with("http://127.0.0.1:") {
        "http,tcp"
    } else {
        "file"
    };
    [
        "-protocol_whitelist",
        protocols,
        "-format_whitelist",
        "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpegts,mpeg,mpegvideo,flv,live_flv,asf,ogg,rm,\
         flac,mp3,aac,wav,aiff,ape,wv,m4v,h264,hevc,ac3,eac3,dts",
    ]
}

async fn ffprobe(
    bin: &str,
    args: &[&str],
    input: &str,
    limit: Duration,
) -> anyhow::Result<Vec<u8>> {
    let out = Command::new(bin)
        .args(["-v", "error"])
        .args(guard(input))
        .args(args)
        .arg(input)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(limit, out)
        .await
        .map_err(|_| anyhow::anyhow!("ffprobe timed out"))??;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err.lines().last().unwrap_or("unreadable").to_string();
        anyhow::bail!("ffprobe: {line}");
    }
    Ok(out.stdout)
}

pub async fn probe(bin: &str, input: &str) -> anyhow::Result<MediaInfo> {
    let args = ["-print_format", "json", "-show_streams", "-show_format"];
    let out = ffprobe(bin, &args, input, Duration::from_secs(180)).await?;
    parse(&serde_json::from_slice(&out)?)
}

/// Keyframes by reading every packet, for a container without an index.
pub async fn scan_keyframes(bin: &str, input: &str) -> anyhow::Result<Vec<f64>> {
    let args = [
        "-select_streams",
        "v:0",
        "-show_entries",
        "packet=pts_time,flags",
        "-of",
        "csv=p=0",
    ];
    let out = ffprobe(bin, &args, input, Duration::from_secs(300)).await?;
    Ok(String::from_utf8_lossy(&out)
        .lines()
        .filter_map(|l| {
            let (t, flags) = l.split_once(',')?;
            flags.contains('K').then(|| t.parse().ok()).flatten()
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn h264(extra: Value) -> Value {
        let mut v = json!({"index":0,"codec_type":"video","codec_name":"h264","profile":"High",
            "level":41,"pix_fmt":"yuv420p","width":1920,"height":1080,
            "avg_frame_rate":"24000/1001","field_order":"progressive"});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        v
    }

    fn media(streams: Value) -> anyhow::Result<MediaInfo> {
        parse(
            &json!({"streams":streams,"format":{"duration":"60.5","start_time":"1.4","bit_rate":"4000000"}}),
        )
    }

    #[test]
    fn reads_streams_and_skips_cover_art_and_image_subtitles() {
        let m = media(json!([
            {"index":0,"codec_type":"video","codec_name":"mjpeg","width":10,"height":10,"disposition":{"attached_pic":1}},
            h264(json!({"index":1})),
            {"index":2,"codec_type":"audio","codec_name":"ac3","channels":6,"tags":{"language":"eng"},"disposition":{"default":1}},
            {"index":3,"codec_type":"audio","codec_name":"aac","channels":2,"tags":{"language":"und"}},
            {"index":4,"codec_type":"subtitle","codec_name":"subrip","disposition":{"forced":1}},
            {"index":5,"codec_type":"subtitle","codec_name":"hdmv_pgs_subtitle"}
        ]))
        .unwrap();
        let v = m.video.unwrap();
        assert_eq!((v.index, v.codec_string().as_str()), (1, "avc1.640029"));
        assert!((v.fps - 23.976).abs() < 0.001);
        assert_eq!(m.audio.len(), 2);
        assert_eq!(m.audio[0].lang.as_deref(), Some("eng"));
        assert_eq!(m.audio[1].lang, None);
        assert_eq!(m.subtitles.len(), 1);
        assert!(m.subtitles[0].forced);
        assert_eq!(m.start, 1.4);
    }

    #[test]
    fn only_what_browsers_decode_is_copied() {
        let copyable = |e| media(json!([h264(e)])).unwrap().video.unwrap().copyable();
        assert!(copyable(json!({})));
        assert!(!copyable(json!({"pix_fmt":"yuv420p10le"})));
        assert!(!copyable(json!({"codec_name":"hevc"})));
        assert!(!copyable(json!({"field_order":"tt"})));
    }

    #[test]
    fn stills_and_empty_files_do_not_play() {
        let still = parse(
            &json!({"streams":[h264(json!({"codec_name":"png"}))],"format":{"duration":"0.04"}}),
        );
        assert!(still.is_err());
        assert!(media(json!([])).is_err());
        assert!(parse(&json!({"streams":[h264(json!({}))],"format":{}})).is_err());
        let forged = json!({"streams":[h264(json!({}))],"format":{"duration":"4000000000"}});
        assert!(parse(&forged).is_err());
    }
}
