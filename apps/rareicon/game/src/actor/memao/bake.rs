//! A figure drawn as one card: its worn layers composited, a strip of a row
//! at a time, onto pages shared by every figure in sight.
//!
//! As a card a layer, a figure was a dozen cards and a dozen sheets: a dozen
//! times every per-card cost, and a sheet each the renderer could not batch
//! across. A strip is one row of a set -- a facing's frames of one doing --
//! painted and stacked in that facing's order on a worker, the first time a
//! look shows it, and kept by the look, so everyone wearing the same is drawn
//! from the same pixels. Until its strip is ready a figure is drawn from its
//! layers as before, so nothing is ever missing while it bakes.
//!
//! Once a figure is drawn whole its layers are let go ([`Hollow`]), body aside:
//! a dozen entities riding with every body, hidden, were most of what an army
//! cost. What a strip is made of is read from the look, so nothing here needs
//! them; they are hung again only if no strip comes.

use std::hash::{Hash, Hasher};

use crate::iso::Sprite;
use crate::iso::outline::Inked;
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageLoaderSettings, ImageSampler};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
    TextureDimension, TextureFormat,
};
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};
use bevy::sprite::Anchor;
use bevy::tasks::futures_lite::future::{block_on, poll_once};
use bevy_tasker::SpawnedTask;

use super::{
    CELL, COLUMNS, Doing, Facing, LAYERS, Look, MemaoAnim, MemaoLayer, MemaoRig, Paint, Set, Shown,
    sheet_path,
};
use super::{Held, forget_unwanted};

/// The one sprite of a rig that draws the whole figure once it is baked.
#[derive(Component)]
pub struct Whole;

/// Drawn whole, with every layer but the body let go. [`super::refit`] is what
/// takes them down and hangs them again.
#[derive(Component, Default, PartialEq)]
pub struct Hollow(pub(super) bool);

/// What a look is baked from, worked out when the look or the set changes: a
/// path formatted and hashed for every layer of every body every frame was
/// most of what [`bake`] cost.
#[derive(Component, Default)]
pub struct Wears {
    worn: Vec<Worn>,
    look: u64,
    /// Frames its strip has been there, and has not.
    whole: u8,
    wanting: u8,
    /// Frames it has been going from its card to its layers.
    handing: u8,
}

impl Wears {
    fn of(&mut self, look: &Look, set: Set) {
        self.worn = LAYERS
            .iter()
            .enumerate()
            .filter(|(_, layer)| set.draws(layer.folder))
            .filter_map(|(at, layer)| {
                Some(Worn {
                    at,
                    path: sheet_path(set, layer.folder, look.pick(at)?),
                    paint: look.paint_at(at),
                })
            })
            .collect();
        self.look = look_of(set, &self.worn);
    }
}

/// Frames a hollow figure stands in its last strip waiting on its next, as a
/// worker bakes it, before its layers are hung to draw it instead.
const PATIENCE: u8 = 30;

/// Frames a new card takes to be dealt and placed. One way of drawing a figure
/// stays up that long under the other, or the figure blinks out between them.
const HANDOVER: u8 = 3;

/// Figures let go of their layers in one frame: an army raised at once would
/// despawn every layer it has on the same one.
const HOLLOWED_A_FRAME: usize = 32;

/// Pixels a side of a page.
const PAGE: u32 = 2048;
/// Pages held at most: past them a figure is drawn from its layers.
const PAGES: usize = 4;
/// Frames a strip goes undrawn before its place may be given to another.
const UNDRAWN: u64 = 120;
/// A strip: a row of a set, every column of it.
const STRIP: UVec2 = UVec2::new(CELL.x * COLUMNS, CELL.y);

/// One row of one set, as a look wears it seen from one facing.
type StripKey = (u64, u8, u32, u8);

#[derive(Clone, Copy)]
struct Strip {
    ink: [Rect; COLUMNS as usize],
    page: usize,
    at: UVec2,
}

#[derive(Resource, Default)]
pub(super) struct Pages {
    images: Vec<Handle<Image>>,
    /// Where the next strip goes on the last page.
    next: UVec2,
    strips: HashMap<StripKey, Strip>,
    baking: HashMap<StripKey, SpawnedTask<(Vec<u8>, [Rect; COLUMNS as usize])>>,
    /// The grey sheets, by path, read back on the worker.
    greys: HashMap<String, Held>,
    /// Strips written since the render world last took them.
    blits: Vec<(Handle<Image>, UVec2, Vec<u8>)>,
    /// The frame each strip was last drawn on, and this frame.
    drawn: HashMap<StripKey, u64>,
    frame: u64,
    /// Said once: every page is full of strips drawn too lately to let go.
    said_full: bool,
}

