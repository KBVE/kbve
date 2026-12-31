use bevy::prelude::*;

pub const INK: Color = Color::srgb(0.84, 0.86, 0.82);
pub const FAINT: Color = Color::srgb(0.54, 0.56, 0.54);
pub const ACCENT: Color = Color::srgb(0.72, 0.64, 0.36);
/// Picked-pixel box in the preview: drawn over sprite art, so it must be a
/// colour the pack never uses.
pub const PICKED: Color = Color::srgb(1.0, 0.24, 0.62);

/// Kept apart from [`ACCENT`] so an alarm reads as a different kind of thing,
/// not just a longer bar.
pub const DANGER: Color = Color::srgb(0.80, 0.24, 0.20);

/// A war's own side, against [`DANGER`] for the enemy.
pub const OURS: Color = Color::srgb(0.30, 0.58, 0.88);

/// Fully opaque: any translucency fails over exactly the colour it was needed for.
pub const SHADOW: Color = Color::srgba(0.0, 0.0, 0.0, 1.0);

/// Behind a word drawn over the world rather than over a panel.
pub const PLATE: Color = Color::srgba(0.0, 0.0, 0.0, 0.55);

pub const PANEL: Color = Color::srgba(0.09, 0.10, 0.12, 0.94);
pub const PANEL_EDGE: Color = Color::srgb(0.30, 0.32, 0.36);
/// Also the drag handle.
pub const TITLE_BAR: Color = Color::srgb(0.15, 0.16, 0.19);

pub const CELL: Color = Color::srgb(0.16, 0.17, 0.20);
pub const CELL_EMPTY: Color = Color::srgb(0.12, 0.13, 0.15);
pub const CELL_EDGE: Color = Color::srgb(0.26, 0.28, 0.32);
pub const CELL_HOVER: Color = Color::srgb(0.24, 0.26, 0.32);

pub const CELL_SIZE: f32 = 44.0;

/// The picture is cropped to the garment first (see `memao::framed`), so it can fill the square.
pub const ICON_SIZE: f32 = CELL_SIZE - EDGE * 4.0;
pub const GAP: f32 = 4.0;
pub const PAD: f32 = 10.0;
pub const ROW_GAP: f32 = 6.0;
pub const EDGE: f32 = 1.0;
pub const RADIUS: f32 = 4.0;
pub const TITLE_HEIGHT: f32 = 22.0;
/// A close box, and the title bar that holds it, once a finger is in use.
pub const THUMB: f32 = 40.0;

/// Caps the tooltip width so sentence-length descriptions wrap to two or three lines.
pub const TIP_WIDTH: f32 = 208.0;

pub const TIP_GAP: f32 = 14.0;

/// Tooltip fade time, in seconds.
pub const TIP_FADE: f32 = 0.11;

/// Pixels the tooltip rises while it fades in.
pub const TIP_RISE: f32 = 5.0;

/// Bevy's root-node sort is stable on z alone, so anything left at the default
/// keeps archetype order, which shifts as components change. Layers are
/// therefore explicit; the world, HUD and hotbar stay at 0.
/// Over the hotbar but under a window, which a thumb has to be able to close.
pub const TOUCH_LAYER: i32 = 5;
/// Over the hud, under any window opened on top of it.
pub const MAP_LAYER: i32 = 8;
pub const PANEL_LAYER: i32 = 10;
/// The start menu covers the world and every window.
pub const MENU_LAYER: i32 = 50;
/// Options open over the start menu as well as over the world.
pub const OPTIONS_LAYER: i32 = 60;
pub const TIP_LAYER: i32 = 100;

/// The brand's own, for the start menu and the options: brass on ink, read
/// in parchment. See `web/astro/public/branding/README.md`.
pub const BRASS: Color = Color::srgb_u8(0xd4, 0xa7, 0x3c);
pub const BRASS_DIM: Color = Color::srgb_u8(0x7a, 0x60, 0x28);
pub const PARCHMENT: Color = Color::srgb_u8(0xe8, 0xdc, 0xc8);
pub const STEEL: Color = Color::srgb_u8(0x9e, 0x94, 0x80);
pub const INK_DEEP: Color = Color::srgb_u8(0x15, 0x13, 0x1c);
/// Behind the menu's words, over the world it stands on.
pub const SCRIM: Color = Color::srgba_u8(0x0b, 0x0a, 0x10, 0xd8);
pub const PLATE_REST: Color = Color::srgba_u8(0x22, 0x1e, 0x2b, 0xe8);
pub const PLATE_FOCUS: Color = Color::srgba_u8(0x3b, 0x25, 0x66, 0xf0);
pub const PLATE_PRESSED: Color = Color::srgba_u8(0x15, 0x13, 0x1c, 0xff);
pub const PLATE_EDGE: Color = Color::srgb_u8(0x3e, 0x37, 0x4a);
/// A choice that cannot be made yet.
pub const PLATE_SHUT: Color = Color::srgba_u8(0x1a, 0x18, 0x20, 0xd0);

/// The smallest window the interface is laid out for, not the one it was drawn
/// at. Read by `fit_ui_to_window`, which is the only thing that may divide by
/// it.
///
/// It was 1280x720 -- the window the sizes below were picked in -- which made
/// that window the largest one to be drawn at 1.0. A laptop panel is about
/// 1.15 of it once browser chrome is off, so it rounded back down to 1.0 while
/// a 4k display got 2.0, and the same interface was half the size on the
/// screen held closest. Sized as a floor instead, every display gets the
/// largest scale that still leaves room for a panel.
pub const BASE: Vec2 = Vec2::new(900.0, 540.0);

pub const TITLE_TEXT: f32 = 13.0;
pub const TEXT: f32 = 12.0;
pub const SMALL_TEXT: f32 = 11.0;

/// The site's faces (`web/astro/astro.config.mjs`), so the game and its page
/// read as one thing. Both are SIL OFL 1.1, licences beside the files, and
/// shipped unmodified: a subset is a Modified Version, and the OFL then
/// forbids the reserved names. Built in rather than packed, so a build
/// without the pack still has words.
const BODY_FACE: &[u8] = include_bytes!("fonts/Lora.ttf");
const DISPLAY_FACE: &[u8] = include_bytes!("fonts/PlayfairDisplay.ttf");

/// Titles and headings. The body face takes bevy's default handle, so every
/// `TextFont` left at its default is set in it without being told.
pub const DISPLAY: Handle<Font> = bevy::asset::uuid_handle!("6a3c1f0e-7b52-4d2e-9a61-2f8e5c0d4b17");

pub fn display(size: f32) -> TextFont {
    TextFont {
        font: DISPLAY.into(),
        font_size: bevy::text::FontSize::Px(size),
        weight: bevy::text::FontWeight::SEMIBOLD,
        ..default()
    }
}

/// Without `TextPlugin` (a bare test `App`) there is nothing to put them in.
pub fn install_faces(app: &mut App) {
    let Some(mut fonts) = app.world_mut().get_resource_mut::<Assets<Font>>() else {
        return;
    };
    fonts
        .insert(AssetId::default(), Font::from_bytes(BODY_FACE.to_vec()))
        .expect("a uuid id is always insertable");
    fonts
        .insert(&DISPLAY, Font::from_bytes(DISPLAY_FACE.to_vec()))
        .expect("a uuid id is always insertable");
}
