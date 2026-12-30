//! One file holding many sprite sheets.
//!
//! A container, not an atlas. The distinction is the whole point of this
//! crate, and it is worth stating plainly because the obvious thing to build
//! here is the other one.
//!
//! # Why not an atlas
//!
//! The pack this was written for is 948 sheets of 384x960 and 384x816 --
//! 332 million pixels, 1.33 GB as RGBA8. WebGPU guarantees a maximum texture
//! of 8192 square, which is 67 million pixels, so the set does not fit in one
//! texture and does not come close: it is five full-size atlases with nothing
//! left over. A build-time atlas of everything is not a thing that can exist.
//!
//! What makes that survivable is that a sheet is 160 cells and a figure shows
//! *one* of them at a time. The atlas this game wants is a runtime one, filled
//! with the cells actually on screen, and the file on disk only has to be a
//! way to carry the sheets to it.
//!
//! So: the bytes stay PNG-compressed exactly as they were authored, the
//! container concatenates them, and an index says where each one starts.
//!
//! # What that buys
//!
//! * One request instead of 948. In a browser that is the difference between
//!   a load and a stall, and bevy 0.20 runs its schedule on one thread on
//!   wasm, so every one of those fetches is competing with the frame.
//! * No sheet has a URL of its own. A bought pack whose licence forbids
//!   redistributing the sheets as standalone assets can be shipped inside a
//!   built game, and this is the difference between those two things.
//! * Nothing is decoded until something needs it.
//!
//! # What it deliberately does not do
//!
//! It does not re-encode. Reaching for a better compressor is tempting and
//! wrong twice over: the bytes are already PNG, so a second pass buys little,
//! and re-encoding licensed art is editing it -- which is the one thing the
//! licence that made this crate necessary names outright.

#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

/// What a reader can fail at, which is only ever "this is not one of these".
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a spritepack: expected magic {expected:?}, found {found:?}")]
    Magic { expected: [u8; 4], found: [u8; 4] },
    #[error("spritepack version {found} is not readable by this build (expects {expected})")]
    Version { expected: u32, found: u32 },
    #[error("spritepack is truncated: {what} wants {wants} bytes, {has} left")]
    Truncated {
        what: &'static str,
        wants: usize,
        has: usize,
    },
    #[error("spritepack index does not decode: {0}")]
    Index(#[from] postcard::Error),
}

/// `SPAK`, so that a file that is not one of these says so rather than
/// decoding into nonsense.
pub const MAGIC: [u8; 4] = *b"SPAK";

/// Bumped when the layout below changes in a way an older reader would
/// misread. A reader refuses a version it does not know rather than guessing.
pub const VERSION: u32 = 1;

/// Where one sheet is, and how big it is.
///
/// The dimensions are carried rather than read back out of the PNG header,
/// because the caller wants them to size an atlas region *before* it decides
/// whether to decode -- and decoding to find out how big a thing is, in order
/// to decide whether to decode it, is the loop this avoids.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    /// The path the sheet was packed under, relative to the pack root and
    /// always with `/`, so that a container built on Windows reads the same.
    ///
    /// This is the key the game looks a sheet up by, and it is deliberately
    /// the same string the game already builds to find one on disk -- see
    /// `actor::memao`, which formats `memao/{set}/{layer}/{name}_{nnn}.png`.
    /// Going through a container is then a change of reader and not a change
    /// of how anything is addressed.
    pub path: String,
    /// Offset of the first byte of this sheet, from the start of the blob
    /// section rather than the start of the file.
    pub offset: u32,
    pub len: u32,
    pub width: u16,
    pub height: u16,
}

/// The index, owned, and where the sheets it points at begin.
///
/// Split out from [`Pack`] so a caller can hold the index and the bytes
/// separately. A struct that owned both would have to borrow from itself,
/// which in practice means either an unsafe self-reference or copying every
/// sheet out on load -- and the whole point of this container is that nothing
/// is copied or decoded until something asks for it.
#[derive(Clone, Debug)]
pub struct Index {
    entries: Vec<Entry>,
    blobs_at: usize,
}

impl Index {
    /// Reads the header and index. The sheets themselves are not touched.
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        let pack = Pack::read(bytes)?;
        Ok(Self {
            blobs_at: bytes.len() - pack.blobs.len(),
            entries: pack.entries,
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The encoded bytes of one sheet, out of the same buffer the index was
    /// read from. Passing different bytes is a caller error and reads
    /// nonsense, which is why this is the only way to get at them.
    pub fn get<'a>(&self, bytes: &'a [u8], path: &str) -> Option<&'a [u8]> {
        let e = self.entry(path)?;
        let from = self.blobs_at.checked_add(e.offset as usize)?;
        let to = from.checked_add(e.len as usize)?;
        bytes.get(from..to)
    }

