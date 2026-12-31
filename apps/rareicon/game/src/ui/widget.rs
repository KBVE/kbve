use bevy::prelude::*;
use bevy::text::FontSize;

use super::theme;

pub fn row(gap: f32) -> impl Bundle {
    Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: Val::Px(gap),
        ..default()
    }
}

pub fn column(gap: f32) -> impl Bundle {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(gap),
        ..default()
    }
}

pub fn label(text: impl Into<String>, size: f32, colour: Color) -> impl Bundle {
    (
        Text::new(text.into()),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(colour),
    )
}

/// Fixed width so a changing value does not reflow the row it sits in.
pub fn fixed_label(text: impl Into<String>, size: f32, colour: Color, width: f32) -> impl Bundle {
    (
        label(text, size, colour),
        Node {
            width: Val::Px(width),
            ..default()
        },
    )
}

/// Kept on the square so the hover system knows what colour to restore without
/// asking the panel that built it.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    Empty,
    Holding,
}

impl Fill {
    pub fn resting(self) -> Color {
        self.colours().0
    }

    fn colours(self) -> (Color, Color) {
        match self {
            Fill::Empty => (theme::CELL_EMPTY, theme::CELL_EDGE),
            Fill::Holding => (theme::CELL, theme::CELL_EDGE),
        }
    }
}

/// For text over the world rather than a panel. A whole-pixel, opaque offset:
/// a blurred shadow under an eleven-pixel glyph is a smudge.
pub fn shadowed(text: impl Into<String>, size: f32, colour: Color) -> impl Bundle {
    (
        label(text, size, colour),
        TextShadow {
            offset: Vec2::splat(1.0),
            color: theme::SHADOW,
        },
    )
}

/// For a word that must read over anything: a shadow only darkens one edge, so
/// mixed backgrounds under one word still defeat it. The shadow stays on top.
pub fn plated(text: impl Into<String>, size: f32, colour: Color) -> impl Bundle {
    (
        shadowed(text, size, colour),
        Node {
            padding: UiRect::axes(Val::Px(3.0), Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(2.0)),
            ..default()
        },
        BackgroundColor(theme::PLATE),
    )
}

/// The one frame: a caller says how its contents lie, never how it looks.
pub fn framed(node: Node) -> impl Bundle {
    (
        Node {
            border: UiRect::all(Val::Px(theme::EDGE)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS)),
            ..node
        },
        BackgroundColor(theme::PANEL),
        BorderColor::all(theme::PANEL_EDGE),
    )
}

/// Where a board stands over the hotbar, centred. It takes no press of its
/// own, so only what is on it stops the pointer.
pub fn stage() -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Percent(18.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
        GlobalZIndex(theme::PANEL_LAYER),
    )
}

pub fn cell(fill: Fill) -> impl Bundle {
    sized_cell(fill, theme::CELL_SIZE, theme::CELL_SIZE)
}

/// A caller cannot add a second `Node` beside [`cell`]'s: two in one bundle
/// panics at spawn.
pub fn sized_cell(fill: Fill, width: f32, height: f32) -> impl Bundle {
    let (background, edge) = fill.colours();
    (
        Node {
            width: Val::Px(width),
            height: Val::Px(height),
            border: UiRect::all(Val::Px(theme::EDGE)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(background),
        BorderColor::all(edge),
    )
}
