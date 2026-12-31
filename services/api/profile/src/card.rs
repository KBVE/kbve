//! `/@username/card.jpg`: the 1200x630 picture a shared profile link unfurls with.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, VariableFont, point};
use dashmap::DashMap;
use image::{Rgba, RgbaImage, imageops};
use tokio::sync::Semaphore;

pub const WIDTH: u32 = 1200;
pub const HEIGHT: u32 = 630;
/// Bumped when the drawing changes, so every card gets a new URL.
const LAYOUT: u32 = 1;
const PAD: i32 = 72;
const AVATAR: u32 = 176;
const RING: u32 = 6;
const TEXT_X: i32 = PAD + AVATAR as i32 + 40;
const TEXT_MAX: f32 = (WIDTH as i32 - TEXT_X - PAD) as f32;
const QUALITY: u8 = 82;
const FETCH_MAX: usize = 4 * 1024 * 1024;
const CACHED_MAX: usize = 64;
/// Hosts a card may fetch from; anything else is drawn without.
const IMAGE_HOSTS: [&str; 4] = [
    "images.unsplash.com",
    "cdn.discordapp.com",
    "avatars.githubusercontent.com",
    "static-cdn.jtvnw.net",
];
const BACKDROP: [u8; 3] = [0x12, 0x13, 0x12];
const WHITE: [u8; 3] = [0xff, 0xff, 0xff];

static DISPLAY: LazyLock<FontVec> =
    LazyLock::new(|| face(include_bytes!("../assets/fonts/PlayfairDisplay.ttf"), 700.0));
static BODY: LazyLock<FontVec> =
    LazyLock::new(|| face(include_bytes!("../assets/fonts/Lora.ttf"), 500.0));
/// Lora, not Playfair: Playfair's old-style `0` reads as an `o` in a name.
static NAME: LazyLock<FontVec> =
    LazyLock::new(|| face(include_bytes!("../assets/fonts/Lora.ttf"), 700.0));

fn face(bytes: &[u8], weight: f32) -> FontVec {
    let mut f = FontVec::try_from_vec(bytes.to_vec()).expect("bundled font parses");
    f.set_variation(b"wght", weight);
    f
}

/// Everything a card shows; two equal specs draw the same picture.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CardSpec {
    pub username: String,
    pub line: String,
    pub banner_id: String,
    pub avatar_url: Option<String>,
    pub accent: Option<String>,
}

impl CardSpec {
    pub fn version(&self) -> String {
        let mut h = DefaultHasher::new();
        LAYOUT.hash(&mut h);
        self.hash(&mut h);
        format!("{:012x}", h.finish() & 0xffff_ffff_ffff)
    }

    pub fn url(&self) -> String {
        format!(
            "https://kbve.com/@{}/card.jpg?v={}",
            self.username,
            self.version()
        )
    }

    fn banner_url(&self) -> String {
        format!(
            "https://images.unsplash.com/photo-{}?fm=jpg&fit=crop&crop=entropy&w={WIDTH}&h={HEIGHT}&q=80",
            self.banner_id
        )
    }
}

pub struct CardService {
    http: reqwest::Client,
    rendered: DashMap<String, Arc<Vec<u8>>>,
    drawing: Semaphore,
}

impl Default for CardService {
    fn default() -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(4))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap_or_default(),
            rendered: DashMap::new(),
            drawing: Semaphore::new(2),
        }
    }
}

impl CardService {
    pub async fn jpeg(&self, spec: &CardSpec) -> Option<Arc<Vec<u8>>> {
        let key = spec.version();
        if let Some(hit) = self.rendered.get(&key) {
            return Some(hit.clone());
        }
        let banner_url = spec.banner_url();
        let (banner, avatar) = tokio::join!(self.fetch(&banner_url), async {
            match &spec.avatar_url {
                Some(u) => self.fetch(u).await,
                None => None,
            }
        });
        let _permit = self.drawing.acquire().await.ok()?;
        let owned = spec.clone();
        let jpeg = tokio::task::spawn_blocking(move || {
            render(&owned, banner.as_deref(), avatar.as_deref())
        })
        .await
        .ok()??;
        let jpeg = Arc::new(jpeg);
        if self.rendered.len() >= CACHED_MAX {
            self.rendered.clear();
        }
        self.rendered.insert(key, jpeg.clone());
        Some(jpeg)
    }