    pub fn entry(&self, path: &str) -> Option<&Entry> {
        let i = self
            .entries
            .binary_search_by(|e| e.path.as_str().cmp(path))
            .ok()?;
        self.entries.get(i)
    }
}

/// A container, borrowed rather than owned.
///
/// Holding the bytes by reference is what lets a caller memory-map the file
/// natively and keep the one `Vec` it fetched in a browser, without this
/// crate copying either. A caller that cannot hold the borrow wants [`Index`].
pub struct Pack<'a> {
    entries: Vec<Entry>,
    blobs: &'a [u8],
}

impl<'a> Pack<'a> {
    /// Reads the header and index. The sheets themselves are not touched.
    pub fn read(bytes: &'a [u8]) -> Result<Self, Error> {
        let mut at = 0usize;

        let magic = take(bytes, &mut at, 4, "magic")?;
        let magic: [u8; 4] = [magic[0], magic[1], magic[2], magic[3]];
        if magic != MAGIC {
            return Err(Error::Magic {
                expected: MAGIC,
                found: magic,
            });
        }

        let version = u32::from_le_bytes(four(take(bytes, &mut at, 4, "version")?));
        if version != VERSION {
            return Err(Error::Version {
                expected: VERSION,
                found: version,
            });
        }

        let index_len = u32::from_le_bytes(four(take(bytes, &mut at, 4, "index length")?)) as usize;
        let index = take(bytes, &mut at, index_len, "index")?;
        let entries: Vec<Entry> = postcard::from_bytes(index)?;

        Ok(Self {
            entries,
            blobs: &bytes[at..],
        })
    }

    /// Every sheet in the container, in the order they are indexed, which is
    /// sorted by path -- see [`Pack::get`].
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The encoded bytes of one sheet, still PNG, or `None` if the container
    /// does not carry that path.
    ///
    /// A binary search rather than a map: the index is sorted at pack time,
    /// lookups happen when a sheet is first wanted rather than per frame, and
    /// a map would be an allocation and a hash of every path at load for no
    /// gain at this rate.
    pub fn get(&self, path: &str) -> Option<&'a [u8]> {
        let i = self
            .entries
            .binary_search_by(|e| e.path.as_str().cmp(path))
            .ok()?;
        let e = &self.entries[i];
        let from = e.offset as usize;
        let to = from.checked_add(e.len as usize)?;
        self.blobs.get(from..to)
    }

    /// The index entry for one sheet, for a caller that wants its size before
    /// deciding to decode it.
    pub fn entry(&self, path: &str) -> Option<&Entry> {
        let i = self
            .entries
            .binary_search_by(|e| e.path.as_str().cmp(path))
            .ok()?;
        self.entries.get(i)
    }
}

fn take<'a>(
    bytes: &'a [u8],
    at: &mut usize,
    n: usize,
    what: &'static str,
) -> Result<&'a [u8], Error> {
    let end = at.checked_add(n).ok_or(Error::Truncated {
        what,
        wants: n,
        has: bytes.len().saturating_sub(*at),
    })?;
    let slice = bytes.get(*at..end).ok_or(Error::Truncated {
        what,
        wants: n,
        has: bytes.len().saturating_sub(*at),
    })?;
    *at = end;
    Ok(slice)
}

fn four(b: &[u8]) -> [u8; 4] {
    [b[0], b[1], b[2], b[3]]
}

#[cfg(feature = "pack")]
pub mod write;

#[cfg(all(test, feature = "pack"))]
mod tests {
    use super::*;
    use crate::write::Packer;

    fn pack(sheets: &[(&str, &[u8])]) -> Vec<u8> {
        let mut p = Packer::new();
        for (path, bytes) in sheets {
            p.add(*path, bytes.to_vec(), 384, 960);
        }
        let mut out = Vec::new();
        p.write_to(&mut out).unwrap();
        out
    }

    #[test]
    fn round_trips_every_sheet() {
        let sheets: [(&str, &[u8]); 3] = [
            ("memao/Main/Body/body_001.png", b"one"),
            ("memao/Daily Life/HairA/haira_012.png", b"twotwo"),
            ("memao/Battle/Sword/sword_003.png", b"three!!"),
        ];
        let bytes = pack(&sheets);
        let pack = Pack::read(&bytes).unwrap();

        assert_eq!(pack.entries().len(), 3);
        for (path, want) in sheets {
            assert_eq!(pack.get(path), Some(want), "{path}");
        }
    }

