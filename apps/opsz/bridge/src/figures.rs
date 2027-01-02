use godot::classes::image::Format;
use godot::classes::{Image, Texture2DArray};
use godot::prelude::*;
use opsz_figure::actor::Actor;
use opsz_figure::looks::{Build, Look, SCHEMES, palette};
use opsz_figure::{clips::Clip, draw};

/// Seconds between pictures of someone who moves, and of someone who only breathes.
const BRISK: f32 = 1.0 / 60.0;
const SLOW: f32 = 1.0 / 15.0;

struct Member {
    actor: Actor,
    stale: f32,
    seen: bool,
}

/// Everyone who is drawn: what each is doing, and a layer of one texture for each.
#[derive(GodotClass)]
#[class(init, base=RefCounted)]
pub struct Figures {
    cast: Vec<Option<Member>>,
    layers: Option<Gd<Texture2DArray>>,
    base: Base<RefCounted>,
}

fn picture(cell: &draw::Cell) -> Option<Gd<Image>> {
    Image::create_from_data(
        draw::WIDTH as i32,
        draw::HEIGHT as i32,
        false,
        Format::R8,
        &PackedByteArray::from(cell.0.as_slice()),
    )
}

#[godot_api]
impl Figures {
    #[constant]
    const OPERATIVE: i32 = Look::Operative as i32;
    #[constant]
    const ZOMBIE: i32 = Look::Zombie as i32;
    #[constant]
    const SKELETON: i32 = Look::Skeleton as i32;
    /// The most who can be drawn at once.
    #[constant]
    const MOST: i32 = 192;

    /// A layer for each member of the cast. Its red is a place in a row of `palette`, and 0 is nothing.
    #[func]
    fn layers(&mut self) -> Option<Gd<Texture2DArray>> {
        if self.layers.is_none() {
            let blank = picture(&draw::Cell::default())?;
            let all: Array<Gd<Image>> = (0..Self::MOST).map(|_| blank.clone()).collect();
            let mut layers = Texture2DArray::new_gd();
            if layers.create_from_images(&all) != godot::global::Error::OK {
                return None;
            }
            self.layers = Some(layers);
            self.cast.resize_with(Self::MOST as usize, || None);
        }
        self.layers.clone()
    }

    /// The layer that is now theirs, or -1 if none is free.
    #[func]
    fn enter(&mut self, look: i32) -> i32 {
        let look = *Look::ALL.get(look as usize).unwrap_or(&Look::Operative);
        let Some(at) = self.cast.iter().position(Option::is_none) else {
            return -1;
        };
        self.cast[at] = Some(Member {
            actor: Actor::new(look, at as u32 * 31),
            stale: f32::INFINITY,
            seen: true,
        });
        at as i32
    }

    /// Whether someone is a man, who is broader and has short hair.
    #[func]
    fn set_male(&mut self, layer: i32, male: bool) {
        if let Some(Some(member)) = self.cast.get_mut(layer as usize) {
            member.actor.build = if male { Build::MALE } else { Build::FEMALE };
            member.stale = f32::INFINITY;
        }
    }

    #[func]
    fn leave(&mut self, layer: i32) {
        if let Some(member) = self.cast.get_mut(layer as usize) {
            *member = None;
        }
    }

    /// Brings someone to a place on the ground, turning toward `yaw`.
    #[func]
    fn step(&mut self, layer: i32, dt: f32, at: Vector3, yaw: f32, seen: bool) {
        if let Some(Some(member)) = self.cast.get_mut(layer as usize) {
            member.actor.step(dt, [at.x, at.z].into(), yaw);
            member.stale += dt;
            member.seen = seen;
        }
    }

    #[func]
    fn strike(&mut self, layer: i32) {
        if let Some(Some(member)) = self.cast.get_mut(layer as usize) {
            member.actor.strike();
        }
    }

    /// Someone takes a blow that pushes them `way`.
    #[func]
    fn hit(&mut self, layer: i32, way: Vector3) {
        if let Some(Some(member)) = self.cast.get_mut(layer as usize) {
            member.actor.hit([way.x, way.z].into());
        }
    }

    /// The blow someone is in has met something.
    #[func]
    fn bite(&mut self, layer: i32) {
        if let Some(Some(member)) = self.cast.get_mut(layer as usize) {
            member.actor.bite();
        }
    }

    /// The tip of someone's blade from where they stand.
    #[func]
    fn tip(&self, layer: i32) -> Vector3 {
        match self.cast.get(layer as usize) {
            Some(Some(member)) => {
                let tip = member.actor.tip();
                Vector3::new(tip.x, tip.y, tip.z)
            }
            _ => Vector3::ZERO,
        }
    }

    /// The ground under someone's left foot in their picture, and then under the right, from `foot`.
    #[func]
    fn soles(&self, layer: i32) -> Vector4 {
        match self.cast.get(layer as usize) {
            Some(Some(member)) => {
                let [left, right] = member.actor.soles();
                Vector4::new(left.x, left.y, right.x, right.y)
            }
            _ => Vector4::ZERO,
        }
    }

    /// Seconds until the blow someone is in lands.
    #[func]
    fn lands(&self, layer: i32) -> f32 {
        match self.cast.get(layer as usize) {
            Some(Some(member)) => member.actor.lands(),
            _ => 0.0,
        }
    }

    #[func]
    fn fall(&mut self, layer: i32) {
        if let Some(Some(member)) = self.cast.get_mut(layer as usize) {
            member.actor.fall();
        }
    }

    /// Seconds that falling takes.
    #[func]
    fn fall_time() -> f32 {
        Clip::Fall.seconds().max(Clip::Collapse.seconds())
    }

    /// Draws up to `most` of those in sight whose picture is out of date, the most so first,
    /// and says how many there were.
    #[func]
    fn paint(&mut self, most: i32) -> i32 {
        let Some(layers) = &mut self.layers else {
            return 0;
        };
        let mut due: Vec<(f32, usize)> = self
            .cast
            .iter()
            .enumerate()
            .filter_map(|(i, member)| {
                let member = member.as_ref().filter(|m| m.seen)?;
                let late = member.stale / if member.actor.moving() { BRISK } else { SLOW };
                (late >= 0.99).then_some((late, i))
            })
            .collect();
        due.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, i) in due.iter().take(most.max(0) as usize) {
            if let Some(member) = &mut self.cast[*i] {
                member.stale = 0.0;
                if let Some(image) = picture(&member.actor.draw()) {
                    layers.update_layer(&image, *i as i32);
                }
            }
        }
        due.len() as i32
    }

    /// A row of colours to each scheme.
    #[func]
    fn palette() -> Option<Gd<Image>> {
        Image::create_from_data(
            (draw::PARTS * draw::COLORS) as i32,
            SCHEMES.len() as i32,
            false,
            Format::RGBA8,
            &PackedByteArray::from(palette()),
        )
    }

    #[func]
    fn cell() -> Vector2 {
        Vector2::new(draw::WIDTH as f32, draw::HEIGHT as f32)
    }

    /// The pixel of a cell that is on the ground beneath the body.
    #[func]
    fn foot() -> Vector2 {
        Vector2::new(draw::FOOT.x, draw::FOOT.y)
    }

    #[func]
    fn pixels_per_metre() -> f32 {
        draw::SCALE
    }
}
