//! A piece of a screen eased between how it looks at rest and lit, and in
//! and out of being shown; after the state weights of bevy_lunex (MIT/Apache).

use std::sync::atomic::{AtomicBool, Ordering};

use bevy::picking::hover::Hovered;
use bevy::prelude::*;

/// Per second toward lit and back, and toward shown and gone.
const LIGHTS: f32 = 14.0;
const DIMS: f32 = 4.0;
const SHOWS: f32 = 3.5;
const GOES: f32 = 6.0;
/// Where a piece comes in from and goes out to unless told, laid-out pixels.
const ENTERS: Vec2 = Vec2::new(-36.0, 0.0);

/// Whether the player would have the screens hold still.
static STILL: AtomicBool = AtomicBool::new(false);

pub fn still() -> bool {
    STILL.load(Ordering::Relaxed)
}

pub fn hold_still(on: bool) {
    STILL.store(on, Ordering::Relaxed);
}

/// How lit and how shown, and which way each is going.
#[derive(Component, Clone, Debug, Default)]
pub struct Ease {
    lit: f32,
    shown: f32,
    lights: bool,
    shows: bool,
    wait: f32,
}

impl Ease {
    /// Coming in after `wait` seconds.
    pub fn after(wait: f32) -> Self {
        Self {
            shows: true,
            wait,
            ..default()
        }
    }

    /// There already, not coming in.
    pub fn shown() -> Self {
        Self {
            shown: 1.0,
            shows: true,
            ..default()
        }
    }

    /// Seconds before it starts coming in.
    pub fn waiting(&self) -> f32 {
        self.wait.max(0.0)
    }

    /// Whether it is going toward lit.
    pub fn lights(&self) -> bool {
        self.lights
    }

    pub fn light(&mut self, on: bool) {
        self.lights = on;
    }

    pub fn lit(&self) -> f32 {
        smooth(self.lit)
    }

    pub fn showing(&self) -> f32 {
        smooth(self.shown)
    }

    fn gone(&self) -> bool {
        !self.shows && self.shown <= 0.0
    }

    /// One step of `dt` seconds; whether anything moved.
    fn step(&mut self, dt: f32) -> bool {
        if self.wait > 0.0 {
            self.wait -= dt;
            return false;
        }
        let toward = |at: f32, on: bool, up: f32, down: f32| match on {
            true => (at + up * dt).min(1.0),
            false => (at - down * dt).max(0.0),
        };
        let lit = toward(self.lit, self.lights, LIGHTS, DIMS);
        let shown = toward(self.shown, self.shows, SHOWS, GOES);
        let moved = lit != self.lit || shown != self.shown;
        self.lit = lit;
        self.shown = shown;
        moved
    }
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// How a piece looks: its fill (a box's or an image's), edge, glow, words'
/// colour, and how far it stands from its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub fill: Color,
    pub edge: Color,
    pub glow: Color,
    pub ink: Color,
    pub shift: Vec2,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            fill: Color::NONE,
            edge: Color::NONE,
            glow: Color::NONE,
            ink: Color::NONE,
            shift: Vec2::ZERO,
        }
    }
}

impl Look {
    fn mix(&self, lit: &Look, t: f32) -> Look {
        Look {
            fill: self.fill.mix(&lit.fill, t),
            edge: self.edge.mix(&lit.edge, t),
            glow: self.glow.mix(&lit.glow, t),
            ink: self.ink.mix(&lit.ink, t),
            shift: self.shift.lerp(lit.shift, t),
        }
    }
}

#[derive(Component, Clone, Copy, Debug)]
#[require(Ease, UiTransform)]
pub struct Looks {
    pub rest: Look,
    pub lit: Look,
    /// Where it comes in from, laid-out pixels off its place.
    pub from: Vec2,
}

impl Looks {
    pub fn new(rest: Look, lit: Look) -> Self {
        Self {
            rest,
            lit,
            from: ENTERS,
        }
    }

    /// The same lit as not, fading in where it stands.
    pub fn still(look: Look) -> Self {
        Self {
            rest: look,
            lit: look,
            from: Vec2::ZERO,
        }
    }
}

/// A part coloured as another piece is lit and shown: an edge, words, or a
/// dark fading out ([`super::scrim`]).
#[derive(Component, Clone, Copy, Debug)]
pub struct Tint {
    pub by: Entity,
    pub rest: Color,
    pub lit: Color,
}

/// Cannot be pressed, so is never lit.
#[derive(Component)]
pub struct Held;

/// Goes out, and is gone once all of it has.
#[derive(Component)]
pub struct Leaving;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (hover, step, look, tint, leave)
            .chain()
            .before(bevy::ui::UiSystems::Prepare),
    );
}

fn hover(mut pieces: Query<(&Hovered, &mut Ease, Has<Held>), Changed<Hovered>>) {
    for (hovered, mut ease, held) in &mut pieces {
        ease.light(hovered.get() && !held);
    }
}

