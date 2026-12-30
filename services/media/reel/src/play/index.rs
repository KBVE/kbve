//! Keyframe times from a container's own index, without reading the media.

use std::io::{Error, ErrorKind, Result, SeekFrom};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt};

pub trait Source: AsyncRead + AsyncSeek + Send + Unpin {}
impl<T: AsyncRead + AsyncSeek + Send + Unpin> Source for T {}

const MAX_INDEX: u64 = 128 * 1024 * 1024;

fn bad(what: &str) -> Error {
    Error::new(ErrorKind::InvalidData, what.to_string())
}

async fn read_at<S: Source>(s: &mut S, at: u64, len: u64) -> Result<Vec<u8>> {
    if len > MAX_INDEX {
        return Err(bad("index too large"));
    }
    s.seek(SeekFrom::Start(at)).await?;
    let mut buf = vec![0; len as usize];
    s.read_exact(&mut buf).await?;
    Ok(buf)
}

/// Absolute presentation times in seconds, in order. None when the container
/// has no index this reads.
pub async fn keyframes<S: Source>(s: &mut S) -> Result<Option<Vec<f64>>> {
    let len = s.seek(SeekFrom::End(0)).await?;
    if len < 32 {
        return Ok(None);
    }
    let head = read_at(s, 0, 12).await?;
    let found = if head[..4] == [0x1a, 0x45, 0xdf, 0xa3] {
        mkv(s, len).await?
    } else if matches!(
        &head[4..8],
        b"ftyp" | b"moov" | b"mdat" | b"free" | b"skip" | b"wide"
    ) {
        mp4(s, len).await?
    } else {
        None
    };
    Ok(found.map(|mut k| {
        k.retain(|t| t.is_finite());
        k.sort_by(f64::total_cmp);
        k.dedup_by(|a, b| (*a - *b).abs() < 0.0005);
        k
    }))
}

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0, |v, x| v << 8 | u64::from(*x))
}

// ---- Matroska

/// Id, payload length (None when unknown) and header size.
fn ebml(b: &[u8]) -> Option<(u32, Option<u64>, usize)> {
    let n = b.first()?.leading_zeros() as usize + 1;
    if n > 4 {
        return None;
    }
    let id = be(b.get(..n)?) as u32;
    let l = *b.get(n)?;
    let m = l.leading_zeros() as usize + 1;
    if m > 8 {
        return None;
    }
    let raw = be(b.get(n..n + m)?);
    let mask = (1u64 << (7 * m)) - 1;
    let len = (raw & mask != mask).then_some(raw & mask);
    Some((id, len, n + m))
}

fn children(b: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (id, len, head) = ebml(b.get(at..)?)?;
        let start = at + head;
        let end = start.checked_add(usize::try_from(len?).ok()?)?;
        let body = b.get(start..end)?;
        at = end;
        Some((id, body))
    })
}

fn child(b: &[u8], id: u32) -> Option<&[u8]> {
    children(b).find(|(i, _)| *i == id).map(|(_, c)| c)
}

const SEGMENT: u32 = 0x1853_8067;
const SEEK_HEAD: u32 = 0x114d_9b74;
const INFO: u32 = 0x1549_a966;
const TRACKS: u32 = 0x1654_ae6b;
const CUES: u32 = 0x1c53_bb6b;
const CLUSTER: u32 = 0x1f43_b675;

async fn element<S: Source>(
    s: &mut S,
    at: u64,
    len: u64,
) -> Result<Option<(u32, Option<u64>, u64)>> {
    let n = 12.min(len.saturating_sub(at));
    let head = read_at(s, at, n).await?;
    Ok(ebml(&head).map(|(id, l, h)| (id, l, h as u64)))
}