    async fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        let parsed = reqwest::Url::parse(url).ok()?;
        if parsed.scheme() != "https" || !IMAGE_HOSTS.contains(&parsed.host_str()?) {
            return None;
        }
        let mut res = match self.http.get(parsed).send().await {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                tracing::debug!("card image {url}: {}", r.status());
                return None;
            }
            Err(e) => {
                tracing::warn!("card image {url}: {e}");
                return None;
            }
        };
        let mut body = Vec::new();
        while let Some(chunk) = res.chunk().await.ok()? {
            if body.len() + chunk.len() > FETCH_MAX {
                return None;
            }
            body.extend_from_slice(&chunk);
        }
        Some(body)
    }
}

/// Draws the card; a banner or avatar that will not decode is drawn without.
pub fn render(spec: &CardSpec, banner: Option<&[u8]>, avatar: Option<&[u8]>) -> Option<Vec<u8>> {
    let accent = spec.accent.as_deref().and_then(rgb);
    let mut img = match banner.and_then(decode) {
        Some(b) if (b.width(), b.height()) == (WIDTH, HEIGHT) => b.to_rgba8(),
        Some(b) => b
            .resize_to_fill(WIDTH, HEIGHT, imageops::FilterType::Triangle)
            .to_rgba8(),
        None => RgbaImage::from_pixel(WIDTH, HEIGHT, px(accent.unwrap_or(BACKDROP), 255)),
    };
    shade(&mut img);

    let avatar_y = HEIGHT as i32 - PAD - AVATAR as i32;
    let ring = AVATAR + 2 * RING;
    disc(
        &mut img,
        PAD - RING as i32,
        avatar_y - RING as i32,
        ring,
        |_, _| WHITE,
    );
    match avatar.and_then(decode) {
        Some(a) => {
            let a = a
                .resize_to_fill(AVATAR, AVATAR, imageops::FilterType::CatmullRom)
                .to_rgba8();
            disc(&mut img, PAD, avatar_y, AVATAR, |x, y| {
                let p = a.get_pixel(x, y).0;
                blend_rgb(BACKDROP, [p[0], p[1], p[2]], p[3] as f32 / 255.0)
            });
        }
        None => {
            let fill = accent.unwrap_or([0x2b, 0x2e, 0x2b]);
            disc(&mut img, PAD, avatar_y, AVATAR, |_, _| fill);
            let initial: String = spec
                .username
                .chars()
                .next()
                .map(|c| c.to_uppercase().collect())
                .unwrap_or_else(|| "?".into());
            let scale = PxScale::from(96.0);
            let w = advance(&DISPLAY, scale, &initial);
            let ink = if luminance(fill) > 0.5 {
                BACKDROP
            } else {
                WHITE
            };
            let (asc, desc) = metrics(&DISPLAY, scale);
            let baseline = avatar_y as f32 + (AVATAR as f32 + asc + desc) / 2.0;
            text(
                &mut img,
                &DISPLAY,
                scale,
                &initial,
                PAD as f32 + (AVATAR as f32 - w) / 2.0,
                baseline,
                ink,
                1.0,
            );
        }
    }

    let name = format!("@{}", spec.username);
    let (name_scale, name) = fit(&NAME, &name, 72.0, 44.0);
    let line_scale = PxScale::from(32.0);
    let line = ellipsize(&BODY, line_scale, &spec.line);
    let (n_asc, n_desc) = metrics(&NAME, name_scale);
    let (l_asc, l_desc) = metrics(&BODY, line_scale);
    let gap = 14.0;
    let block = (n_asc - n_desc) + gap + (l_asc - l_desc);
    let top = avatar_y as f32 + (AVATAR as f32 - block) / 2.0;
    let name_base = top + n_asc;
    let line_base = name_base - n_desc + gap + l_asc;
    shadowed(
        &mut img,
        &NAME,
        name_scale,
        &name,
        TEXT_X as f32,
        name_base,
        WHITE,
        1.0,
    );
    shadowed(
        &mut img,
        &BODY,
        line_scale,
        &line,
        TEXT_X as f32,
        line_base,
        WHITE,
        0.88,
    );

    let mark = PxScale::from(40.0);
    let (m_asc, _) = metrics(&DISPLAY, mark);
    shadowed(
        &mut img,
        &DISPLAY,
        mark,
        "KBVE",
        PAD as f32,
        PAD as f32 + m_asc,
        WHITE,
        0.92,
    );

    if let Some(a) = accent {
        for y in HEIGHT - 10..HEIGHT {
            for x in 0..WIDTH {
                img.put_pixel(x, y, px(a, 255));
            }
        }
    }

    let rgb = image::DynamicImage::ImageRgba8(img).into_rgb8();
    let mut out = Vec::with_capacity(160 * 1024);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY)
        .encode_image(&rgb)
        .ok()?;
    Some(out)
}