    #[test]
    fn a_file_is_replaced_whole_and_leaves_no_part() {
        let dir = std::env::temp_dir().join(format!("spritepack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("a.pak");
        std::fs::write(&out, b"old").unwrap();
        let mut p = Packer::new();
        p.add("a.png", b"new".to_vec(), 1, 1);
        p.write_file(&out).unwrap();
        // A directory cannot be renamed over, so this one fails after its write.
        std::fs::create_dir(dir.join("b.pak")).unwrap();
        assert!(p.write_file(&dir.join("b.pak")).is_err());

        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(Pack::read(&bytes).unwrap().get("a.png"), Some(&b"new"[..]));
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        left.sort();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(left, ["a.pak", "b.pak"]);
    }

    /// The index has to come out sorted, because `get` binary searches it.
    #[test]
    fn index_is_sorted_whatever_order_things_were_added() {
        let bytes = pack(&[("z/z.png", b"z"), ("a/a.png", b"a"), ("m/m.png", b"m")]);
        let pack = Pack::read(&bytes).unwrap();
        let paths: Vec<_> = pack.entries().iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["a/a.png", "m/m.png", "z/z.png"]);
        // And every one of them is still findable, which is the property the
        // sort exists for rather than the sort itself.
        for p in paths {
            assert!(pack.get(p).is_some(), "{p}");
        }
    }

    #[test]
    fn a_path_that_is_not_there_is_none_rather_than_a_neighbour() {
        let bytes = pack(&[("a/a.png", b"a"), ("c/c.png", b"c")]);
        let pack = Pack::read(&bytes).unwrap();
        assert_eq!(pack.get("b/b.png"), None);
        assert_eq!(pack.get(""), None);
    }

    #[test]
    fn adding_a_path_twice_replaces_it() {
        let bytes = pack(&[("a.png", b"first"), ("a.png", b"second")]);
        let pack = Pack::read(&bytes).unwrap();
        assert_eq!(pack.entries().len(), 1);
        assert_eq!(pack.get("a.png"), Some(&b"second"[..]));
    }

    /// The owned index has to agree with the borrowed reader about where
    /// every sheet is, since the game holds the one and the tool checks with
    /// the other.
    #[test]
    fn index_and_pack_agree() {
        let sheets: [(&str, &[u8]); 3] =
            [("a/a.png", b"aaa"), ("b/b.png", b"bbbb"), ("c/c.png", b"c")];
        let bytes = pack(&sheets);
        let pack = Pack::read(&bytes).unwrap();
        let index = Index::read(&bytes).unwrap();
        for (path, want) in sheets {
            assert_eq!(pack.get(path), Some(want), "pack {path}");
            assert_eq!(index.get(&bytes, path), Some(want), "index {path}");
        }
        assert_eq!(index.get(&bytes, "nope.png"), None);
    }

    #[test]
    fn dimensions_survive() {
        let mut p = Packer::new();
        p.add("wide.png", vec![0; 4], 384, 816);
        let mut out = Vec::new();
        p.write_to(&mut out).unwrap();
        let pack = Pack::read(&out).unwrap();
        let e = pack.entry("wide.png").unwrap();
        assert_eq!((e.width, e.height), (384, 816));
    }

    #[test]
    fn refuses_something_that_is_not_a_pack() {
        assert!(matches!(
            Pack::read(b"not a pack at all"),
            Err(Error::Magic { .. })
        ));
        assert!(matches!(Pack::read(b""), Err(Error::Truncated { .. })));
    }

    #[test]
    fn refuses_a_version_it_does_not_know() {
        let mut bytes = pack(&[("a.png", b"a")]);
        bytes[4] = 99;
        assert!(matches!(
            Pack::read(&bytes),
            Err(Error::Version { found: 99, .. })
        ));
    }

    /// A container cut short must say so rather than hand back a slice of
    /// whatever happened to still be there.
    #[test]
    fn refuses_a_truncated_container() {
        let bytes = pack(&[("a.png", b"a long enough body to cut")]);
        let cut = &bytes[..bytes.len() - 10];
        if let Ok(p) = Pack::read(cut) {
            assert_eq!(p.get("a.png"), None, "a cut sheet must not read back");
        }
    }
}