async fn mkv<S: Source>(s: &mut S, len: u64) -> Result<Option<Vec<f64>>> {
    let Some((_, Some(l), h)) = element(s, 0, len).await? else {
        return Ok(None);
    };
    let seg_at = h + l;
    let Some((SEGMENT, _, h)) = element(s, seg_at, len).await? else {
        return Ok(None);
    };
    let base = seg_at + h;
    let (mut info, mut tracks, mut cues) = (None, None, None);
    let mut cues_at = None;
    let mut at = base;
    while at < len && (info.is_none() || tracks.is_none() || (cues.is_none() && cues_at.is_none()))
    {
        let Some((id, size, h)) = element(s, at, len).await? else {
            break;
        };
        let Some(size) = size else { break };
        match id {
            SEEK_HEAD => {
                let b = read_at(s, at + h, size).await?;
                for (_, seek) in children(&b) {
                    if child(seek, 0x53ab).map(be) == Some(u64::from(CUES)) {
                        cues_at = child(seek, 0x53ac).and_then(|p| base.checked_add(be(p)));
                    }
                }
            }
            INFO => info = Some(read_at(s, at + h, size).await?),
            TRACKS => tracks = Some(read_at(s, at + h, size).await?),
            CUES => cues = Some(read_at(s, at + h, size).await?),
            CLUSTER => break,
            _ => {}
        }
        let Some(next) = at.checked_add(h).and_then(|a| a.checked_add(size)) else {
            break;
        };
        at = next;
    }
    if cues.is_none()
        && let Some(at) = cues_at.filter(|a| *a < len)
        && let Some((CUES, Some(size), h)) = element(s, at, len).await?
    {
        cues = Some(read_at(s, at + h, size).await?);
    }
    let (Some(tracks), Some(cues)) = (tracks, cues) else {
        return Ok(None);
    };
    let scale = info
        .as_deref()
        .and_then(|i| child(i, 0x2a_d7b1))
        .map_or(1_000_000, be) as f64
        / 1e9;
    let Some(video) = children(&tracks)
        .filter(|(id, _)| *id == 0xae)
        .find(|(_, t)| child(t, 0x83).map(be) == Some(1))
        .and_then(|(_, t)| child(t, 0xd7).map(be))
    else {
        return Ok(None);
    };
    let times: Vec<f64> = children(&cues)
        .filter(|(id, _)| *id == 0xbb)
        .filter(|(_, c)| {
            children(c).any(|(id, p)| id == 0xb7 && child(p, 0xf7).map(be) == Some(video))
        })
        .filter_map(|(_, c)| child(c, 0xb3).map(|t| be(t) as f64 * scale))
        .collect();
    Ok((!times.is_empty()).then_some(times))
}

// ---- MP4

fn boxes(b: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let h = b.get(at..at + 8)?;
        let (mut size, mut head) = (be(&h[..4]) as usize, 8);
        if size == 1 {
            size = be(b.get(at + 8..at + 16)?) as usize;
            head = 16;
        } else if size == 0 {
            size = b.len() - at;
        }
        let body = b.get(at + head..at.checked_add(size)?)?;
        let kind = &b[at + 4..at + 8];
        at += size;
        Some((kind, body))
    })
}

fn find<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(b, |b, kind| {
        boxes(b)
            .find(|(k, _)| *k == kind.as_slice())
            .map(|(_, c)| c)
    })
}

fn u32_at(b: &[u8], at: usize) -> Option<u64> {
    b.get(at..at + 4).map(be)
}

async fn mp4<S: Source>(s: &mut S, len: u64) -> Result<Option<Vec<f64>>> {
    let mut at = 0;
    while at + 8 <= len {
        let h = read_at(s, at, 16.min(len - at)).await?;
        let mut size = be(&h[..4]);
        let mut head = 8;
        if size == 1 && h.len() == 16 {
            size = be(&h[8..]);
            head = 16;
        } else if size == 0 {
            size = len - at;
        }
        if size < head {
            return Err(bad("box smaller than its header"));
        }
        if &h[4..8] == b"moov" {
            let moov = read_at(s, at + head, size - head).await?;
            return Ok(moov_keyframes(&moov));
        }
        let Some(next) = at.checked_add(size) else {
            break;
        };
        at = next;
    }
    Ok(None)
}