impl Pages {
    /// Every strip let go, to be baked again from greys a save has changed.
    #[cfg(feature = "dev")]
    pub(super) fn forget(&mut self) {
        self.images.clear();
        self.next = UVec2::ZERO;
        self.strips.clear();
        self.baking.clear();
        self.greys.clear();
        self.blits.clear();
        self.drawn.clear();
        self.said_full = false;
    }

    pub(super) fn forget_greys(&mut self, now: f64, wanted: impl Fn(&str) -> bool) {
        forget_unwanted(&mut self.greys, now, |path, _| wanted(path));
    }

    /// Room for one more strip: on the last page or a new one while there
    /// are fewer than [`PAGES`], then in place of whichever strip has gone
    /// longest undrawn, if that is long enough that letting it go does not
    /// only bake it again on the next frame.
    fn room(&mut self, images: &mut Assets<Image>) -> Option<Strip> {
        if (self.images.is_empty() || self.next.y + STRIP.y > PAGE) && self.images.len() >= PAGES {
            let frame = self.frame;
            let oldest = self
                .drawn
                .iter()
                .filter(|(_, at)| frame.saturating_sub(**at) > UNDRAWN)
                .min_by_key(|(_, at)| **at)
                .map(|(key, _)| *key);
            let Some(oldest) = oldest else {
                if !self.said_full {
                    warn!("memao: every bake page is in use; figures are drawn from their layers");
                    self.said_full = true;
                }
                return None;
            };
            self.drawn.remove(&oldest);
            return self.strips.remove(&oldest);
        }
        if self.images.is_empty() || self.next.y + STRIP.y > PAGE {
            let mut page = Image::new_fill(
                Extent3d {
                    width: PAGE,
                    height: PAGE,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                &[0; 4],
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            );
            page.sampler = ImageSampler::nearest();
            self.images.push(images.add(page));
            self.next = UVec2::ZERO;
        }
        let strip = Strip {
            ink: [Rect::EMPTY; COLUMNS as usize],
            page: self.images.len() - 1,
            at: self.next,
        };
        self.next.x += STRIP.x;
        if self.next.x + STRIP.x > PAGE {
            self.next = UVec2::new(0, self.next.y + STRIP.y);
        }
        Some(strip)
    }
}

pub struct BakePlugin;

impl Plugin for BakePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pages>();
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .init_resource::<Blits>()
                .add_systems(ExtractSchedule, take)
                .add_systems(Render, send.in_set(RenderSystems::PrepareResources));
        }
    }
}

/// A layer as the look keys and the worker paints it.
#[derive(Clone)]
struct Worn {
    at: usize,
    path: String,
    paint: Paint,
}

fn look_of(set: Set, worn: &[Worn]) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    (set as u8).hash(&mut hasher);
    for layer in worn {
        layer.at.hash(&mut hasher);
        layer.path.hash(&mut hasher);
        layer.paint.key().hash(&mut hasher);
    }
    hasher.finish()
}

