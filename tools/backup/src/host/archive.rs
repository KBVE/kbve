//! A tar stream written to disk as it arrives, parsed on the way through, and
//! read back from disk to prove it decompresses to the same bytes.

use anyhow::{Context, Result, bail};
use kbve_proto::kbve::platform::v1::{BackupCompression, BackupCompressionAlgorithm};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

pub struct Written {
    /// Of the file as stored.
    pub bytes: u64,
    pub sha256: String,
    pub entries: Vec<String>,
}

pub fn file_name(c: &BackupCompression) -> Result<&'static str> {
    Ok(match c.algorithm() {
        BackupCompressionAlgorithm::None => "archive.tar",
        BackupCompressionAlgorithm::Zstd => "archive.tar.zst",
        BackupCompressionAlgorithm::Gzip => "archive.tar.gz",
        other => bail!("this engine does not write {}", other.as_str_name()),
    })
}

struct Hashing<W> {
    inner: W,
    hash: Sha256,
    bytes: u64,
}

impl<W: Write> Write for Hashing<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hash.update(&buf[..n]);
        self.bytes += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

enum Encoder<W: Write> {
    Plain(W),
    Zstd(zstd::Encoder<'static, W>),
    Gzip(flate2::write::GzEncoder<W>),
}

impl<W: Write> Encoder<W> {
    fn new(c: &BackupCompression, w: W) -> Result<Self> {
        Ok(match c.algorithm() {
            BackupCompressionAlgorithm::None => Self::Plain(w),
            BackupCompressionAlgorithm::Zstd => {
                Self::Zstd(zstd::Encoder::new(w, c.level.unwrap_or(3))?)
            }
            BackupCompressionAlgorithm::Gzip => {
                let level = c.level.map_or(6, |l| l.clamp(0, 9) as u32);
                Self::Gzip(flate2::write::GzEncoder::new(
                    w,
                    flate2::Compression::new(level),
                ))
            }
            other => bail!("this engine does not write {}", other.as_str_name()),
        })
    }
    fn finish(self) -> io::Result<W> {
        match self {
            Self::Plain(w) => Ok(w),
            Self::Zstd(e) => e.finish(),
            Self::Gzip(e) => e.finish(),
        }
    }
}

impl<W: Write> Write for Encoder<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(w) => w.write(buf),
            Self::Zstd(e) => e.write(buf),
            Self::Gzip(e) => e.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(w) => w.flush(),
            Self::Zstd(e) => e.flush(),
            Self::Gzip(e) => e.flush(),
        }
    }
}

/// Copies every byte read through to `sink` and hashes it.
struct Tee<R, W> {
    inner: R,
    sink: W,
    hash: Sha256,
    len: u64,
    tail: Vec<u8>,
}

impl<R: Read, W: Write> Read for Tee<R, W> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.sink.write_all(&buf[..n])?;
        self.hash.update(&buf[..n]);
        self.len += n as u64;
        self.tail.extend_from_slice(&buf[..n]);
        let cut = self.tail.len().saturating_sub(1024);
        self.tail.drain(..cut);
        Ok(n)
    }
}

