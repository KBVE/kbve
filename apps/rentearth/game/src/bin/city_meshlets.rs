//! Turn the city's opaque pieces into meshlet meshes, once, ahead of time:
//! run by `bake/export_city.sh` after `city_to_game.py`.
//!
//!     cargo run -p rentearth --features meshlet-bake --bin city_meshlets -- <assets/city>
//!
//! For each piece `city.json` marks `opaque`, each primitive of its `.gltf` is
//! read straight from the file (position, normal, first UV and tangent, as
//! meshlets take, with its indices), built into a `MeshletMesh` (slow: this is why it
//! is done here and not at startup) and saved beside the piece as
//! `<piece>.<primitive>.meshlet_mesh`. `city.json` then lists, per piece, each
//! meshlet file and the glTF material it is drawn with, for the game to pair
//! them.
//!
//! Every piece uses one position quantization, so pieces set side by side
//! snap to the same grid.

use std::path::{Path, PathBuf};

use bevy::asset::io::Writer;
use bevy::asset::saver::{AssetSaver, SavedAsset};
use bevy::asset::{AssetPath, RenderAssetUsages};
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::pbr::experimental::meshlet::{
    MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR, MeshletMesh, MeshletMeshSaver,
};
use serde_json::Value;

#[path = "shared/gltf.rs"]
mod gltf;
use gltf::{floats, indices, triples};

fn main() {
    // from_mesh builds its clusters on the async compute pool.
    bevy::tasks::AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: city_meshlets <assets/city>"),
    );
    let index_path = dir.join("city.json");
    let mut city: Value =
        serde_json::from_str(&std::fs::read_to_string(&index_path).expect("city.json reads"))
            .expect("city.json parses");
    let names: Vec<String> = city["pieces"]
        .as_object()
        .expect("city.json has pieces")
        .iter()
        .filter(|(_, piece)| piece["opaque"].as_bool() == Some(true))
        .map(|(name, _)| name.clone())
        .collect();
    let (mut made, mut failed) = (0, 0);
    // Panics are reported once per piece below, not as a backtrace each.
    std::panic::set_hook(Box::new(|_| {}));
    for name in &names {
        let gltf = dir.join(
            city["pieces"][name]["gltf"]
                .as_str()
                .expect("piece has a gltf"),
        );
        // Bevy's builder checks each LOD sphere sits inside its parent to a
        // fixed 0.1 mm, and asserts rather than erring. A mesh kilometres
        // across rounds past that in f32 (a 2 km radius has 0.24 mm steps), so
        // a failing piece is built again at a power-of-two fraction of its size
        // (exact in floating point) for the game to scale back up. One that
        // still fails is drawn the standard way.
        let converted = SHRINKS
            .iter()
            .map(|&shrink| {
                std::panic::catch_unwind(|| convert(&gltf, name, shrink)).unwrap_or_else(|panic| {
                    let said = panic
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                        .unwrap_or_default();
                    Err(format!("the meshlet builder gave up: {said}"))
                })
            })
            .find(Result::is_ok)
            .unwrap_or_else(|| Err("the meshlet builder gave up at every size".into()));
        match converted {
            Ok(meshlets) => {
                made += meshlets.len();
                city["pieces"][name]["meshlets"] = Value::Array(meshlets);
            }
            Err(error) => {
                // Drawn the standard way instead: not opaque as far as
                // meshlets go.
                eprintln!("city_meshlets: {name}: {error}");
                city["pieces"][name]["opaque"] = Value::Bool(false);
                failed += 1;
            }
        }
    }
    std::fs::write(
        &index_path,
        serde_json::to_string(&city).expect("city.json encodes"),
    )
    .expect("city.json writes");
    println!(
        "city_meshlets: {made} meshlet meshes from {} pieces, {failed} left standard",
        names.len()
    );
}

/// Each primitive of a piece as a meshlet mesh beside it, and what it is
/// drawn with: `{file, material}`.
/// How much smaller a piece is built when its own size fails, tried in turn.
const SHRINKS: [f32; 4] = [1.0, 8.0, 64.0, 512.0];

fn convert(gltf: &Path, name: &str, shrink: f32) -> Result<Vec<Value>, String> {
    let (doc, bin) = gltf::open(gltf)?;
    let folder = gltf.parent().ok_or("a piece has a folder")?;
    if gltf::mesh_node_moved(&doc) {
        return Err("its mesh node is moved; meshlets are drawn at the piece's own frame".into());
    }
    let mut out = Vec::new();
    let mut at = 0;
    for mesh in doc["meshes"].as_array().ok_or("meshes")? {
        for primitive in mesh["primitives"].as_array().ok_or("primitives")? {
            let attributes = &primitive["attributes"];
            let position = floats(&doc, &bin, &attributes["POSITION"], 3)?;
            let normal = floats(&doc, &bin, &attributes["NORMAL"], 3)?;
            let uv = floats(&doc, &bin, &attributes["TEXCOORD_0"], 2)?;
            let indices = indices(&doc, &bin, &primitive["indices"])?;
            let mut built = Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::default(),
            );
            let position: Vec<f32> = position.iter().map(|p| p / shrink).collect();
            built.insert_attribute(Mesh::ATTRIBUTE_POSITION, triples(&position));
            built.insert_attribute(Mesh::ATTRIBUTE_NORMAL, triples(&normal));
            built.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv.as_chunks::<2>().0.to_vec());
            if !attributes["TANGENT"].is_null() {
                let tangent = floats(&doc, &bin, &attributes["TANGENT"], 4)?;
                built
                    .insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangent.as_chunks::<4>().0.to_vec());
            }
            built.insert_indices(Indices::U32(indices));
            let meshlet =
                MeshletMesh::from_mesh(&built, MESHLET_DEFAULT_VERTEX_POSITION_QUANTIZATION_FACTOR)
                    .map_err(|e| format!("primitive {at}: {e:?}"))?;
            let file = format!("{name}.{at}.meshlet_mesh");
            save(&meshlet, &folder.join(&file))?;
            out.push(serde_json::json!({
                "file": format!("pieces/{file}"),
                // Built this many times smaller; spawn it scaled by this.
                "scale": shrink,
                "material": primitive.get("material").cloned().unwrap_or(Value::Null),
            }));
            at += 1;
        }
    }
    Ok(out)
}

fn save(meshlet: &MeshletMesh, path: &Path) -> Result<(), String> {
    let mut bytes: Vec<u8> = Vec::new();
    {
        let writer: &mut Writer = &mut bytes;
        bevy::tasks::block_on(MeshletMeshSaver.save(
            writer,
            SavedAsset::from_asset(meshlet),
            &(),
            AssetPath::from_path(path),
        ))
        .map_err(|e| e.to_string())?;
    }
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}
