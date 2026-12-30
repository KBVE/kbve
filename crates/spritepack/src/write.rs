//! Building a container. Behind the `pack` feature, so a game build never
//! compiles it.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;

use crate::{Entry, MAGIC, VERSION};

/// Collects sheets, then writes them out as one container.
///
/// A `BTreeMap` rather than a `Vec`, for two properties the reader depends on
/// and one the build does. The index comes out sorted by path, which is what
/// makes `Pack::get`'s binary search legal. A path added twice replaces rather
/// than duplicates, so a re-run over a directory cannot produce a container
/// with two entries a search could land on either of. And the output is a
/// function of the input set rather than of the order a directory walk
/// happened to return, so packing the same art twice gives the same bytes.
#[derive(Default)]
pub struct Packer {
    sheets: BTreeMap<String, (Vec<u8>, u16, u16)>,
}

impl Packer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one sheet, by the path the game will ask for it under.
    ///
    /// `png` keeps its pixels as they were encoded and loses its notes: see
    /// [`without_notes`].
    pub fn add(&mut self, path: impl Into<String>, png: Vec<u8>, width: u16, height: u16) {
        self.sheets
            .insert(path.into(), (without_notes(png), width, height));
    }

    pub fn len(&self) -> usize {
        self.sheets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sheets.is_empty()
    }

    /// Total bytes of sheet data, before the header and index.
    pub fn payload(&self) -> u64 {
        self.sheets.values().map(|(b, _, _)| b.len() as u64).sum()
    }

    /// Writes the container.
    ///
    /// The index is built first so that every offset is known before anything
    /// is emitted -- the alternative is seeking back over the header to fill
    /// them in, which rules out writing to anything but a file.
    pub fn write_to(&self, out: &mut impl Write) -> std::io::Result<()> {
        let mut entries = Vec::with_capacity(self.sheets.len());
        let mut offset = 0u32;
        for (path, (bytes, width, height)) in &self.sheets {
            entries.push(Entry {
                path: path.clone(),
                offset,
                len: bytes.len() as u32,
                width: *width,
                height: *height,
            });
            offset += bytes.len() as u32;
        }

        let index = postcard::to_allocvec(&entries)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

        out.write_all(&MAGIC)?;
        out.write_all(&VERSION.to_le_bytes())?;
        out.write_all(&(index.len() as u32).to_le_bytes())?;
        out.write_all(&index)?;
        for (bytes, _, _) in self.sheets.values() {
            out.write_all(bytes)?;
        }
        Ok(())
    }

    /// Writes the container beside `out` and renames it, so `out` is never half a pack.
    pub fn write_file(&self, out: &Path) -> std::io::Result<()> {
        let name = out.file_name().unwrap_or_default().to_string_lossy();
        let part = out.with_file_name(format!(".{name}.{}.part", std::process::id()));
        let written = fs::File::create(&part)
            .and_then(|mut file| self.write_to(&mut file))
            .and_then(|()| fs::rename(&part, out));
        if written.is_err() {
            let _ = fs::remove_file(&part);
        }
        written
    }
}

/// A PNG without the chunks that say who made it and where: Blender writes the
/// path of the `.blend`, home directory and all. Anything else comes back as it was.
fn without_notes(png: Vec<u8>) -> Vec<u8> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    const NOTES: [&[u8]; 5] = [b"tEXt", b"zTXt", b"iTXt", b"eXIf", b"tIME"];

    if !png.starts_with(SIGNATURE) {
        return png;
    }
    let mut kept = SIGNATURE.to_vec();
    let mut rest = &png[SIGNATURE.len()..];
    while !rest.is_empty() {
        let Some((len, _)) = rest.split_first_chunk::<4>() else {
            return png;
        };
        // Length, kind and checksum are four bytes each.
        let whole = u32::from_be_bytes(*len) as usize + 12;
        let Some((chunk, after)) = rest.split_at_checked(whole) else {
            return png;
        };
        if !NOTES.contains(&&chunk[4..8]) {
            kept.extend_from_slice(chunk);
        }
        rest = after;
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = (body.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out.extend_from_slice(b"crc.");
        out
    }

    fn png(chunks: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        out.extend(chunks.concat());
        out
    }

    #[test]
    fn a_sheet_forgets_where_it_was_made_and_keeps_the_rest() {
        let head = chunk(b"IHDR", b"size");
        let colour = chunk(b"gAMA", b"0001");
        let pixels = chunk(b"IDAT", b"tEXt pixels");
        let end = chunk(b"IEND", b"");
        let told = png(&[
            head.clone(),
            chunk(b"tEXt", b"File\0/Users/someone/dragon.blend"),
            colour.clone(),
            chunk(b"eXIf", b"camera"),
            pixels.clone(),
            chunk(b"tIME", b"now"),
            end.clone(),
        ]);
        assert_eq!(without_notes(told), png(&[head, colour, pixels, end]));
    }

    #[test]
    fn what_is_not_a_whole_png_is_left_alone() {
        let mut cut = png(&[chunk(b"tEXt", b"File\0/Users/someone")]);
        cut.pop();
        assert_eq!(without_notes(cut.clone()), cut);
        assert_eq!(without_notes(b"glTF".to_vec()), b"glTF");
    }
}
