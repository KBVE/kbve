//! The part of RFB (RFC 6143) the hub speaks: it is the one client of a screen
//! and the server of everyone watching it.

use std::collections::BTreeMap;

use axum::body::Bytes;
use futures_util::{Stream, StreamExt};

pub const VERSION: &[u8; 12] = b"RFB 003.008\n";
pub const NO_PASSWORD: u8 = 1;

pub const SET_PIXEL_FORMAT: u8 = 0;
pub const SET_ENCODINGS: u8 = 2;
pub const ASK_FRAME: u8 = 3;
pub const KEY: u8 = 4;
pub const POINTER: u8 = 5;
pub const CUT_TEXT: u8 = 6;
pub const QEMU: u8 = 255;

const RAW: i32 = 0;
const TIGHT_PNG: i32 = -260;
const DESKTOP_SIZE: i32 = -223;
const CURSOR: i32 = -239;
const EXT_KEY: i32 = -258;
const LED: i32 = -261;
/// noVNC's own default. From 5 up, or with a JPEG quality asked for, a QEMU set
/// to be lossy sends zlib even as Tight PNG.
const COMPRESS_2: i32 = -254;

/// Best first. Each rectangle must decode on its own, since a viewer may start
/// at any of them, which rules out the zlib encodings: Tight, ZRLE, Zlib.
const ENCODINGS: [i32; 7] = [
    TIGHT_PNG,
    RAW,
    DESKTOP_SIZE,
    CURSOR,
    EXT_KEY,
    LED,
    COMPRESS_2,
];

/// What the shared stream can carry, which every viewer must decode. Raw is
/// every client's.
const STREAM: [i32; 5] = [TIGHT_PNG, DESKTOP_SIZE, CURSOR, EXT_KEY, LED];

/// The one noVNC asks for; every viewer has to share it.
const PIXEL_FORMAT: [u8; 16] = [32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0];
const PIXEL: usize = 4;

/// QEMU takes no more clipboard than this.
const MAX_CUT_TEXT: usize = 1 << 20;
/// The largest message a viewer has cause to send, with room to spare.
pub const MAX_FRAME: usize = MAX_CUT_TEXT + (64 << 10);
const MAX_CURSOR: usize = 1024;
/// More than a keyboard can hold down.
const MAX_HELD: usize = 64;

pub fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}

pub fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Reads a socket by the byte, wherever its frames happen to fall.
pub struct Reader<S> {
    stream: S,
    pub buf: Vec<u8>,
}

impl<S: Stream<Item = Option<Bytes>> + Unpin> Reader<S> {
    pub fn new(stream: S) -> Self {
        Self {
            stream,
            buf: Vec::new(),
        }
    }

    /// The next frame, or None at the end.
    pub async fn frame(&mut self) -> Option<Bytes> {
        self.stream.next().await.flatten()
    }

    pub async fn take(&mut self, n: usize) -> Option<Vec<u8>> {
        while self.buf.len() < n {
            let more = self.frame().await?;
            self.buf.extend_from_slice(&more);
        }
        Some(self.buf.drain(..n).collect())
    }
}

pub fn set_up() -> Vec<u8> {
    let mut m = vec![SET_PIXEL_FORMAT, 0, 0, 0];
    m.extend(PIXEL_FORMAT);
    m.extend([SET_ENCODINGS, 0, 0, ENCODINGS.len() as u8]);
    m.extend(ENCODINGS.iter().flat_map(|e| e.to_be_bytes()));
    m
}

pub fn ask_frame(incremental: bool, (w, h): (u16, u16)) -> Vec<u8> {
    let mut m = vec![ASK_FRAME, u8::from(incremental), 0, 0, 0, 0];
    m.extend(w.to_be_bytes());
    m.extend(h.to_be_bytes());
    m
}

pub const UNANNOUNCED: &str = "This viewer did not say what it can decode";

/// Whether a viewer's own setup, whole, fits the stream it shares.
pub fn fits(msg: &[u8]) -> Result<(), &'static str> {
    match msg[0] {
        // The last three bytes are padding.
        SET_PIXEL_FORMAT if msg[4..17] != PIXEL_FORMAT[..13] => {
            Err("This viewer asks for a pixel format the shared screen does not use")
        }
        SET_ENCODINGS => {
            let takes: Vec<i32> = msg[4..]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|e| i32::from_be_bytes(*e))
                .collect();
            match STREAM.iter().all(|e| takes.contains(e)) {
                true => Ok(()),
                false => Err("This viewer cannot decode all the shared screen sends"),
            }
        }
        _ => Ok(()),
    }
}