/// Writes `source`, a tar stream, to `path`. Fails if the stream is not a whole
/// tar archive or the file does not read back to the same tar bytes.
pub fn write(source: impl Read, path: &Path, compression: &BackupCompression) -> Result<Written> {
    let file = File::create(path).with_context(|| format!("create {}", path.display()))?;
    let hashing = Hashing {
        inner: BufWriter::new(file),
        hash: Sha256::new(),
        bytes: 0,
    };
    let tee = Tee {
        inner: source,
        sink: Encoder::new(compression, hashing)?,
        hash: Sha256::new(),
        len: 0,
        tail: Vec::new(),
    };

    let mut archive = tar::Archive::new(tee);
    let mut entries = Vec::new();
    for entry in archive.entries().context("read the tar stream")? {
        let entry = entry.context("read the tar stream")?;
        entries.push(
            entry
                .path()?
                .to_string_lossy()
                .trim_end_matches('/')
                .to_owned(),
        );
    }
    let mut tee = archive.into_inner();
    io::copy(&mut tee, &mut io::sink()).context("read the end of the tar stream")?;
    if entries.is_empty() {
        bail!("the tar stream held no entries");
    }
    // Entries can end cleanly on a cut stream; tar's closing zero blocks cannot.
    if tee.len % 512 != 0 || tee.tail.len() < 1024 || tee.tail.iter().any(|&b| b != 0) {
        bail!("the tar stream stopped before its end-of-archive blocks");
    }

    let raw = hex::encode(tee.hash.finalize());
    let mut hashing = tee.sink.finish()?;
    hashing.flush()?;
    hashing
        .inner
        .into_inner()
        .map_err(|e| e.into_error())?
        .sync_all()?;
    let written = Written {
        bytes: hashing.bytes,
        sha256: hex::encode(hashing.hash.finalize()),
        entries,
    };

    let back = read_back(path, compression)?;
    if back != raw {
        bail!(
            "{} decompresses to different bytes than were sent",
            path.display()
        );
    }
    Ok(written)
}

/// sha256 of the tar the stored file decompresses to.
pub fn read_back(path: &Path, compression: &BackupCompression) -> Result<String> {
    let file = BufReader::new(File::open(path)?);
    let mut reader: Box<dyn Read> = match compression.algorithm() {
        BackupCompressionAlgorithm::None => Box::new(file),
        BackupCompressionAlgorithm::Zstd => Box::new(zstd::Decoder::with_buffer(file)?),
        BackupCompressionAlgorithm::Gzip => Box::new(flate2::bufread::GzDecoder::new(file)),
        other => bail!("this engine does not read {}", other.as_str_name()),
    };
    let mut hash = Sha256::new();
    io::copy(&mut reader, &mut HashSink(&mut hash))?;
    Ok(hex::encode(hash.finalize()))
}

struct HashSink<'a>(&'a mut Sha256);

impl Write for HashSink<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tarball() -> Vec<u8> {
        let mut b = tar::Builder::new(Vec::new());
        for (p, body) in [
            ("data/world/level.dat", &b"seed"[..]),
            ("data/server.properties", b"level-name=world"),
        ] {
            let mut h = tar::Header::new_gnu();
            h.set_size(body.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, p, body).unwrap();
        }
        b.into_inner().unwrap()
    }

    fn compression(a: BackupCompressionAlgorithm, level: Option<i32>) -> BackupCompression {
        BackupCompression {
            algorithm: a as i32,
            level,
        }
    }

    #[test]
    fn every_algorithm_round_trips_and_lists_entries() {
        let tar = tarball();
        let raw = hex::encode(Sha256::digest(&tar));
        for c in [
            compression(BackupCompressionAlgorithm::None, None),
            compression(BackupCompressionAlgorithm::Zstd, Some(6)),
            compression(BackupCompressionAlgorithm::Gzip, None),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(file_name(&c).unwrap());
            let w = write(&tar[..], &path, &c).unwrap();
            assert_eq!(
                w.entries,
                ["data/world/level.dat", "data/server.properties"]
            );
            assert_eq!(w.bytes, std::fs::metadata(&path).unwrap().len());
            assert_eq!(w.sha256, crate::store::sha256_file(&path).unwrap());
            assert_eq!(read_back(&path, &c).unwrap(), raw);
        }
    }

    #[test]
    fn a_cut_stream_is_refused() {
        let tar = tarball();
        let dir = tempfile::tempdir().unwrap();
        let c = compression(BackupCompressionAlgorithm::Zstd, None);
        let path = dir.path().join("archive.tar.zst");
        assert!(write(&tar[..700], &path, &c).is_err());
        // Cut on an entry boundary: every header parses, the end blocks are gone.
        assert!(write(&tar[..1024], &path, &c).is_err());
        assert!(write(&b""[..], &path, &c).is_err());
    }

    #[test]
    fn unwritten_algorithms_are_refused() {
        let c = compression(BackupCompressionAlgorithm::Xz, None);
        assert!(file_name(&c).is_err());
    }
}
