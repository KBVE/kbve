//! Cuts ffmpeg's MPEG-TS output into segments by timestamp.

use std::sync::Arc;

const PACKET: usize = 188;
/// Less than a frame at 60 fps, more than any container's rounding.
const SLACK: i64 = 720;
pub const CLOCK: f64 = 90_000.0;
/// Every rendition is shifted by this, so no timestamp is ever negative.
pub const OFFSET_SECS: f64 = 10.0;

pub fn ticks(secs: f64) -> i64 {
    ((secs + OFFSET_SECS) * CLOCK).round() as i64
}

#[derive(Debug, PartialEq)]
pub enum Event {
    Data(usize, Vec<u8>),
    Done(usize),
    /// The seek landed past the segment it was meant for.
    Late,
}

pub struct Splitter {
    /// Where each segment starts, then where the last one ends.
    bounds: Arc<[i64]>,
    first: usize,
    video: bool,
    current: Option<usize>,
    pat: Option<Vec<u8>>,
    pmt: Option<Vec<u8>>,
    pmt_pid: Option<u16>,
    es_pid: Option<u16>,
    partial: Vec<u8>,
    late: bool,
}

impl Splitter {
    pub fn new(starts: &[f64], first: usize, video: bool) -> Self {
        Self {
            bounds: starts.iter().map(|s| ticks(*s)).collect(),
            first,
            video,
            current: None,
            pat: None,
            pmt: None,
            pmt_pid: None,
            es_pid: None,
            partial: Vec::new(),
            late: false,
        }
    }

    pub fn push(&mut self, data: &[u8]) -> Vec<Event> {
        self.partial.extend_from_slice(data);
        let whole = self.partial.len() / PACKET * PACKET;
        let rest = self.partial.split_off(whole);
        let buf = std::mem::replace(&mut self.partial, rest);
        let mut out = Vec::new();
        for p in buf.as_chunks::<PACKET>().0 {
            if self.late {
                break;
            }
            if p[0] == 0x47 {
                self.packet(p, &mut out);
            }
        }
        out
    }

    /// The input ended, which completes whatever was open.
    pub fn finish(&mut self) -> Option<usize> {
        self.current.take()
    }

    fn packet(&mut self, p: &[u8], out: &mut Vec<Event>) {
        let pid = u16::from(p[1] & 0x1f) << 8 | u16::from(p[2]);
        let starts_unit = p[1] & 0x40 != 0;
        if pid == 0 {
            self.pmt_pid = pat_pmt_pid(p).or(self.pmt_pid);
            self.pat = Some(p.to_vec());
            return;
        }
        if Some(pid) == self.pmt_pid {
            self.es_pid = pmt_es_pid(p).or(self.es_pid);
            self.pmt = Some(p.to_vec());
            return;
        }
        if Some(pid) != self.es_pid {
            return;
        }
        if starts_unit
            && let Some(pts) = pes_pts(p)
            && (!self.video || random_access(p))
        {
            self.cut(pts, out);
        }
        if let Some(n) = self.current {
            append(out, n, p);
        }
    }

    fn cut(&mut self, pts: i64, out: &mut Vec<Event>) {
        let bounds = Arc::clone(&self.bounds);
        let reached = |n: usize| bounds.get(n).is_some_and(|b| pts >= b - SLACK);
        match self.current {
            None => {
                if self.first > 0 && !reached(self.first) {
                    return;
                }
                if self.first > 0 && reached(self.first + 1) {
                    self.late = true;
                    out.push(Event::Late);
                    return;
                }
                self.open(self.first, out);
            }
            Some(n) if reached(n + 1) => {
                let mut next = n + 1;
                out.push(Event::Done(n));
                while reached(next + 1) {
                    // Nothing in the source for this one; it is still promised.
                    self.open(next, out);
                    out.push(Event::Done(next));
                    next += 1;
                }
                self.open(next, out);
            }
            Some(_) => {}
        }
    }

    fn open(&mut self, n: usize, out: &mut Vec<Event>) {
        self.current = Some(n);
        for table in [&self.pat, &self.pmt].into_iter().flatten() {
            append(out, n, table);
        }
    }
}

fn append(out: &mut Vec<Event>, n: usize, p: &[u8]) {
    match out.last_mut() {
        Some(Event::Data(m, buf)) if *m == n => buf.extend_from_slice(p),
        _ => out.push(Event::Data(n, p.to_vec())),
    }
}

fn payload(p: &[u8]) -> Option<&[u8]> {
    let control = p[3] >> 4 & 3;
    let start = match control {
        1 => 4,
        3 => 5 + p[4] as usize,
        _ => return None,
    };
    p.get(start..)
}

fn random_access(p: &[u8]) -> bool {
    p[3] & 0x20 != 0 && p[4] > 0 && p[5] & 0x40 != 0
}

fn section(p: &[u8]) -> Option<&[u8]> {
    let b = payload(p)?;
    b.get(1 + *b.first()? as usize..)
}

