//! Reading a piece's glTF (a `.gltf` and its `.bin`, as `city_to_game.py`
//! writes them) straight from its accessors, for the bake tools under
//! `src/bin` that run without a bevy app.

// Each tool compiles this on its own and uses only some of it.
#![allow(dead_code)]

use serde_json::Value;

/// A piece's glTF document and its binary buffer.
pub fn open(gltf: &std::path::Path) -> Result<(Value, Vec<u8>), String> {
    let doc: Value =
        serde_json::from_str(&std::fs::read_to_string(gltf).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let folder = gltf.parent().ok_or("a piece has a folder")?;
    let uri = doc["buffers"][0]["uri"]
        .as_str()
        .ok_or("one external buffer")?;
    let bin = std::fs::read(folder.join(uri)).map_err(|e| e.to_string())?;
    Ok((doc, bin))
}

/// Whether the node that holds the mesh moves it: the tools take a piece's
/// mesh in the piece's own frame.
pub fn mesh_node_moved(doc: &Value) -> bool {
    doc["nodes"].as_array().is_some_and(|nodes| {
        nodes
            .iter()
            .find(|n| n.get("mesh").is_some())
            .is_some_and(|node| {
                ["matrix", "rotation", "scale", "translation"]
                    .iter()
                    .any(|key| node.get(*key).is_some())
            })
    })
}

/// A mesh's positions and its triangles, by index into them.
pub type Triangles = (Vec<[f32; 3]>, Vec<[u32; 3]>);

/// Every primitive's positions and triangles, as one mesh.
pub fn merged(doc: &Value, bin: &[u8]) -> Result<Triangles, String> {
    let (mut points, mut triangles) = (Vec::new(), Vec::new());
    for mesh in doc["meshes"].as_array().ok_or("meshes")? {
        for primitive in mesh["primitives"].as_array().ok_or("primitives")? {
            let base = points.len() as u32;
            points.extend(triples(&floats(
                doc,
                bin,
                &primitive["attributes"]["POSITION"],
                3,
            )?));
            let index = indices(doc, bin, &primitive["indices"])?;
            triangles.extend(index.as_chunks::<3>().0.iter().map(|t| t.map(|i| i + base)));
        }
    }
    Ok((points, triangles))
}

pub fn triples(flat: &[f32]) -> Vec<[f32; 3]> {
    flat.as_chunks::<3>().0.to_vec()
}

/// An accessor of `width` floats a vertex, read past any stride.
pub fn floats(doc: &Value, bin: &[u8], accessor: &Value, width: usize) -> Result<Vec<f32>, String> {
    let accessor = &doc["accessors"][accessor.as_u64().ok_or("a missing attribute")? as usize];
    if accessor["componentType"].as_u64() != Some(5126) {
        return Err("an attribute that is not f32".into());
    }
    let (start, stride, count) = laid_out(doc, accessor, width * 4)?;
    let mut out = Vec::with_capacity(count * width);
    for i in 0..count {
        for c in 0..width {
            let at = start + i * stride + c * 4;
            let bytes: [u8; 4] = bin
                .get(at..at + 4)
                .ok_or("an accessor past its buffer")?
                .try_into()
                .map_err(|_| "four bytes")?;
            out.push(f32::from_le_bytes(bytes));
        }
    }
    Ok(out)
}

pub fn indices(doc: &Value, bin: &[u8], accessor: &Value) -> Result<Vec<u32>, String> {
    let accessor = &doc["accessors"][accessor.as_u64().ok_or("no indices")? as usize];
    let size = match accessor["componentType"].as_u64() {
        Some(5121) => 1,
        Some(5123) => 2,
        Some(5125) => 4,
        _ => return Err("indices of an unknown type".into()),
    };
    let (start, stride, count) = laid_out(doc, accessor, size)?;
    (0..count)
        .map(|i| {
            let at = start + i * stride;
            let bytes = bin.get(at..at + size).ok_or("indices past their buffer")?;
            Ok(match size {
                1 => u32::from(bytes[0]),
                2 => u32::from(u16::from_le_bytes([bytes[0], bytes[1]])),
                _ => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            })
        })
        .collect()
}

/// Where an accessor's elements start, how far apart and how many.
pub fn laid_out(
    doc: &Value,
    accessor: &Value,
    packed: usize,
) -> Result<(usize, usize, usize), String> {
    let view =
        &doc["bufferViews"][accessor["bufferView"].as_u64().ok_or("a sparse accessor")? as usize];
    let start =
        view["byteOffset"].as_u64().unwrap_or(0) + accessor["byteOffset"].as_u64().unwrap_or(0);
    let stride = view["byteStride"].as_u64().map_or(packed, |s| s as usize);
    let count = accessor["count"].as_u64().ok_or("an accessor's count")? as usize;
    Ok((start as usize, stride, count))
}