/// Each body: its look's strip for the row and facing it shows, once there
/// is one, as its one sprite; otherwise its layers as before.
#[allow(clippy::type_complexity)]
pub(super) fn bake(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut pages: ResMut<Pages>,
    mut images: ResMut<Assets<Image>>,
    mut bodies: Query<(
        &MemaoAnim,
        &Facing,
        &Children,
        Ref<Look>,
        Ref<Shown>,
        &mut Wears,
        &mut Hollow,
    )>,
    rigs: Query<&Children, With<MemaoRig>>,
    layers: Query<(&MemaoLayer, &Sprite, &Transform), Without<Whole>>,
    mut baked: Query<(&mut Sprite, &mut Transform, &mut Visibility, &mut Inked), With<Whole>>,
    mut shown: Query<&mut Visibility, (With<MemaoLayer>, Without<Whole>)>,
) {
    pages.frame += 1;
    let mut hollowed = 0;
    for (anim, facing, children, look, set, mut wears, mut hollow) in &mut bodies {
        if look.is_changed() || set.is_changed() || wears.worn.is_empty() {
            wears.of(&look, set.0);
        }
        for rig in children {
            let Ok(stack) = rigs.get(*rig) else {
                continue;
            };
            let mut body = None;
            let mut own = None;
            for sprite in stack {
                if baked.contains(*sprite) {
                    own = Some(*sprite);
                    continue;
                }
                let Ok((layer, drawn, at)) = layers.get(*sprite) else {
                    continue;
                };
                if LAYERS[layer.at].folder == "Body" {
                    let cell = drawn.texture_atlas.as_ref().map_or(0, |atlas| atlas.index);
                    body = Some((cell, drawn.color, *at, drawn.flip_x));
                }
            }
            // A figure picking a pocket draws its can's first cell, not the
            // body's: drawn from its layers.
            let lifting = anim.doing == Some(Doing::Pickpocket);
            let Some((cell, color, at, flip)) = body else {
                continue;
            };
            let row = cell as u32 / COLUMNS;
            let key = (wears.look, set.0 as u8, row, *facing as u8);
            let strip = match lifting {
                false => strip_for(&mut pages, &assets, &mut images, key, &wears.worn, *facing),
                true => None,
            };
            let rect = strip.map(|strip| {
                let x = strip.at.x + (cell as u32 % COLUMNS) * CELL.x;
                (
                    pages.images[strip.page].clone(),
                    Rect::new(
                        x as f32,
                        strip.at.y as f32,
                        (x + CELL.x) as f32,
                        (strip.at.y + CELL.y) as f32,
                    ),
                    strip.ink[(cell as u32 % COLUMNS) as usize],
                )
            });
            let figure = match own {
                Some(own) => own,
                None => {
                    let own = commands
                        .spawn((
                            Whole,
                            Inked(Rect::EMPTY),
                            Sprite::default(),
                            Anchor::BOTTOM_CENTER,
                            Transform::default(),
                            Visibility::Hidden,
                        ))
                        .id();
                    commands.entity(*rig).add_child(own);
                    own
                }
            };
            let show_baked = rect.is_some();
            wears.whole = match show_baked {
                true => wears.whole.saturating_add(1),
                false => 0,
            };
            wears.wanting = match show_baked {
                true => 0,
                false => wears.wanting.saturating_add(1),
            };
            if hollow.0 && (lifting || wears.wanting > PATIENCE) {
                hollow.0 = false;
            } else if !hollow.0
                && !lifting
                && wears.whole >= HANDOVER
                && hollowed < HOLLOWED_A_FRAME
            {
                hollow.0 = true;
                hollowed += 1;
            }
            wears.handing = match show_baked || hollow.0 {
                true => 0,
                false => wears.handing.saturating_add(1),
            };
            if let Ok((mut sprite, mut placed, mut visible, mut inked)) = baked.get_mut(figure) {
                if let Some((page, rect, ink)) = rect {
                    inked.set_if_neq(Inked(ink));
                    if sprite.image != page {
                        sprite.image = page;
                    }
                    if sprite.rect != Some(rect) {
                        sprite.rect = Some(rect);
                    }
                    visible.set_if_neq(Visibility::Inherited);
                } else if wears.handing >= HANDOVER {
                    visible.set_if_neq(Visibility::Hidden);
                }
                if sprite.color != color {
                    sprite.color = color;
                }
                if sprite.flip_x != flip {
                    sprite.flip_x = flip;
                }
                // The body's place in the stack, so it sorts as the figure did.
                let z = Vec3::new(at.translation.x, at.translation.y, at.translation.z);
                if placed.translation != z {
                    placed.translation = z;
                }
            }
            let layered = !hollow.0 && (!show_baked || wears.whole < HANDOVER);
            for sprite in stack {
                if let Ok(mut visible) = shown.get_mut(*sprite) {
                    visible.set_if_neq(match layered {
                        true => Visibility::Inherited,
                        false => Visibility::Hidden,
                    });
                }
            }
        }
    }
}