fn moov_keyframes(moov: &[u8]) -> Option<Vec<f64>> {
    let movie_scale = {
        let h = find(moov, &[b"mvhd"])?;
        u32_at(h, if *h.first()? == 1 { 20 } else { 12 })? as f64
    };
    let trak = boxes(moov)
        .filter(|(k, _)| *k == b"trak")
        .map(|(_, t)| t)
        .find(|t| {
            find(t, &[b"mdia", b"hdlr"]).and_then(|h| h.get(8..12)) == Some(b"vide".as_slice())
        })?;
    let mdhd = find(trak, &[b"mdia", b"mdhd"])?;
    let scale = u32_at(mdhd, if *mdhd.first()? == 1 { 20 } else { 12 })? as f64;
    let stbl = find(trak, &[b"mdia", b"minf", b"stbl"])?;

    // The edit list says where the track's own clock starts on the movie's.
    let (mut skip, mut delay) = (0i64, 0.0);
    if let Some(e) = find(trak, &[b"edts", b"elst"]) {
        let wide = *e.first()? == 1;
        let step = if wide { 20 } else { 12 };
        for entry in e.get(8..)?.chunks_exact(step) {
            let (dur, media) = if wide {
                (be(&entry[..8]), be(&entry[8..16]) as i64)
            } else {
                (be(&entry[..4]), i64::from(be(&entry[4..8]) as u32 as i32))
            };
            if media == -1 {
                delay += dur as f64 / movie_scale;
            } else {
                skip = media;
                break;
            }
        }
    }

    let sync = find(stbl, &[b"stss"])?;
    let wanted: Vec<u64> = sync
        .get(8..)?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| be(b))
        .collect();
    let stts = find(stbl, &[b"stts"])?.get(8..)?;
    let ctts = find(stbl, &[b"ctts"]).and_then(|c| c.get(8..));
    let mut dts_runs = stts
        .as_chunks::<8>()
        .0
        .iter()
        .map(|r| (be(&r[..4]), be(&r[4..])));
    let mut cts_runs = ctts
        .unwrap_or_default()
        .as_chunks::<8>()
        .0
        .iter()
        .map(|r| (be(&r[..4]), i64::from(be(&r[4..]) as u32 as i32)));

    let (mut run, mut run_start, mut run_dts) = (dts_runs.next()?, 1u64, 0u64);
    let (mut crun, mut crun_start) = (cts_runs.next(), 1u64);
    let mut out = Vec::with_capacity(wanted.len());
    for n in wanted {
        while n >= run_start + run.0 {
            run_start += run.0;
            run_dts = run_dts.checked_add(run.0 * run.1)?;
            run = dts_runs.next()?;
        }
        while let Some((count, _)) = crun
            && n >= crun_start + count
        {
            crun_start += count;
            crun = cts_runs.next();
        }
        let into = n.checked_sub(run_start)?;
        let dts = i64::try_from(run_dts.checked_add(into * run.1)?).ok()?;
        let pts = dts
            .checked_add(crun.map_or(0, |c| c.1))?
            .checked_sub(skip)?;
        out.push(pts as f64 / scale + delay);
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn junk_and_truncation_are_not_an_index() {
        let mut s = std::io::Cursor::new(vec![0u8; 64]);
        assert_eq!(keyframes(&mut s).await.unwrap(), None);
        let mut mkv = vec![0x1a, 0x45, 0xdf, 0xa3, 0x84, 1, 2, 3, 4];
        mkv.extend([0x18, 0x53, 0x80, 0x67, 0xff]);
        mkv.resize(64, 0);
        assert_eq!(
            keyframes(&mut std::io::Cursor::new(mkv)).await.unwrap(),
            None
        );
        let mut lying = b"\x00\x00\x00\x10ftypisom\x00\x00\x00\x00".to_vec();
        lying.extend(b"\x7f\xff\xff\xffmoov");
        lying.resize(64, 0);
        assert!(keyframes(&mut std::io::Cursor::new(lying)).await.is_err());
    }
}