/// The length of the client message `b` starts with, or None if there is not
/// enough of it yet to tell.
pub fn client_len(b: &[u8]) -> Result<Option<usize>, &'static str> {
    let Some(kind) = b.first() else {
        return Ok(None);
    };
    Ok(Some(match *kind {
        SET_PIXEL_FORMAT => 20,
        SET_ENCODINGS if b.len() < 4 => return Ok(None),
        SET_ENCODINGS => 4 + 4 * usize::from(u16_at(b, 2)),
        ASK_FRAME => 10,
        KEY => 8,
        POINTER => 6,
        CUT_TEXT if b.len() < 8 => return Ok(None),
        CUT_TEXT => match u32_at(b, 4) as usize {
            n if n <= MAX_CUT_TEXT => 8 + n,
            _ => return Err("clipboard too large"),
        },
        QEMU if b.len() < 2 => return Ok(None),
        QEMU if b[1] == 0 => 12,
        _ => return Err("not a message the screen takes"),
    }))
}

/// What the controller has down, as the messages that let it go.
#[derive(Default)]
pub struct Held {
    keys: BTreeMap<(u8, u32), Vec<u8>>,
    buttons: Option<Vec<u8>>,
}

impl Held {
    /// False for a press past what can be tracked, which must not be sent.
    pub fn note(&mut self, msg: &[u8]) -> bool {
        let mut up = msg.to_vec();
        let (key, down) = match msg[0] {
            KEY => {
                up[1] = 0;
                (u32_at(msg, 4), msg[1] != 0)
            }
            QEMU => {
                up[2..4].fill(0);
                (u32_at(msg, 8), u16_at(msg, 2) != 0)
            }
            POINTER => {
                up[1] = 0;
                self.buttons = (msg[1] != 0).then_some(up);
                return true;
            }
            _ => return true,
        };
        let at = (msg[0], key);
        if !down {
            self.keys.remove(&at);
        } else if self.keys.len() < MAX_HELD || self.keys.contains_key(&at) {
            self.keys.insert(at, up);
        } else {
            return false;
        }
        true
    }

    /// The next message to let something go, if anything is held.
    pub fn next(&self) -> Option<Vec<u8>> {
        self.keys.values().next().or(self.buttons.as_ref()).cloned()
    }

    /// What `next` gave has been sent.
    pub fn sent(&mut self) {
        if self.keys.pop_first().is_none() {
            self.buttons = None;
        }
    }
}

/// What `Follow` reads next. The count is of rectangles still to come.
#[derive(Clone, Copy)]
enum Step {
    Message,
    Rect(u16),
    Kept(u16, i32),
    Tight(u16),
    TightLen(u16),
}

/// Follows the server's messages, to know where one starts and what a viewer
/// who starts there has missed.
pub struct Follow {
    step: Step,
    head: Vec<u8>,
    want: usize,
    skip: usize,
    pub size: (u16, u16),
    /// The last cursor, lock lights and keyboard mode, which a full frame
    /// does not repeat.
    kept: BTreeMap<i32, Vec<u8>>,
    primed: Option<Bytes>,
}

impl Follow {
    pub fn new(size: (u16, u16)) -> Self {
        Self {
            step: Step::Message,
            head: Vec::new(),
            want: 1,
            skip: 0,
            size,
            kept: BTreeMap::new(),
            primed: None,
        }
    }

    /// Between messages.
    pub fn idle(&self) -> bool {
        matches!(self.step, Step::Message) && self.head.is_empty() && self.skip == 0
    }

    pub fn server_init(&self, name: &[u8]) -> Vec<u8> {
        let mut m = Vec::new();
        m.extend(self.size.0.to_be_bytes());
        m.extend(self.size.1.to_be_bytes());
        m.extend(PIXEL_FORMAT);
        m.extend((name.len() as u32).to_be_bytes());
        m.extend(name);
        m
    }

