//! Each card's cell of its sheet, its tint and its wounds, held in a row of
//! one texture that its material reads by the card's `MeshTag`.
//!
//! A material per face -- sheet, cell and tint -- made every step of every
//! figure's walk a new material, prepared and bound again: traced, a quarter
//! of a second of the render thread every second. With the face in a row of
//! its own, a material is a sheet and nothing else, made once. The texture is
//! never changed as an asset; the rows that changed are written in place.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
    TextureDimension, TextureFormat,
};
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};

pub const TABLE: Handle<Image> = uuid_handle!("e281aa45-f56f-4a32-b2c0-351c1f11dbe5");

/// Texels across the texture; a card is two of them.
pub const WIDE: u32 = 2048;
const TALL: u32 = 32;
/// Cards held at once: far more than sprites are ever dealt.
pub const HELD: u32 = WIDE * TALL / 2;

/// A card's two texels: its turn, then its shift, its tint as four sRGB
/// bytes, and its wounds as `actor::blood::Bloodied` packs them.
pub type Row = [u32; 8];

/// What every card shows, and the rows written since the render world last
/// took them.
#[derive(Resource)]
pub struct Table {
    rows: Vec<Row>,
    free: Vec<u32>,
    sent: Vec<(u32, Row)>,
}

impl Default for Table {
    fn default() -> Self {
        Self {
            rows: vec![[0; 8]; HELD as usize],
            free: (0..HELD).rev().collect(),
            sent: Vec::new(),
        }
    }
}

impl Table {
    /// A row for a new card, if any is left.
    pub fn take(&mut self) -> Option<u32> {
        self.free.pop()
    }

    pub fn give(&mut self, slot: u32) {
        self.free.push(slot);
    }

    pub fn row(&self, slot: u32) -> Row {
        self.rows[slot as usize]
    }

    /// Only a real change is sent.
    pub fn write(&mut self, slot: u32, row: Row) {
        if self.rows[slot as usize] != row {
            self.rows[slot as usize] = row;
            self.sent.push((slot, row));
        }
    }

    /// The face of `row`, keeping its wounds.
    pub fn face(&mut self, slot: u32, turn: Vec4, shift: Vec2, tint: [u8; 4]) {
        let mut row = self.row(slot);
        row[..4].copy_from_slice(&turn.to_array().map(f32::to_bits));
        row[4] = shift.x.to_bits();
        row[5] = shift.y.to_bits();
        row[6] = u32::from_le_bytes(tint);
        self.write(slot, row);
    }

    /// The wounds of `row`, keeping its face.
    pub fn wounds(&mut self, slot: u32, wounds: u32) {
        let mut row = self.row(slot);
        row[7] = wounds;
        self.write(slot, row);
    }
}

/// The render world's copy, and of each of its texture rows the span of
/// texels gone stale, first to past the last.
#[derive(Resource)]
struct Mirror {
    texels: Vec<u32>,
    stale: Vec<Option<(u32, u32)>>,
}

impl Default for Mirror {
    fn default() -> Self {
        Self {
            texels: vec![0; (WIDE * TALL * 4) as usize],
            stale: vec![None; TALL as usize],
        }
    }
}

pub struct TablePlugin;

impl Plugin for TablePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Table>().add_systems(Startup, make);
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .init_resource::<Mirror>()
                .add_systems(ExtractSchedule, take)
                .add_systems(Render, send.in_set(RenderSystems::PrepareResources));
        }
    }
}

fn make(mut images: ResMut<Assets<Image>>) {
    let image = Image::new_fill(
        Extent3d {
            width: WIDE,
            height: TALL,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 16],
        TextureFormat::Rgba32Uint,
        RenderAssetUsages::RENDER_WORLD,
    );
    let _ = images.insert(TABLE.id(), image);
}

fn take(mut main: ResMut<MainWorld>, mut mirror: ResMut<Mirror>) {
    let Some(mut table) = main.get_resource_mut::<Table>() else {
        return;
    };
    if table.sent.is_empty() {
        return;
    }
    for (slot, row) in std::mem::take(&mut table.sent) {
        let at = slot as usize * 8;
        mirror.texels[at..at + 8].copy_from_slice(&row);
        let (tall, across) = ((slot * 2 / WIDE) as usize, slot * 2 % WIDE);
        let span = mirror.stale[tall].get_or_insert((across, across + 2));
        *span = (span.0.min(across), span.1.max(across + 2));
    }
}

/// The rows that changed and the columns any of them changed in, in one
/// write: a card at a time was a write a card, thousands of them; a whole row
/// whenever any of it changed was thirty-two kilobytes a write, and a staging
/// buffer as big made and freed for each; a write a row was still a staging
/// buffer each, and most frames change a few rows' cards in the same columns.
fn send(mut mirror: ResMut<Mirror>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    let Some(target) = images.get(TABLE.id()) else {
        return;
    };
    let Mirror { texels, stale } = &mut *mirror;
    let mut rows: Option<(usize, usize)> = None;
    let mut columns: Option<(u32, u32)> = None;
    for (y, stale) in stale.iter_mut().enumerate() {
        let Some((from, to)) = stale.take() else {
            continue;
        };
        rows = Some(rows.map_or((y, y), |(top, _)| (top, y)));
        columns = Some(columns.map_or((from, to), |(was, until)| (was.min(from), until.max(to))));
    }
    let (Some((top, bottom)), Some((from, to))) = (rows, columns) else {
        return;
    };
    let mut bytes = Vec::with_capacity((bottom - top + 1) * (to - from) as usize * 16);
    for y in top..=bottom {
        let start = (y * WIDE as usize + from as usize) * 4;
        let end = (y * WIDE as usize + to as usize) * 4;
        for texel in &texels[start..end] {
            bytes.extend_from_slice(&texel.to_le_bytes());
        }
    }
    queue.write_texture(
        TexelCopyTextureInfo {
            texture: &target.texture,
            mip_level: 0,
            origin: Origin3d {
                x: from,
                y: top as u32,
                z: 0,
            },
            aspect: TextureAspect::All,
        },
        &bytes,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some((to - from) * 16),
            rows_per_image: None,
        },
        Extent3d {
            width: to - from,
            height: (bottom - top + 1) as u32,
            depth_or_array_layers: 1,
        },
    );
}