/// The strip for `key` once it is baked; started, and nothing yet, if not.
fn strip_for(
    pages: &mut Pages,
    assets: &AssetServer,
    images: &mut Assets<Image>,
    key: StripKey,
    worn: &[Worn],
    facing: Facing,
) -> Option<Strip> {
    if let Some(strip) = pages.strips.get(&key).copied() {
        let frame = pages.frame;
        pages.drawn.insert(key, frame);
        return Some(strip);
    }
    if let Some(task) = pages.baking.get_mut(&key) {
        let (bytes, ink) = block_on(poll_once(task))?;
        pages.baking.remove(&key);
        let strip = Strip {
            ink,
            ..pages.room(images)?
        };
        let page = pages.images[strip.page].clone();
        pages.blits.push((page, strip.at, bytes));
        pages.strips.insert(key, strip);
        let frame = pages.frame;
        pages.drawn.insert(key, frame);
        return Some(strip);
    }
    // Every grey loaded, read back on the worker.
    let mut greys = Vec::with_capacity(worn.len());
    for layer in worn {
        let handle = pages
            .greys
            .entry(layer.path.clone())
            .or_insert_with(|| {
                Held::new(
                    assets
                        .load_builder()
                        .with_settings(|settings: &mut ImageLoaderSettings| {
                            settings.asset_usage = RenderAssetUsages::MAIN_WORLD;
                        })
                        .load(layer.path.clone()),
                )
            })
            .image
            .clone();
        let grey = images.get(&handle)?;
        let data = grey.data.as_ref()?;
        if grey.width() != STRIP.x || data.len() != (grey.width() * grey.height() * 4) as usize {
            return None;
        }
        let row = key.2;
        let from = (row * STRIP.y * STRIP.x * 4) as usize;
        let to = from + (STRIP.y * STRIP.x * 4) as usize;
        if data.len() < to {
            return None;
        }
        greys.push((
            LAYERS[layer.at].z(facing),
            data[from..to].to_vec(),
            layer.paint,
        ));
    }
    greys.sort_by_key(|(z, ..)| *z);
    pages.baking.insert(
        key,
        bevy_tasker::spawn(async move {
            let pixels = stacked(greys);
            let ink = inks(&pixels);
            (pixels, ink)
        }),
    );
    None
}

/// Every layer painted and laid over the ones under it, back to front.
fn stacked(layers: Vec<(u8, Vec<u8>, Paint)>) -> Vec<u8> {
    let mut out = vec![0u8; (STRIP.x * STRIP.y * 4) as usize];
    for (_, grey, paint) in layers {
        let (pixels, _) = grey.as_chunks::<4>();
        let (under, _) = out.as_chunks_mut::<4>();
        for (top, base) in pixels.iter().zip(under.iter_mut()) {
            if top[3] == 0 {
                continue;
            }
            let top = paint.repaint(*top);
            let a = u32::from(top[3]);
            if a == 255 {
                *base = top;
                continue;
            }
            for i in 0..3 {
                base[i] = ((u32::from(top[i]) * a + u32::from(base[i]) * (255 - a)) / 255) as u8;
            }
            base[3] = (a + u32::from(base[3]) * (255 - a) / 255) as u8;
        }
    }
    out
}

/// What of each cell of a strip has art, as a share of the cell, by the
/// threshold a card is cut out at.
fn inks(pixels: &[u8]) -> [Rect; COLUMNS as usize] {
    let mut inks = [Rect::EMPTY; COLUMNS as usize];
    let (pixels, _) = pixels.as_chunks::<4>();
    for (at, pixel) in pixels.iter().enumerate() {
        if pixel[3] < 128 {
            continue;
        }
        let (x, y) = (at as u32 % STRIP.x, at as u32 / STRIP.x);
        let corner = UVec2::new(x % CELL.x, y).as_vec2();
        let ink = &mut inks[(x / CELL.x) as usize];
        ink.min = ink.min.min(corner / CELL.as_vec2());
        ink.max = ink.max.max((corner + 1.0) / CELL.as_vec2());
    }
    inks
}

#[derive(Resource, Default)]
struct Blits(Vec<(AssetId<Image>, UVec2, Vec<u8>)>);

fn take(mut main: ResMut<MainWorld>, mut blits: ResMut<Blits>) {
    if let Some(mut pages) = main.get_resource_mut::<Pages>()
        && !pages.blits.is_empty()
    {
        blits.0.extend(
            pages
                .blits
                .drain(..)
                .map(|(page, at, bytes)| (page.id(), at, bytes)),
        );
    }
}