fn pat_pmt_pid(p: &[u8]) -> Option<u16> {
    let s = section(p)?;
    s.get(8..)?.as_chunks::<4>().0.iter().find_map(|e| {
        let program = u16::from(e[0]) << 8 | u16::from(e[1]);
        (program != 0).then(|| u16::from(e[2] & 0x1f) << 8 | u16::from(e[3]))
    })
}

fn pmt_es_pid(p: &[u8]) -> Option<u16> {
    let s = section(p)?;
    let info = (*s.get(10)? as usize & 0xf) << 8 | *s.get(11)? as usize;
    let e = s.get(12 + info..12 + info + 5)?;
    Some(u16::from(e[1] & 0x1f) << 8 | u16::from(e[2]))
}

fn pes_pts(p: &[u8]) -> Option<i64> {
    let b = payload(p)?;
    if b.get(..3)? != [0, 0, 1] || b.get(7)? & 0x80 == 0 {
        return None;
    }
    let t = b.get(9..14)?;
    Some(
        i64::from(t[0] >> 1 & 7) << 30
            | i64::from(t[1]) << 22
            | i64::from(t[2] >> 1) << 15
            | i64::from(t[3]) << 7
            | i64::from(t[4] >> 1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pat() -> Vec<u8> {
        let mut p = vec![0x47, 0x40, 0x00, 0x10, 0];
        p.extend([0, 0xb0, 13, 0, 1, 0xc1, 0, 0, 0, 1, 0xf0, 0x00]);
        p.resize(PACKET, 0xff);
        p
    }

    fn pmt() -> Vec<u8> {
        let mut p = vec![0x47, 0x50, 0x00, 0x10, 0];
        p.extend([2, 0xb0, 18, 0, 1, 0xc1, 0, 0, 0xe1, 0x00, 0xf0, 0]);
        p.extend([0x1b, 0xe1, 0x00, 0xf0, 0]);
        p.resize(PACKET, 0xff);
        p
    }

    fn frame(secs: f64, key: bool) -> Vec<u8> {
        let t = ticks(secs);
        let mut p = vec![0x47, 0x41, 0x00, 0x30, 1, if key { 0x40 } else { 0 }];
        p.extend([0, 0, 1, 0xe0, 0, 0, 0x80, 0x80, 5]);
        p.extend([
            0x21 | (t >> 29 & 0xe) as u8,
            (t >> 22) as u8,
            (t >> 14 & 0xfe) as u8 | 1,
            (t >> 7) as u8,
            (t << 1) as u8 | 1,
        ]);
        p.resize(PACKET, 0xff);
        p
    }

    fn run(s: &mut Splitter, frames: &[(f64, bool)]) -> (Vec<(usize, usize)>, bool) {
        let mut bytes = [pat(), pmt()].concat();
        for (t, k) in frames {
            bytes.extend(frame(*t, *k));
        }
        let mut sizes = std::collections::BTreeMap::new();
        let mut late = false;
        // Odd chunk sizes, as a pipe delivers them.
        for c in bytes.chunks(101) {
            for e in s.push(c) {
                match e {
                    Event::Data(n, d) => *sizes.entry(n).or_insert(0) += d.len() / PACKET,
                    Event::Done(_) => {}
                    Event::Late => late = true,
                }
            }
        }
        (sizes.into_iter().collect(), late)
    }

    const BOUNDS: &[f64] = &[0.0, 4.0, 8.0, 12.0];

    #[test]
    fn cuts_at_the_keyframe_that_reaches_the_boundary() {
        let mut s = Splitter::new(BOUNDS, 0, true);
        let f = [
            (0.0, true),
            (2.0, false),
            (4.0, true),
            (6.0, true),
            (8.001, true),
        ];
        // Each opens with its own PAT and PMT.
        assert_eq!(run(&mut s, &f).0, vec![(0, 4), (1, 4), (2, 3)]);
        assert_eq!(s.finish(), Some(2));
    }

    #[test]
    fn what_precedes_the_wanted_segment_is_dropped() {
        let mut s = Splitter::new(BOUNDS, 2, true);
        let f = [
            (4.0, true),
            (5.0, false),
            (8.0, true),
            (7.9, false),
            (9.0, false),
        ];
        assert_eq!(run(&mut s, &f), (vec![(2, 5)], false));
    }

    #[test]
    fn a_seek_past_the_segment_is_reported() {
        let mut s = Splitter::new(BOUNDS, 1, true);
        assert_eq!(run(&mut s, &[(8.0, true), (9.0, false)]), (vec![], true));
    }

    #[test]
    fn a_gap_in_the_source_leaves_every_segment_present() {
        let mut s = Splitter::new(BOUNDS, 0, true);
        let got = run(&mut s, &[(0.0, true), (12.0, true)]).0;
        assert_eq!(got, vec![(0, 3), (1, 2), (2, 2), (3, 3)]);
    }

    #[test]
    fn audio_cuts_without_keyframes() {
        let mut s = Splitter::new(BOUNDS, 0, false);
        let f = [(0.0, false), (3.99, false), (4.0, false)];
        assert_eq!(run(&mut s, &f).0, vec![(0, 4), (1, 3)]);
    }
}