    /// The update that brings a viewer up to all but the picture.
    pub fn primer(&mut self) -> Bytes {
        self.primed
            .get_or_insert_with(|| {
                let mut m = vec![0, 0, 0, 1 + self.kept.len() as u8];
                m.extend(self.kept.values().flatten());
                // DesktopSize ends an update: a client may stop reading it there.
                m.extend([0, 0, 0, 0]);
                m.extend(self.size.0.to_be_bytes());
                m.extend(self.size.1.to_be_bytes());
                m.extend(DESKTOP_SIZE.to_be_bytes());
                m.into()
            })
            .clone()
    }

    /// Cuts `chunk` where messages start. A piece that starts one carries the
    /// primer for the screen as it stood there.
    pub fn feed(&mut self, chunk: &Bytes) -> Result<Vec<(Option<Bytes>, Bytes)>, String> {
        let mut pieces = Vec::new();
        let mut starts = self.idle().then(|| self.primer());
        let (mut cut, mut at) = (0, 0);
        while at < chunk.len() {
            if at > cut && self.idle() {
                pieces.push((starts, chunk.slice(cut..at)));
                (cut, starts) = (at, Some(self.primer()));
            }
            let left = chunk.len() - at;
            if self.skip > 0 {
                let n = self.skip.min(left);
                self.skip -= n;
                at += n;
                continue;
            }
            let n = (self.want - self.head.len()).min(left);
            self.head.extend_from_slice(&chunk[at..at + n]);
            at += n;
            if self.head.len() == self.want {
                self.advance()?;
            }
        }
        if at > cut {
            pieces.push((starts, chunk.slice(cut..)));
        }
        Ok(pieces)
    }

    fn go(&mut self, step: Step, want: usize, skip: usize) {
        self.head.clear();
        (self.step, self.want, self.skip) = (step, want, skip);
    }

    fn rects(&mut self, left: u16, skip: usize) {
        match left {
            0 => self.go(Step::Message, 1, skip),
            _ => self.go(Step::Rect(left), 12, skip),
        }
    }