/// Held over while a page has no GPU copy yet.
fn send(mut blits: ResMut<Blits>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    blits.0.retain(|(page, at, bytes)| {
        let Some(target) = images.get(*page) else {
            return true;
        };
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &target.texture,
                mip_level: 0,
                origin: Origin3d {
                    x: at.x,
                    y: at.y,
                    z: 0,
                },
                aspect: TextureAspect::All,
            },
            bytes,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(STRIP.x * 4),
                rows_per_image: None,
            },
            Extent3d {
                width: STRIP.x,
                height: STRIP.y,
                depth_or_array_layers: 1,
            },
        );
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_s_ink_is_what_of_it_is_drawn_and_no_more() {
        let mut pixels = vec![0u8; (STRIP.x * STRIP.y * 4) as usize];
        let mut draw = |x: u32, y: u32, alpha: u8| {
            pixels[((y * STRIP.x + x) * 4 + 3) as usize] = alpha;
        };
        draw(CELL.x + 12, 6, 255);
        draw(CELL.x + 23, 29, 255);
        draw(CELL.x + 40, 40, 127);
        let inks = inks(&pixels);
        assert!(inks[0].is_empty(), "an empty cell has no art");
        let cell = CELL.as_vec2();
        assert_eq!(inks[1].min, Vec2::new(12.0, 6.0) / cell);
        assert_eq!(inks[1].max, Vec2::new(24.0, 30.0) / cell);
    }

    /// Every page full of strips drawn this moment: no room, said once. Gone
    /// undrawn long enough, the oldest gives up its place.
    #[test]
    fn a_full_book_lets_go_of_what_has_gone_undrawn() {
        let mut images = Assets::<Image>::default();
        let mut pages = Pages::default();
        let mut placed = Vec::new();
        while let Some(strip) = pages.room(&mut images) {
            let key = (placed.len() as u64, 0, 0, 0);
            pages.strips.insert(key, strip);
            pages.drawn.insert(key, pages.frame);
            placed.push((key, strip));
            assert!(placed.len() < 10_000, "pages never filled");
        }
        assert_eq!(pages.images.len(), PAGES);
        assert!(pages.said_full);
        pages.frame += UNDRAWN + 1;
        let (oldest, slot) = placed[0];
        pages.drawn.insert(oldest, 0);
        for (key, _) in &placed[1..] {
            pages.drawn.insert(*key, 1);
        }
        let given = pages.room(&mut images).expect("an undrawn strip's place");
        assert_eq!((given.page, given.at), (slot.page, slot.at));
        assert!(!pages.strips.contains_key(&oldest));
    }

    #[test]
    fn a_grey_no_look_wears_goes_after_the_grace() {
        use super::super::GRACE;

        let mut pages = Pages::default();
        for path in ["worn", "unworn"] {
            pages
                .greys
                .insert(path.to_string(), Held::new(Handle::default()));
        }
        let worn = |path: &str| path == "worn";
        pages.forget_greys(0.0, worn);
        pages.forget_greys(GRACE - 1.0, worn);
        assert_eq!(pages.greys.len(), 2);
        pages.forget_greys(GRACE + 1.0, worn);
        assert!(pages.greys.contains_key("worn"));
        assert!(!pages.greys.contains_key("unworn"));
    }

    /// [`super::super::forget_looks`] itself lets the bake's greys go, and
    /// keeps every sheet a present figure could be baked from.
    #[test]
    fn the_sweep_lets_go_of_greys_whose_wearers_left() {
        use super::super::tests::{sweep_after, sweeping};
        use super::super::{GRACE, SWEEP_EVERY};

        let mut app = sweeping();
        let look = Look::plain();
        let mut pages = Pages::default();
        let mut grey = |path: &str| {
            pages
                .greys
                .insert(path.to_string(), Held::new(Handle::default()));
        };
        let mut worn = Vec::new();
        for set in Set::ALL {
            let mut wears = Wears::default();
            wears.of(&look, set);
            worn.extend(wears.worn.into_iter().map(|layer| layer.path));
        }
        assert!(!worn.is_empty(), "a plain look wears nothing");
        for path in &worn {
            grey(path);
        }
        let stray = "memao/Main/Shirt/shirt_999.png";
        grey(stray);
        app.insert_resource(pages);
        let who = app
            .world_mut()
            .spawn((crate::actor::player::Character, look))
            .id();
        let held = |app: &App, path: &str| app.world().resource::<Pages>().greys.contains_key(path);

        sweep_after(&mut app, 0.0);
        sweep_after(&mut app, GRACE - 1.0);
        assert!(held(&app, stray), "a grey went before the grace");
        sweep_after(&mut app, SWEEP_EVERY);
        assert!(!held(&app, stray), "a grey nobody wears is held forever");
        for path in &worn {
            assert!(held(&app, path), "a present figure lost {path}");
        }

        app.world_mut().despawn(who);
        sweep_after(&mut app, SWEEP_EVERY);
        for path in &worn {
            assert!(held(&app, path), "{path} went before the grace");
        }
        sweep_after(&mut app, GRACE);
        assert!(
            app.world().resource::<Pages>().greys.is_empty(),
            "a departed figure's greys are held forever"
        );
    }
}
