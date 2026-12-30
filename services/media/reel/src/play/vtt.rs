//! WebVTT segments: the cues on screen between two times, on the stream's clock.

use super::ts::CLOCK;
use std::fmt::Write;

fn parse_time(s: &str) -> Option<f64> {
    let mut secs = 0.0;
    for part in s.trim().split(':') {
        secs = secs * 60.0 + part.replace(',', ".").parse::<f64>().ok()?;
    }
    Some(secs)
}

fn time(s: f64) -> String {
    let ms = (s.max(0.0) * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

/// Without the `{\an8}` overrides SRT files borrow from ASS.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(i) = rest.find("{\\") {
        let Some(len) = rest[i..].find('}') else {
            break;
        };
        out.push_str(&rest[..i]);
        rest = &rest[i + len + 1..];
    }
    out + rest
}

/// `input` counts from `zero`; the segment's own clock starts `offset` into the
/// stream's.
pub fn segment(input: &str, zero: f64, from: f64, to: f64, offset: f64) -> String {
    let mut out = format!(
        "WEBVTT\nX-TIMESTAMP-MAP=MPEGTS:{},LOCAL:00:00:00.000\n\n",
        (offset * CLOCK) as u64
    );
    for block in input.replace("\r\n", "\n").split("\n\n") {
        let mut lines = block.lines().skip_while(|l| !l.contains("-->"));
        let Some((start, rest)) = lines.next().and_then(|l| l.split_once("-->")) else {
            continue;
        };
        let rest = rest.trim();
        let (end, settings) = rest.split_once(' ').unwrap_or((rest, ""));
        let (Some(start), Some(end)) = (parse_time(start), parse_time(end)) else {
            continue;
        };
        let (start, end) = (start - zero, end - zero);
        if end <= from || start >= to {
            continue;
        }
        let text: Vec<String> = lines.map(plain).collect();
        let _ = write!(
            out,
            "{} --> {}{}{}\n{}\n\n",
            time(start),
            time(end),
            if settings.is_empty() { "" } else { " " },
            settings,
            text.join("\n"),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cue_across_the_boundary_is_in_both_segments() {
        let src = "WEBVTT\n\n00:59.000 --> 01:02.500 line:0\nSpan, two\nlines\n\n1\n01:30.000 --> 01:31.000\nLater\n";
        let a = segment(src, 0.0, 0.0, 60.0, 10.0);
        assert!(a.starts_with("WEBVTT\nX-TIMESTAMP-MAP=MPEGTS:900000,"));
        assert!(a.contains("00:00:59.000 --> 00:01:02.500 line:0\nSpan, two\nlines\n"));
        assert!(!a.contains("Later"));
        let b = segment(src, 0.0, 60.0, 120.0, 10.0);
        assert!(b.contains("Span, two") && b.contains("Later"));
        assert!(!segment(src, 0.0, 120.0, 180.0, 10.0).contains("-->"));
    }

    #[test]
    fn borrowed_overrides_are_not_shown() {
        let s = segment(
            "1\n00:00:01,000 --> 00:00:02,000\n{\\an8}<i>Up</i> {curly}\n",
            0.0,
            0.0,
            9.0,
            0.0,
        );
        assert!(s.contains("\n<i>Up</i> {curly}\n"), "{s}");
    }

    #[test]
    fn the_containers_own_zero_is_taken_off() {
        let s = segment(
            "WEBVTT\n\n01:41.394 --> 01:42.394\nHi\n",
            101.394,
            0.0,
            60.0,
            10.0,
        );
        assert!(s.contains("00:00:00.000 --> 00:00:01.000\nHi"));
    }
}