/// Capped so a hostile upstream cannot make a decode allocate the pod away.
fn decode(bytes: &[u8]) -> Option<image::DynamicImage> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits);
    reader.decode().ok()
}

/// Darkens toward the bottom, where the text sits, so white reads on any photo.
fn shade(img: &mut RgbaImage) {
    for y in 0..HEIGHT {
        let t = y as f32 / (HEIGHT - 1) as f32;
        let a = 0.18 + 0.62 * t * t;
        for x in 0..WIDTH {
            let p = img.get_pixel_mut(x, y);
            let [r, g, b, _] = p.0;
            *p = px(blend_rgb([r, g, b], [0, 0, 0], a), 255);
        }
    }
}

/// Fills a circle of diameter `d` at (`x0`, `y0`), anti-aliased at its edge.
fn disc(img: &mut RgbaImage, x0: i32, y0: i32, d: u32, fill: impl Fn(u32, u32) -> [u8; 3]) {
    let r = d as f32 / 2.0;
    for y in 0..d {
        for x in 0..d {
            let dx = x as f32 + 0.5 - r;
            let dy = y as f32 + 0.5 - r;
            let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let (px_x, px_y) = (x0 + x as i32, y0 + y as i32);
            if px_x < 0 || px_y < 0 || px_x >= WIDTH as i32 || px_y >= HEIGHT as i32 {
                continue;
            }
            let p = img.get_pixel_mut(px_x as u32, px_y as u32);
            let [pr, pg, pb, _] = p.0;
            *p = px(blend_rgb([pr, pg, pb], fill(x, y), cover), 255);
        }
    }
}

fn metrics(font: &FontVec, scale: PxScale) -> (f32, f32) {
    let s = font.as_scaled(scale);
    (s.ascent(), s.descent())
}

fn advance(font: &FontVec, scale: PxScale, s: &str) -> f32 {
    let sf = font.as_scaled(scale);
    let mut w = 0.0;
    let mut prev = None;
    for c in s.chars() {
        let id = sf.glyph_id(c);
        if let Some(p) = prev {
            w += sf.kern(p, id);
        }
        w += sf.h_advance(id);
        prev = Some(id);
    }
    w
}

/// The largest size from `max` down to `min` the text fits at, cut short if it never does.
fn fit(font: &FontVec, s: &str, max: f32, min: f32) -> (PxScale, String) {
    let mut size = max;
    while size > min && advance(font, PxScale::from(size), s) > TEXT_MAX {
        size -= 2.0;
    }
    let scale = PxScale::from(size.max(min));
    (scale, ellipsize(font, scale, s))
}

fn ellipsize(font: &FontVec, scale: PxScale, s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if advance(font, scale, &s) <= TEXT_MAX {
        return s;
    }
    let mut cut: String = s.clone();
    while !cut.is_empty() && advance(font, scale, &format!("{cut}…")) > TEXT_MAX {
        cut.pop();
    }
    format!("{}…", cut.trim_end())
}

#[allow(clippy::too_many_arguments)]
fn shadowed(
    img: &mut RgbaImage,
    font: &FontVec,
    scale: PxScale,
    s: &str,
    x: f32,
    baseline: f32,
    ink: [u8; 3],
    alpha: f32,
) {
    text(
        img,
        font,
        scale,
        s,
        x + 2.0,
        baseline + 3.0,
        [0, 0, 0],
        0.45 * alpha,
    );
    text(img, font, scale, s, x, baseline, ink, alpha);
}