fn step(time: Res<Time<Real>>, mut pieces: Query<&mut Ease>) {
    // All the way at once, when held still.
    let dt = match still() {
        true => 10.0,
        false => time.delta_secs().min(0.1),
    };
    for mut ease in &mut pieces {
        if ease.bypass_change_detection().step(dt) {
            ease.set_changed();
        }
    }
}

fn faded(colour: Color, shown: f32) -> Color {
    colour.with_alpha(colour.alpha() * shown)
}

type Painted<'a> = (
    &'a Ease,
    &'a Looks,
    &'a mut UiTransform,
    Option<&'a mut BackgroundColor>,
    Option<&'a mut BorderColor>,
    Option<&'a mut BoxShadow>,
    Option<&'a mut ImageNode>,
    Option<&'a mut TextColor>,
);

type Moved = Or<(Changed<Ease>, Changed<Looks>)>;

fn look(mut pieces: Query<Painted, Moved>) {
    for (ease, looks, mut at, fill, edge, glow, image, ink) in &mut pieces {
        let shown = ease.showing();
        let now = looks.rest.mix(&looks.lit, ease.lit());
        let shift = match still() {
            true => Vec2::ZERO,
            false => now.shift + looks.from * (1.0 - shown),
        };
        at.translation = Val2::px(shift.x * super::scale(), shift.y * super::scale());
        if let Some(mut fill) = fill {
            fill.0 = faded(now.fill, shown);
        }
        if let Some(mut image) = image {
            image.color = faded(now.fill, shown);
        }
        if let Some(mut edge) = edge {
            *edge = BorderColor::all(faded(now.edge, shown));
        }
        if let Some(mut glow) = glow
            && let Some(style) = glow.0.first_mut()
        {
            style.color = faded(now.glow, shown);
        }
        if let Some(mut ink) = ink {
            ink.0 = faded(now.ink, shown);
        }
    }
}

#[allow(clippy::type_complexity)]
fn tint(
    eases: Query<Ref<Ease>>,
    mut parts: Query<(
        Ref<Tint>,
        Option<&mut TextColor>,
        Option<&mut ImageNode>,
        Option<&mut BackgroundGradient>,
    )>,
) {
    for (tint, ink, image, scrim) in &mut parts {
        let Ok(ease) = eases.get(tint.by) else {
            continue;
        };
        if !ease.is_changed() && !tint.is_added() {
            continue;
        }
        let colour = faded(tint.rest.mix(&tint.lit, ease.lit()), ease.showing());
        if let Some(mut ink) = ink {
            ink.0 = colour;
        }
        if let Some(mut image) = image {
            image.color = colour;
        }
        if let Some(mut scrim) = scrim {
            for gradient in &mut scrim.0 {
                if let Gradient::Linear(scrim) = gradient {
                    for stop in &mut scrim.stops {
                        let clear = stop.point == Val::Percent(100.0);
                        stop.color = if clear {
                            colour.with_alpha(0.0)
                        } else {
                            colour
                        };
                    }
                }
            }
        }
    }
}

fn leave(
    mut commands: Commands,
    leaving: Query<Entity, With<Leaving>>,
    children: Query<&Children>,
    mut eases: Query<&mut Ease>,
) {
    for root in &leaving {
        let mut gone = true;
        for piece in std::iter::once(root).chain(children.iter_descendants(root)) {
            if let Ok(mut ease) = eases.get_mut(piece) {
                if ease.shows {
                    ease.shows = false;
                    ease.wait = 0.0;
                }
                gone &= ease.gone();
            }
        }
        if gone {
            commands.entity(root).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_lights_quickly_and_dims_slowly() {
        let mut ease = Ease::shown();
        ease.light(true);
        for _ in 0..3 {
            ease.step(1.0 / 60.0);
        }
        assert!((ease.lit - 3.0 * LIGHTS / 60.0).abs() < 1e-5);
        for _ in 0..3 {
            ease.step(1.0 / 60.0);
        }
        assert_eq!(ease.lit, 1.0, "lit within a tenth of a second");
        ease.light(false);
        ease.step(0.1);
        assert!((ease.lit - (1.0 - DIMS * 0.1)).abs() < 1e-5);
    }

    #[test]
    fn a_piece_waits_its_turn_to_come_in_and_then_goes() {
        let mut ease = Ease::after(0.2);
        assert!(!ease.step(0.1));
        assert!(!ease.step(0.1));
        assert_eq!(ease.shown, 0.0);
        for _ in 0..60 {
            ease.step(1.0 / 30.0);
        }
        assert_eq!(ease.showing(), 1.0);
        ease.shows = false;
        for _ in 0..30 {
            ease.step(1.0 / 30.0);
        }
        assert!(ease.gone());
    }

    #[test]
    fn a_held_button_is_never_lit() {
        let mut app = App::new();
        app.add_systems(Update, hover);
        let held = app
            .world_mut()
            .spawn((Hovered(true), Ease::shown(), Held))
            .id();
        let free = app.world_mut().spawn((Hovered(true), Ease::shown())).id();
        app.update();
        assert!(!app.world().get::<Ease>(held).unwrap().lights);
        assert!(app.world().get::<Ease>(free).unwrap().lights);
    }
}