    /// `head` holds the `want` bytes the step needed.
    fn advance(&mut self) -> Result<(), String> {
        let h = &self.head;
        match self.step {
            Step::Message => {
                let whole = match h[0] {
                    0 => 4,
                    1 => 6,
                    2 => 1,
                    3 => 8,
                    other => return Err(format!("unexpected message {other}")),
                };
                if self.want < whole {
                    self.want = whole;
                    return Ok(());
                }
                match h[0] {
                    0 => self.rects(u16_at(h, 2), 0),
                    1 => self.go(Step::Message, 1, 6 * usize::from(u16_at(h, 4))),
                    3 => match i32::try_from(u32_at(h, 4)) {
                        Ok(n) => self.go(Step::Message, 1, n as usize),
                        Err(_) => return Err("unexpected clipboard".into()),
                    },
                    _ => self.go(Step::Message, 1, 0),
                }
            }
            Step::Rect(n) => {
                let left = n - 1;
                let size = (u16_at(h, 4), u16_at(h, 6));
                let (wide, high) = (usize::from(size.0), usize::from(size.1));
                let enc = u32_at(h, 8) as i32;
                let body = match enc {
                    RAW => {
                        self.rects(left, wide * high * PIXEL);
                        return Ok(());
                    }
                    TIGHT_PNG => {
                        self.go(Step::Tight(left), 1, 0);
                        return Ok(());
                    }
                    DESKTOP_SIZE => {
                        self.size = size;
                        self.primed = None;
                        self.rects(left, 0);
                        return Ok(());
                    }
                    CURSOR if wide > MAX_CURSOR || high > MAX_CURSOR => {
                        return Err("cursor too large".into());
                    }
                    CURSOR => (wide * PIXEL + wide.div_ceil(8)) * high,
                    EXT_KEY => 0,
                    LED => 1,
                    other => return Err(format!("unexpected encoding {other}")),
                };
                self.step = Step::Kept(left, enc);
                self.want += body;
                if body == 0 {
                    return self.advance();
                }
            }
            Step::Kept(left, enc) => {
                self.kept.insert(enc, h.clone());
                self.primed = None;
                self.rects(left, 0);
            }
            Step::Tight(left) => match h[0] >> 4 {
                8 => self.rects(left, 3),
                9 | 10 => self.go(Step::TightLen(left), 1, 0),
                _ => return Err("unexpected zlib data".into()),
            },
            Step::TightLen(left) => {
                if h.len() < 3 && h[h.len() - 1] & 0x80 != 0 {
                    self.want += 1;
                    return Ok(());
                }
                let byte = |i: usize| usize::from(h.get(i).copied().unwrap_or(0));
                let n = byte(0) & 0x7f | (byte(1) & 0x7f) << 7 | byte(2) << 14;
                self.rects(left, n);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(w: u16, h: u16, enc: i32, body: &[u8]) -> Vec<u8> {
        let mut r = vec![0; 4];
        r.extend(w.to_be_bytes());
        r.extend(h.to_be_bytes());
        r.extend(enc.to_be_bytes());
        r.extend(body);
        r
    }

    fn update(rects: &[Vec<u8>]) -> Vec<u8> {
        let mut m = vec![0, 0, 0, rects.len() as u8];
        m.extend(rects.iter().flatten());
        m
    }

    #[test]
    fn messages_are_found_however_the_stream_is_cut() {
        let cursor = rect(3, 2, CURSOR, &[7; 3 * 2 * 4 + 2]);
        let png = |len: &[u8], n: usize| [&[0xa0], len, &vec![9; n][..]].concat();
        let messages = [
            update(&[
                rect(2, 2, RAW, &[1; 16]),
                rect(64, 64, TIGHT_PNG, &[0x80, 1, 2, 3]),
                rect(64, 64, TIGHT_PNG, &png(&[0x7f], 127)),
                rect(64, 64, TIGHT_PNG, &png(&[0x81, 0x01], 129)),
                rect(64, 64, TIGHT_PNG, &png(&[0x80, 0x80, 0x01], 16384)),
            ]),
            vec![2],
            update(&[]),
            vec![3, 0, 0, 0, 0, 0, 0, 2, b'h', b'i'],
            vec![1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0],
            update(&[cursor.clone(), rect(0, 0, EXT_KEY, &[])]),
            update(&[rect(1, 1, LED, &[4])]),
            update(&[rect(800, 600, DESKTOP_SIZE, &[])]),
        ];
        let stream = messages.concat();
        for size in [1, 2, 3, 7, 13, 100, stream.len()] {
            let mut f = Follow::new((640, 480));
            let mut seen: Vec<Vec<u8>> = Vec::new();
            for chunk in stream.chunks(size) {
                for (starts, piece) in f.feed(&Bytes::copy_from_slice(chunk)).unwrap() {
                    if starts.is_some() {
                        seen.push(Vec::new());
                    }
                    seen.last_mut().unwrap().extend_from_slice(&piece);
                }
            }
            assert!(f.idle());
            assert_eq!(seen, messages, "cut every {size}");
            assert_eq!(f.size, (800, 600));
            let primer = f.primer();
            assert!(primer.windows(cursor.len()).any(|w| w == cursor));
            assert_eq!(f.feed(&primer).unwrap().len(), 1);
            assert!(f.idle(), "the primer is one whole message");
        }
    }

    #[test]
    fn what_a_viewer_could_not_start_in_the_middle_of_ends_the_stream() {
        for bad in [
            update(&[rect(1, 1, 7, &[])]),
            update(&[rect(1, 1, 16, &[])]),
            update(&[rect(1, 1, TIGHT_PNG, &[0x00])]),
            vec![150],
            vec![3, 0, 0, 0, 0xff, 0xff, 0xff, 0xff],
        ] {
            let mut f = Follow::new((1, 1));
            assert!(f.feed(&Bytes::from(bad.clone())).is_err(), "{bad:?}");
        }
    }

    // Byte for byte from RFC 6143, rfbproto and QEMU's ui/vnc.c, owing nothing
    // to this module's own constants.
    #[test]
    fn the_bytes_are_the_protocols() {
        assert_eq!(
            set_up(),
            [
                &[0, 0, 0, 0][..],
                &[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0],
                &[2, 0, 0, 7],
                &[0xff, 0xff, 0xfe, 0xfc], // Tight PNG
                &[0, 0, 0, 0],             // Raw
                &[0xff, 0xff, 0xff, 0x21], // DesktopSize
                &[0xff, 0xff, 0xff, 0x11], // Cursor
                &[0xff, 0xff, 0xfe, 0xfe], // QEMU extended key event
                &[0xff, 0xff, 0xfe, 0xfb], // QEMU LED state
                &[0xff, 0xff, 0xff, 0x02], // compression level 2
            ]
            .concat()
        );
        assert_eq!(
            ask_frame(true, (800, 600)),
            [3, 1, 0, 0, 0, 0, 3, 32, 2, 88]
        );
        let mut f = Follow::new((800, 600));
        assert_eq!(
            f.server_init(b"vm"),
            [
                &[3, 32, 2, 88][..],
                &[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0],
                &[0, 0, 0, 2, b'v', b'm'],
            ]
            .concat()
        );

        let fill = [0, 0, 0, 0, 0, 16, 0, 16, 0xff, 0xff, 0xfe, 0xfc, 0x80];
        let ext_key = [0, 0, 0, 0, 3, 32, 2, 88, 0xff, 0xff, 0xfe, 0xfe];
        let led = [0, 0, 0, 0, 0, 1, 0, 1, 0xff, 0xff, 0xfe, 0xfb, 4];
        let sent = [
            &[0, 0, 0, 1][..],
            &fill,
            &[1, 2, 3],
            &[0, 0, 0, 1],
            &ext_key,
            &[0, 0, 0, 1],
            &led,
            &[2],
        ];
        let mut starts = Vec::new();
        for (at, byte) in sent.concat().into_iter().enumerate() {
            for (start, _) in f.feed(&Bytes::from(vec![byte])).unwrap() {
                if start.is_some() {
                    starts.push(at);
                }
            }
        }
        assert_eq!(starts, [0, 20, 36, 53]);
        let size = [0, 0, 0, 0, 3, 32, 2, 88, 0xff, 0xff, 0xff, 0x21];
        assert_eq!(
            f.primer(),
            [&[0, 0, 0, 3][..], &led, &ext_key, &size].concat()
        );

        for (message, len) in [
            (&[4, 1, 0, 0, 0, 0, 0xff, 0xe3][..], 8),
            (&[5, 1, 0, 1, 0, 1], 6),
            (&[255, 0, 0, 1, 0, 0, 0xff, 0xe3, 0, 0, 0, 0x1d], 12),
        ] {
            assert_eq!(client_len(message), Ok(Some(len)));
        }
    }

    #[test]
    fn a_client_message_is_measured_before_it_is_whole() {
        assert_eq!(client_len(&[]), Ok(None));
        assert_eq!(client_len(&[KEY]), Ok(Some(8)));
        assert_eq!(client_len(&[SET_ENCODINGS, 0, 0]), Ok(None));
        assert_eq!(client_len(&[SET_ENCODINGS, 0, 0, 3]), Ok(Some(16)));
        assert_eq!(client_len(&[CUT_TEXT, 0, 0, 0, 0, 0, 0, 5]), Ok(Some(13)));
        assert!(client_len(&[CUT_TEXT, 0, 0, 0, 0xff, 0, 0, 0]).is_err());
        assert_eq!(client_len(&[QEMU, 0]), Ok(Some(12)));
        assert!(client_len(&[QEMU, 1]).is_err());
        assert!(client_len(&[251]).is_err());
    }

    #[test]
    fn each_message_carries_the_primer_for_the_screen_as_it_stood_there() {
        let mut f = Follow::new((1920, 1080));
        let raw = update(&[rect(1, 1, RAW, &[0; 4])]);
        let resize = update(&[rect(800, 600, DESKTOP_SIZE, &[])]);
        let after = update(&[]);
        let stream = Bytes::from([&raw[..], &resize, &after].concat());
        let sizes: Vec<_> = f
            .feed(&stream)
            .unwrap()
            .into_iter()
            .map(|(primer, _)| {
                let p = primer.unwrap();
                let size = &p[p.len() - 12..];
                assert_eq!(u32_at(size, 8) as i32, DESKTOP_SIZE, "last");
                (u16_at(size, 4), u16_at(size, 6))
            })
            .collect();
        assert_eq!(sizes, [(1920, 1080), (1920, 1080), (800, 600)]);
    }

    #[test]
    fn desktop_size_ends_the_primer() {
        let mut f = Follow::new((640, 480));
        let cursor = rect(1, 1, CURSOR, &[7; 5]);
        let led = rect(1, 1, LED, &[2]);
        f.feed(&Bytes::from(update(&[cursor.clone(), led.clone()])))
            .unwrap();
        assert_eq!(
            f.primer(),
            [
                &[0, 0, 0, 3][..],
                &led,
                &cursor,
                &rect(640, 480, DESKTOP_SIZE, &[])
            ]
            .concat()
        );
    }

    // noVNC 1.7's own setup (core/rfb.js `_sendEncodings`, `pixelFormat`).
    #[test]
    fn a_viewer_fits_only_if_it_takes_the_stream_as_it_is() {
        let format = |f: &[u8]| [&[SET_PIXEL_FORMAT, 0, 0, 0][..], f, &[0; 3]].concat();
        let encodings = |e: &[i32]| {
            let mut m = vec![SET_ENCODINGS, 0, 0, e.len() as u8];
            m.extend(e.iter().flat_map(|e| e.to_be_bytes()));
            m
        };
        let novnc = [
            1,
            7,
            -260,
            16,
            21,
            5,
            2,
            6,
            0,
            -26,
            -254,
            -223,
            -224,
            -258,
            -261,
            -308,
            -309,
            -312,
            -313,
            -307,
            0xc0a1e5ce_u32 as i32,
            -316,
            0x574d5664,
            -239,
        ];
        assert_eq!(
            fits(&format(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16])),
            Ok(())
        );
        assert_eq!(fits(&encodings(&novnc)), Ok(()));

        let rgb565 = [16, 16, 0, 1, 0, 31, 0, 63, 0, 31, 11, 5, 0];
        assert!(fits(&format(&rgb565)).is_err());
        let bgr = [32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0];
        assert!(fits(&format(&bgr)).is_err());
        assert!(fits(&encodings(&[RAW])).is_err(), "raw only");
        for missing in STREAM {
            let fewer: Vec<i32> = novnc.iter().copied().filter(|e| *e != missing).collect();
            assert!(fits(&encodings(&fewer)).is_err(), "{missing}");
        }
        assert_eq!(fits(&[KEY, 1, 0, 0, 0, 0, 0, 65]), Ok(()));
    }

    #[test]
    fn a_press_past_what_can_be_held_is_refused() {
        let key = |down, sym: u32| [&[KEY, down, 0, 0][..], &sym.to_be_bytes()].concat();
        let mut held = Held::default();
        for sym in 0..MAX_HELD as u32 {
            assert!(held.note(&key(1, sym)));
        }
        assert!(!held.note(&key(1, 0xffe3)), "one too many");
        assert!(held.note(&key(1, 0)), "a repeat of a held key");
        assert!(held.note(&key(0, 0xffe3)));
        assert!(held.note(&key(0, 1)));
        assert!(held.note(&key(1, 0xffe3)), "room again");
        let mut ups = 0;
        while held.next().is_some() {
            held.sent();
            ups += 1;
        }
        assert_eq!(ups, MAX_HELD);
    }

    #[test]
    fn only_what_is_still_down_is_let_go() {
        fn let_go(held: &mut Held) -> Vec<Vec<u8>> {
            std::iter::from_fn(|| {
                let up = held.next();
                assert_eq!(held.next(), up, "kept until it is sent");
                held.sent();
                up
            })
            .collect()
        }
        let mut held = Held::default();
        assert!(let_go(&mut held).is_empty());
        let key = |down, sym| vec![KEY, down, 0, 0, 0, 0, 0, sym];
        let scan = |down, code| vec![QEMU, 0, 0, down, 0, 0, 0, 1, 0, 0, 0, code];
        for m in [
            key(1, 65),
            key(1, 66),
            key(0, 65),
            scan(1, 29),
            scan(1, 30),
            scan(0, 30),
            vec![POINTER, 1, 0, 5, 0, 6],
        ] {
            held.note(&m);
        }
        assert_eq!(
            let_go(&mut held),
            vec![key(0, 66), scan(0, 29), vec![POINTER, 0, 0, 5, 0, 6]]
        );
        assert!(let_go(&mut held).is_empty());
        held.note(&[POINTER, 1, 0, 5, 0, 6]);
        held.note(&[POINTER, 0, 0, 5, 0, 6]);
        assert!(let_go(&mut held).is_empty());
    }
}