/// Glyphs a face lacks are skipped rather than drawn as boxes.
#[allow(clippy::too_many_arguments)]
fn text(
    img: &mut RgbaImage,
    font: &FontVec,
    scale: PxScale,
    s: &str,
    x: f32,
    baseline: f32,
    ink: [u8; 3],
    alpha: f32,
) {
    let sf = font.as_scaled(scale);
    let mut caret = x;
    let mut prev = None;
    for c in s.chars() {
        let id = sf.glyph_id(c);
        if let Some(p) = prev {
            caret += sf.kern(p, id);
        }
        prev = Some(id);
        if id.0 != 0
            && let Some(outline) =
                font.outline_glyph(id.with_scale_and_position(scale, point(caret, baseline)))
        {
            let b = outline.px_bounds();
            outline.draw(|gx, gy, cover| {
                let (px_x, px_y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                if px_x < 0 || px_y < 0 || px_x >= WIDTH as i32 || px_y >= HEIGHT as i32 {
                    return;
                }
                let p = img.get_pixel_mut(px_x as u32, px_y as u32);
                let [r, g, bl, _] = p.0;
                *p = px(blend_rgb([r, g, bl], ink, cover * alpha), 255);
            });
        }
        caret += sf.h_advance(id);
    }
}

fn blend_rgb(under: [u8; 3], over: [u8; 3], a: f32) -> [u8; 3] {
    let a = a.clamp(0.0, 1.0);
    let mix = |u: u8, o: u8| (u as f32 + (o as f32 - u as f32) * a).round() as u8;
    [
        mix(under[0], over[0]),
        mix(under[1], over[1]),
        mix(under[2], over[2]),
    ]
}

fn px([r, g, b]: [u8; 3], a: u8) -> Rgba<u8> {
    Rgba([r, g, b, a])
}

fn rgb(hex: &str) -> Option<[u8; 3]> {
    if !crate::appearance::hex_ok(hex) {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([c(1)?, c(3)?, c(5)?])
}

fn luminance([r, g, b]: [u8; 3]) -> f32 {
    (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> CardSpec {
        CardSpec {
            username: "h0lybyte".into(),
            line: "4 forum threads and 3 RentEarth characters".into(),
            banner_id: "1594671581654-cc7ed83167bb".into(),
            avatar_url: Some("https://cdn.discordapp.com/a.png?size=256".into()),
            accent: Some("#3a7bd5".into()),
        }
    }

    #[test]
    fn the_version_moves_with_what_the_card_shows() {
        let a = spec();
        assert_eq!(a.version(), spec().version());
        assert_eq!(a.version().len(), 12);
        let mut b = spec();
        b.line = "5 forum threads".into();
        assert_ne!(a.version(), b.version());
        assert_eq!(
            a.url(),
            format!("https://kbve.com/@h0lybyte/card.jpg?v={}", a.version())
        );
    }

    #[test]
    fn a_card_is_a_1200_by_630_jpeg_without_its_pictures() {
        let jpeg = render(&spec(), None, Some(b"not an image")).unwrap();
        assert_eq!(&jpeg[..3], &[0xff, 0xd8, 0xff]);
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (WIDTH, HEIGHT));
    }

    #[test]
    fn a_long_line_is_cut_to_fit() {
        let long = "word ".repeat(80);
        let cut = ellipsize(&BODY, PxScale::from(32.0), &long);
        assert!(cut.ends_with('…'));
        assert!(advance(&BODY, PxScale::from(32.0), &cut) <= TEXT_MAX);
        let (scale, name) = fit(&NAME, &format!("@{}", "w".repeat(40)), 72.0, 44.0);
        assert!(scale.y < 72.0);
        assert!(advance(&NAME, scale, &name) <= TEXT_MAX);
    }

    #[tokio::test]
    async fn a_card_never_fetches_from_a_host_it_does_not_know() {
        let svc = CardService::default();
        assert!(svc.fetch("https://example.com/a.png").await.is_none());
        assert!(svc.fetch("http://images.unsplash.com/x").await.is_none());
    }
}
