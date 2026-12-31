//! Who is on stage and how they stand: what the cues have said so far, and
//! the motion between one cue and the next. No drawing, and no Bevy beyond
//! its maths, so a scene can be staged in a test.

use bevy::math::Vec2;
use kbve_proto::kbve::dialogue::v1::{StageCue, StageShot, StageSlot};

use super::alive::{Blinks, Lids};

/// Seconds an arrival or a leaving takes, a move across the stage, and an
/// emote.
const ARRIVE: f32 = 0.35;
const TRAVEL: f32 = 0.4;
const EMOTE: f32 = 0.45;
/// Of an actor's own light, while someone else speaks.
const DIMMED: f32 = 0.5;
/// How fast the light comes round, as a rate of closing the gap.
const LIGHT_RATE: f32 = 9.0;

macro_rules! presets {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $said:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant),+ }

        impl $name {
            /// The preset a row names, if there is one of that name.
            pub fn named(said: &str) -> Option<Self> {
                match said { $($said => Some(Self::$variant),)+ _ => None }
            }
        }
    };
}

presets! {
    /// How an actor arrives or leaves.
    Move {
        Cut = "cut",
        Fade = "fade",
        SlideLeft = "slide_left",
        SlideRight = "slide_right",
        SlideUp = "slide_up",
        Pop = "pop",
    }
}

presets! {
    /// A gesture made once.
    Emote {
        Hop = "hop",
        Nod = "nod",
        Shake = "shake",
    }
}

presets! {
    /// A motion kept up while on stage.
    Motion {
        Breathe = "breathe",
        Sway = "sway",
        Float = "float",
    }
}

presets! {
    /// What the whole screen does as a node is reached.
    Effect {
        Shake = "shake",
        Flash = "flash",
    }
}

presets! {
    /// The light over the scene.
    Tint {
        Clear = "clear",
        Dusk = "dusk",
        Night = "night",
        Alarm = "alarm",
    }
}

#[derive(Clone, Debug)]
pub struct Actor {
    pub who: String,
    pub expression: String,
    pub shot: StageShot,
    /// Turned from the way it is drawn, so as to face the middle of the
    /// stage; a cue's flip turns it from that.
    flip: bool,
    pub layer: i32,
    from: f32,
    to: f32,
    travelled: f32,
    y: f32,
    scale: f32,
    solid: f32,
    motion: Option<Motion>,
    emote: Option<(Emote, f32)>,
    arriving: Option<(Move, f32)>,
    leaving: Option<(Move, f32)>,
    keep_focus: bool,
    light: f32,
    age: f32,
    /// The age its face was last changed at.
    faced: f32,
    blinks: Blinks,
}

/// An actor as drawn at one moment: how far across the stage, in shares of
/// its width; how far off its mark, in shares of the sprite's height, up and
/// to the right; its size, solidity and light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub off: Vec2,
    pub scale: f32,
    pub solid: f32,
    pub light: f32,
    pub flip: bool,
}

fn across(slot: StageSlot) -> Option<f32> {
    Some(match slot {
        StageSlot::Unspecified => return None,
        StageSlot::FarLeft => 0.12,
        StageSlot::Left => 0.26,
        StageSlot::Center => 0.5,
        StageSlot::Right => 0.74,
        StageSlot::FarRight => 0.88,
    })
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Actor {
    fn new(who: &str) -> Self {
        Self {
            who: who.into(),
            expression: "neutral".into(),
            shot: StageShot::Bust,
            flip: false,
            layer: 0,
            from: 0.5,
            to: 0.5,
            travelled: TRAVEL,
            y: 0.0,
            scale: 1.0,
            solid: 1.0,
            motion: None,
            emote: None,
            arriving: None,
            leaving: None,
            keep_focus: false,
            light: 1.0,
            age: 0.0,
            faced: f32::NEG_INFINITY,
            blinks: Blinks::of(who),
        }
    }

    fn x(&self) -> f32 {
        self.from + (self.to - self.from) * smooth(self.travelled / TRAVEL)
    }

    fn face(&mut self, expression: &str) {
        if self.expression == expression {
            return;
        }
        self.expression = expression.into();
        self.faced = self.age;
        self.blinks.hide(self.age);
    }

    /// Seconds its face has been what it is.
    pub fn held(&self) -> f32 {
        self.age - self.faced
    }

    pub fn lids(&self) -> Option<Lids> {
        self.blinks.lids(self.age)
    }

    pub fn leaving(&self) -> bool {
        self.leaving.is_some()
    }

    pub fn pose(&self) -> Pose {
        let mut pose = Pose {
            x: self.x(),
            off: Vec2::new(0.0, self.y),
            scale: self.scale,
            solid: self.solid,
            light: self.light,
            // Sprites are drawn looking to the viewer's left.
            flip: self.flip ^ (self.to < 0.5),
        };
        let gone = match (self.arriving, self.leaving) {
            (_, Some((how, t))) => Some((how, smooth(t / ARRIVE))),
            (Some((how, t)), None) => Some((how, 1.0 - smooth(t / ARRIVE))),
            (None, None) => None,
        };
        if let Some((how, gone)) = gone {
            match how {
                Move::Cut => pose.solid *= if self.leaving() { 0.0 } else { 1.0 },
                Move::Fade => pose.solid *= 1.0 - gone,
                Move::SlideLeft => pose.off.x -= gone,
                Move::SlideRight => pose.off.x += gone,
                Move::SlideUp => pose.off.y -= gone,
                Move::Pop => {
                    pose.scale *= 1.0 - 0.15 * gone;
                    pose.solid *= 1.0 - gone;
                }
            }
        }
        if let Some((emote, t)) = self.emote {
            let t = (t / EMOTE).clamp(0.0, 1.0);
            let dying = 1.0 - t;
            match emote {
                Emote::Hop => pose.off.y += 0.05 * (t * std::f32::consts::PI).sin(),
                Emote::Nod => {
                    pose.off.y -= 0.025 * (t * std::f32::consts::TAU).sin().abs() * dying;
                }
                Emote::Shake => pose.off.x += 0.02 * (t * 30.0).sin() * dying,
            }
        }
        let beat = self.age * std::f32::consts::TAU;
        match self.motion {
            Some(Motion::Breathe) => pose.scale *= 1.0 + 0.005 * (beat / 3.4).sin(),
            Some(Motion::Sway) => pose.off.x += 0.008 * (beat / 4.0).sin(),
            Some(Motion::Float) => pose.off.y += 0.012 * (beat / 3.0).sin(),
            None => {}
        }
        pose
    }
}

#[derive(Default, Debug)]
pub struct Stage {
    pub actors: Vec<Actor>,
}

impl Stage {
    pub fn actor(&self, who: &str) -> Option<&Actor> {
        self.actors.iter().find(|a| a.who == who)
    }

    /// Everyone not among `kept` leaves.
    pub fn reset(&mut self, kept: &[&str]) {
        for actor in &mut self.actors {
            if !kept.contains(&actor.who.as_str()) && actor.leaving.is_none() {
                actor.leaving = Some((Move::Fade, 0.0));
            }
        }
    }

    pub fn express(&mut self, who: &str, expression: &str) {
        if let Some(actor) = self.actors.iter_mut().find(|a| a.who == who) {
            actor.face(expression);
        }
    }

    /// One cue played. An actor cued who is not on stage is brought on, by
    /// a fade where the cue does not say how.
    pub fn cue(&mut self, who: &str, cue: &StageCue) {
        let leaving = cue
            .exit
            .as_deref()
            .map(|said| Move::named(said).unwrap_or(Move::Fade));
        let at = match self.actors.iter().position(|a| a.who == who) {
            Some(at) => at,
            None if leaving.is_some() => return,
            None => {
                let mut actor = Actor::new(who);
                actor.arriving = Some((Move::Fade, 0.0));
                self.actors.push(actor);
                self.actors.len() - 1
            }
        };
        let actor = &mut self.actors[at];
        if let Some(how) = leaving {
            actor.leaving = Some((how, 0.0));
            return;
        }
        actor.leaving = None;
        if let Some(said) = &cue.enter {
            actor.arriving = Some((Move::named(said).unwrap_or(Move::Fade), 0.0));
        }
        if let Some(x) = cue.x.or_else(|| across(cue.slot())) {
            // Someone arriving is already where they arrive.
            actor.from = if actor.arriving.is_some() {
                x
            } else {
                actor.x()
            };
            actor.to = x;
            actor.travelled = 0.0;
        }
        if let Some(expression) = &cue.expression {
            actor.face(expression);
        }
        if cue.shot() != StageShot::Unspecified {
            actor.shot = cue.shot();
        }
        actor.flip = cue.flip.unwrap_or(actor.flip);
        actor.layer = cue.layer.unwrap_or(actor.layer);
        actor.scale = cue.scale.unwrap_or(actor.scale);
        actor.y = cue.y.unwrap_or(actor.y);
        actor.solid = cue.alpha.unwrap_or(actor.solid);
        actor.keep_focus = cue.keep_focus();
        if let Some(said) = &cue.transform {
            actor.motion = Motion::named(said);
        }
        if let Some(emote) = cue.emote.as_deref().and_then(Emote::named) {
            actor.emote = Some((emote, 0.0));
        }
    }

    /// A node is reached, and what the last one kept lit no longer is.
    pub fn unfocus(&mut self) {
        for actor in &mut self.actors {
            actor.keep_focus = false;
        }
    }

    /// `dt` seconds on, `speaker` talking. With nobody on stage speaking,
    /// as under narration, everyone stands in their own light.
    pub fn tick(&mut self, dt: f32, speaker: Option<&str>) {
        let spoken = speaker.filter(|who| self.actor(who).is_some());
        for actor in &mut self.actors {
            actor.age += dt;
            actor.blinks.tick(actor.age);
            actor.travelled += dt;
            let on = |t: &mut Option<_>, most: f32| {
                if let Some((how, at)) = *t {
                    *t = (at + dt < most).then_some((how, at + dt));
                }
            };
            on(&mut actor.arriving, ARRIVE);
            if let Some((_, at)) = &mut actor.leaving {
                *at += dt;
            }
            if let Some((emote, at)) = actor.emote {
                actor.emote = (at + dt < EMOTE).then_some((emote, at + dt));
            }
            let lit = actor.keep_focus || spoken.is_none_or(|who| who == actor.who);
            let wanted = if lit { 1.0 } else { DIMMED };
            actor.light += (wanted - actor.light) * (1.0 - (-LIGHT_RATE * dt).exp());
        }
        self.actors
            .retain(|a| a.leaving.is_none_or(|(_, at)| at < ARRIVE));
    }
}

#[cfg(test)]
mod tests {
    use super::super::script::Script;
    use super::*;
    use bevy_kbve_dialogue::GraphId;

    fn enter(slot: StageSlot, how: &str) -> StageCue {
        StageCue {
            slot: Some(slot as i32),
            enter: Some(how.into()),
            ..Default::default()
        }
    }

    #[test]
    fn a_cue_changes_what_it_names_and_leaves_the_rest() {
        let mut stage = Stage::default();
        stage.cue("lucky", &enter(StageSlot::Right, "slide_right"));
        stage.cue(
            "lucky",
            &StageCue {
                expression: Some("grin".into()),
                ..Default::default()
            },
        );
        let lucky = stage.actor("lucky").unwrap();
        assert_eq!(lucky.expression, "grin");
        assert!((lucky.pose().x - 0.74).abs() < 1e-5);
    }

    #[test]
    fn a_face_is_held_from_when_it_changes_and_not_from_when_it_is_cued_again() {
        let mut stage = Stage::default();
        stage.cue("lucky", &enter(StageSlot::Right, "cut"));
        stage.express("lucky", "grin");
        stage.tick(1.0, None);
        stage.express("lucky", "grin");
        assert!((stage.actors[0].held() - 1.0).abs() < 1e-5);
        stage.express("lucky", "sad");
        assert_eq!(stage.actors[0].held(), 0.0);
    }

    #[test]
    fn an_arrival_slides_in_and_ends_on_its_mark() {
        let mut stage = Stage::default();
        stage.cue("lucky", &enter(StageSlot::Left, "slide_left"));
        assert!(stage.actors[0].pose().off.x < -0.9);
        stage.tick(1.0, None);
        let pose = stage.actors[0].pose();
        assert_eq!(pose.off, Vec2::ZERO);
        assert_eq!(pose.solid, 1.0);
    }

    #[test]
    fn whoever_leaves_is_gone_once_they_have_left() {
        let mut stage = Stage::default();
        stage.cue("lucky", &enter(StageSlot::Left, "cut"));
        stage.cue(
            "lucky",
            &StageCue {
                exit: Some("fade".into()),
                ..Default::default()
            },
        );
        assert!(stage.actor("lucky").is_some());
        stage.tick(1.0, None);
        assert!(stage.actor("lucky").is_none());
    }

    #[test]
    fn the_stage_dims_around_whoever_speaks_but_not_around_a_voice_off_it() {
        let mut stage = Stage::default();
        stage.cue("lucky", &enter(StageSlot::Right, "cut"));
        stage.cue("tech", &enter(StageSlot::Left, "cut"));
        for _ in 0..60 {
            stage.tick(0.05, Some("lucky"));
        }
        assert!(stage.actor("lucky").unwrap().pose().light > 0.99);
        assert!(stage.actor("tech").unwrap().pose().light < 0.55);
        for _ in 0..60 {
            stage.tick(0.05, Some("a voice"));
        }
        assert!(stage.actor("tech").unwrap().pose().light > 0.99);
    }

    #[test]
    fn two_who_stand_apart_face_each_other() {
        let mut stage = Stage::default();
        stage.cue("lucky", &enter(StageSlot::Right, "cut"));
        stage.cue("tech", &enter(StageSlot::Left, "cut"));
        assert!(!stage.actor("lucky").unwrap().pose().flip);
        assert!(stage.actor("tech").unwrap().pose().flip);
    }

    /// A preset misspelt in a row plays as nothing, and nothing would say so.
    #[test]
    fn every_preset_a_row_names_is_one_there_is() {
        let script = Script::baked("en");
        for at in 0..script.book.len() as u16 {
            for staging in script.stagings(GraphId(at)) {
                for said in &staging.effects {
                    assert!(Effect::named(said).is_some(), "effect {said}");
                }
                if let Some(said) = staging.scene.as_ref().and_then(|s| s.tint.as_ref()) {
                    assert!(Tint::named(said).is_some(), "tint {said}");
                }
                for cue in &staging.stage {
                    for said in [&cue.enter, &cue.exit].into_iter().flatten() {
                        assert!(Move::named(said).is_some(), "move {said}");
                    }
                    if let Some(said) = &cue.emote {
                        assert!(Emote::named(said).is_some(), "emote {said}");
                    }
                    if let Some(said) = &cue.transform {
                        assert!(Motion::named(said).is_some(), "transform {said}");
                    }
                }
            }
        }
    }
}
