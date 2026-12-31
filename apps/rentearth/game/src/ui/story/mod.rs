//! Story scenes told as a comic: a dialoguedb conversation played over the
//! world, its actors drawn from their sprite sets, its lines in balloons.
//! Who is on stage and how is [`stage`]; the conversation is [`script`]; what
//! is drawn is [`panel`].
//!
//! A [`Cue`] opens a conversation by name, from whatever sends it: H beside
//! the ally, or a click on her once she is picked, cues the one her npcdb row
//! names. The world is held still while it plays, and the scene takes every
//! key and button:
//!
//! - Space, Enter or a click finishes the line, then goes on.
//! - Up and down, a digit or the pointer picks what to say.
//! - A lets lines go on by themselves; Escape leaves.
//! - L, or the wheel up, looks back over what was said; L, Space, a click or Escape puts it away.
//! - Ctrl held passes lines read before, or every line, as the settings say;
//!   text and auto speeds are the settings' too.
//!
//! Lines are said in the game's [`Language`], switched mid-scene if it is. For
//! a shot of one, `RENTEARTH_STORY=<graph>` opens a conversation from the start,
//! `RENTEARTH_STORY_STEPS=<n>` goes on that many times, and
//! `RENTEARTH_STORY_PICKS=<n>,...` says what to pick on the way, each the
//! first open choice if not given. `RENTEARTH_STORY_EVERY=<seconds>` goes on
//! that often instead, half way between a burst's shots, and logs each line
//! and the end: `bake/story.py sheet` lays a scene out with it. With
//! `RENTEARTH_STORY_ALOUD` each line is typed and spoken rather than shown at
//! once, as `bake/story.py film` films it.

use std::collections::HashMap;

use bevy::input::InputSystems;
use bevy::input::keyboard::keyboard_input_system;
use bevy::input::mouse::{
    AccumulatedMouseMotion, AccumulatedMouseScroll, accumulate_mouse_motion_system,
    accumulate_mouse_scroll_system, mouse_button_input_system,
};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_kbve_dialogue::{Book, GraphId, Memory, NodeId, Step};
use kbve_proto::kbve::dialogue::v1::{
    DialogueBubble, DialogueEffectKind, DialogueLayout, DialoguePresentation,
};

pub mod alive;
pub mod moments;
pub mod panel;
mod progress;
pub mod quests;
pub mod rewards;
pub mod script;
pub mod shadowcraft;
pub mod stage;

use crate::items::gear::Wears;
use crate::ui::language::Language;
use crate::ui::settings::{Settings, Skip};
use alive::{Mouth, SPOKEN};
use script::Script;
use stage::{Effect, Stage, Tint};

/// How near the ally is to be talked to, in metres.
const NEAR: f32 = 4.0;
/// How near she is for what is said first to be loaded.
const NEARING: f32 = 12.0;
/// Letters a second a line types out at.
const TYPED: f32 = 42.0;
/// Seconds a line is left up before it goes on by itself, and the seconds
/// more each letter of it earns.
const LEFT_UP: f32 = 1.2;
const READ: f32 = 0.045;
/// Seconds a whole-screen effect takes.
pub const EFFECT: f32 = 0.45;

pub struct StoryPlugin;

impl Plugin for StoryPlugin {
    fn build(&self, app: &mut App) {
        let spoken = app.world().get_resource::<Language>().cloned();
        let spoken = spoken.unwrap_or_else(|| Language("en".into()));
        let script = Script::baked(&spoken.0);
        let mut progress = progress::Progress::found();
        let (memory, read, unkept) = progress.read(&script);
        if let Some(unkept) = unkept {
            app.insert_resource(unkept);
        }
        app.insert_resource(Remembered(memory))
            .insert_resource(read)
            .insert_resource(script)
            .insert_resource(progress)
            .insert_resource(spoken)
            .init_resource::<Asked>()
            .init_resource::<Story>()
            .init_resource::<Prepared>()
            .init_resource::<Told>()
            .add_message::<Cue>()
            .add_systems(
                Update,
                (
                    speak,
                    prepare,
                    called,
                    begin,
                    rehearsed,
                    play,
                    stream,
                    perform,
                    progress::mark,
                    progress::keep,
                    progress::tell,
                )
                    .chain()
                    .in_set(crate::base::Phase::React),
            )
            .add_plugins((panel::PanelPlugin, quests::QuestsPlugin));
        // A shot's window takes focus, and whatever is typed meanwhile would
        // go on with the scene: this hears keys before `shot` throws them
        // away.
        if !crate::base::dev::set("RENTEARTH_SHOT") {
            // Within the reading of input, so everything that runs after it
            // finds what the scene took already gone.
            app.add_systems(
                PreUpdate,
                listen
                    .in_set(InputSystems)
                    .in_set(crate::base::Phase::Listen)
                    .after(keyboard_input_system)
                    .after(mouse_button_input_system)
                    .after(accumulate_mouse_motion_system)
                    .after(accumulate_mouse_scroll_system),
            );
        }
        let read = |name: &str| crate::base::dev::get(name).and_then(|v| v.parse::<f32>().ok());
        if let Some(every) = read("RENTEARTH_STORY_EVERY").filter(|every| *every > 0.0) {
            app.insert_resource(Rehearsal {
                every,
                next: read("RENTEARTH_SHOT_AT").unwrap_or(0.0) + every / 2.0,
                picks: picks().into_iter(),
                said: 0,
                ended: false,
                aloud: crate::base::dev::set("RENTEARTH_STORY_ALOUD"),
            });
        }
    }
}

/// Asks for a conversation to be played; its id is the [`Script`] book's
/// for a dialoguedb ref.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cue(pub GraphId);

/// What the player's conversations have left behind.
#[derive(Resource, Default)]
struct Remembered(Memory);

/// What was asked of the scene this frame.
#[derive(Resource, Default)]
pub(crate) struct Asked {
    talk: bool,
    go_on: bool,
    click: bool,
    up: bool,
    down: bool,
    pick: Option<usize>,
    by_itself: bool,
    leave: bool,
    back: bool,
    scroll: f32,
    skip: bool,
    pointer: Option<Vec2>,
}

/// The scene being played, if one is.
#[derive(Resource, Default)]
pub struct Story(pub Option<Playing>);

pub struct Offer {
    pub slot: u8,
    pub label: String,
    pub open: bool,
}

/// A line said earlier in the scene, for looking back over.
pub struct Heard {
    pub name: Option<String>,
    pub line: String,
    /// Picked by the player rather than said to them.
    pub yours: bool,
}

pub struct Playing {
    at: NodeId,
    /// Which conversation it is, and what was picked at each choice so far.
    pub graph: GraphId,
    pub picks: Vec<u32>,
    pub stage: Stage,
    /// Counts the lines said, so a new one is known from the last.
    pub said: u32,
    pub line: String,
    pub speaker: Option<String>,
    pub name: Option<String>,
    pub bubble: DialogueBubble,
    pub layout: DialogueLayout,
    /// Which of the node's lines it is, and how many letters of it are
    /// shown, and spoken.
    line_at: usize,
    shown: f32,
    spoken: f32,
    /// Of the line's own pace, and the language's.
    speed: f32,
    pace: f32,
    waits: f32,
    goes_on: Option<f32>,
    done: f32,
    pub offers: Vec<Offer>,
    pub picked: usize,
    pub by_itself: bool,
    pub tint: Tint,
    pub effects: Vec<(Effect, f32)>,
    /// What is shown within a few lines, held so that a change of face does
    /// not wait on a load.
    pub faces: panel::Faces,
    ahead: Vec<(u32, script::Shown)>,
    pub heard: Vec<Heard>,
    /// How many lines back the player is looking, while they are.
    pub looking_back: Option<usize>,
}

impl Playing {
    pub fn letters(&self) -> usize {
        (self.shown as usize).min(self.line.chars().count())
    }

    pub fn typed(&self) -> bool {
        self.waits <= 0.0 && self.shown as usize >= self.line.chars().count()
    }

    /// Whether the line has begun.
    pub fn speaking(&self) -> bool {
        self.waits <= 0.0
    }

    /// What someone's mouth makes of the line, if it is theirs to say aloud.
    pub fn mouth(&self, who: &str) -> Option<Mouth> {
        let aloud = self.speaking() && self.bubble != DialogueBubble::Thought;
        (aloud && self.speaker.as_deref() == Some(who))
            .then(|| Mouth::saying(&self.line, self.spoken))
            .flatten()
    }

    /// The face up of someone on stage.
    fn face(&self, actor: &stage::Actor) -> Option<&panel::Face> {
        self.faces
            .get(&panel::FaceOf(&actor.who, &actor.expression))
    }

    /// Whether the speaker is still being sprung into their face.
    fn reacting(&self) -> bool {
        let actor = self
            .speaker
            .as_deref()
            .and_then(|who| self.stage.actor(who));
        actor.is_some_and(|actor| {
            let face = self.face(actor);
            face.is_some_and(|face| face.act(actor.held()).is_some())
        })
    }

    /// The line shown whole, and done being said.
    fn finish(&mut self) {
        self.shown = f32::MAX;
        self.spoken = f32::MAX;
    }

    /// What can be said back, once the line has been.
    pub fn choosing(&self) -> bool {
        self.typed() && !self.offers.is_empty()
    }
}

pub(crate) fn listen(
    story: Res<Story>,
    mut asked: ResMut<Asked>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    window: Query<&Window, With<PrimaryWindow>>,
) {
    *asked = Asked::default();
    if story.0.is_none() {
        asked.talk = keys.just_pressed(KeyCode::KeyH);
        return;
    }
    const DIGITS: [KeyCode; 9] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    *asked = Asked {
        talk: false,
        go_on: keys.any_just_pressed([KeyCode::Space, KeyCode::Enter]),
        click: buttons.just_pressed(MouseButton::Left),
        up: keys.any_just_pressed([KeyCode::ArrowUp, KeyCode::KeyW]),
        down: keys.any_just_pressed([KeyCode::ArrowDown, KeyCode::KeyS]),
        pick: DIGITS.iter().position(|key| keys.just_pressed(*key)),
        by_itself: keys.just_pressed(KeyCode::KeyA),
        leave: keys.just_pressed(KeyCode::Escape),
        back: keys.just_pressed(KeyCode::KeyL),
        skip: keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]),
        scroll: scroll.delta.y,
        // Over the pixels the interface is laid out in, not the window's points.
        pointer: window
            .single()
            .ok()
            .and_then(|w| Some(w.cursor_position()? * w.scale_factor())),
    };
    keys.reset_all();
    buttons.reset_all();
    motion.delta = Vec2::ZERO;
    scroll.delta = Vec2::ZERO;
}

/// The scripts a scene's steps have asked the world for, by their slug, for
/// [`perform`] to do.
#[derive(Resource, Default)]
pub struct Told(pub Vec<String>);

/// What a step does to the world beyond the conversation's own flags: a
/// script it names is kept to be done, and the rest is not a thing a scene
/// does yet.
fn telling(scripts: &mut Vec<String>) -> impl FnMut(&bevy_kbve_dialogue::DialogueEffect) + '_ {
    move |effect| match (effect.kind(), &effect.slug) {
        (DialogueEffectKind::RunScript, Some(slug)) => scripts.push(slug.clone()),
        _ => info!("story: {effect:?} is not a thing a scene does yet"),
    }
}

/// Seconds of the world's own time a launch waits for its crew to sit
/// before it goes without them.
const CREW_WAITED: f32 = 90.0;

/// The scripts a scene asked for, done: the player seated aboard the
/// starship (`starship.board`), its crew following on their own, and the
/// ship launched once they are all sat (`starship.launch`) or landed
/// (`starship.land`). The world stands still while a scene plays, so a
/// launch asked for in one goes once it is over and the crew have walked
/// aboard. One the world cannot do now -- the ship already up -- is let go.
fn perform(
    mut told: ResMut<Told>,
    mut launch: Option<ResMut<crate::craft::launch::Launch>>,
    mut sit: MessageWriter<crate::craft::seat::SitPlayer>,
    allies: Query<
        (
            Has<crate::craft::seat::Sitting>,
            Has<crate::actors::crew::Boarding>,
        ),
        With<crate::actors::people::Ally>,
    >,
    ashore: Option<Res<crate::actors::robot::Ashore>>,
    time: Res<Time<Virtual>>,
    mut waiting: Local<Option<f32>>,
) {
    for slug in told.0.drain(..) {
        let done = match (slug.as_str(), launch.as_deref_mut()) {
            ("starship.board", _) => {
                sit.write(crate::craft::seat::SitPlayer { chair: None });
                true
            }
            ("starship.launch", Some(_)) => {
                *waiting = Some(0.0);
                true
            }
            ("starship.land", Some(launch)) => launch.land(),
            _ => {
                info!("story: no script {slug} to run");
                continue;
            }
        };
        if !done {
            info!("story: {slug} cannot be done now");
        }
    }
    let (Some(waited), Some(launch)) = (waiting.as_mut(), launch.as_deref_mut()) else {
        return;
    };
    *waited += time.delta_secs();
    let crewed = crate::actors::crew::ready(&allies) && !ashore.is_some_and(|a| a.0);
    if crewed || *waited >= CREW_WAITED {
        if !crewed {
            info!("story: the starship goes without the crew still boarding");
        }
        if !launch.launch() {
            info!("story: starship.launch cannot be done now");
        }
        *waiting = None;
    }
}

fn lay(playing: &mut Playing, script: &Script, staging: &DialoguePresentation) {
    let cues: Vec<_> = staging
        .stage
        .iter()
        .filter_map(|cue| Some((script.actor(cue)?, cue)))
        .collect();
    if staging.reset_stage() {
        let kept: Vec<&str> = cues.iter().map(|(who, _)| *who).collect();
        playing.stage.reset(&kept);
    }
    for (who, cue) in cues {
        playing.stage.cue(who, cue);
    }
    if let Some(tint) = staging
        .scene
        .as_ref()
        .and_then(|scene| scene.tint.as_deref())
        .and_then(Tint::named)
    {
        playing.tint = tint;
    }
    playing.effects.extend(
        staging
            .effects
            .iter()
            .filter_map(|said| Some((Effect::named(said)?, 0.0))),
    );
}

fn arrive(playing: &mut Playing, script: &Script, memory: &Memory, at: NodeId) {
    let staging = script.presentation(at).cloned().unwrap_or_default();
    playing.at = at;
    playing.stage.unfocus();
    lay(playing, script, &staging);
    playing.speaker = script.speaker(at).map(str::to_string);
    if let (Some(who), Some(face)) = (&playing.speaker, &staging.expression) {
        playing.stage.express(who, face);
    }
    playing.bubble = match staging.bubble() {
        DialogueBubble::Unspecified => DialogueBubble::Speech,
        bubble => bubble,
    };
    let voiced = !matches!(
        playing.bubble,
        DialogueBubble::Narration | DialogueBubble::System
    );
    // Nobody speaks narration; and a speaker not on stage has no mouth for a
    // balloon to come from.
    if !voiced {
        playing.speaker = None;
    }
    let seen = playing
        .speaker
        .as_deref()
        .is_some_and(|who| playing.stage.actor(who).is_some());
    playing.layout = match staging.layout() {
        DialogueLayout::None => DialogueLayout::None,
        DialogueLayout::Unspecified | DialogueLayout::Bubble if seen => DialogueLayout::Bubble,
        _ => DialogueLayout::Box,
    };
    playing.name = playing
        .speaker
        .as_deref()
        .and_then(|who| script.name(who))
        .map(str::to_string);
    let said = script
        .book
        .node(at)
        .map_or(0, |node| match node.texts.len() {
            0 | 1 => 0,
            n if node.kind == bevy_kbve_dialogue::Kind::RandomLine => playing.said as usize * 7 % n,
            _ => 0,
        });
    playing.line_at = said;
    let line = script.text(at, said).unwrap_or_default();
    let before = match staging.extend() {
        true => format!("{} ", playing.line),
        false => String::new(),
    };
    playing.shown = before.chars().count() as f32;
    playing.spoken = playing.shown;
    if staging.extend() {
        playing.heard.pop();
    }
    playing.line = before + line;
    if !playing.line.is_empty() {
        playing.heard.push(Heard {
            name: playing.name.clone(),
            line: playing.line.clone(),
            yours: false,
        });
    }
    if staging.hide_text() {
        playing.layout = DialogueLayout::None;
    }
    playing.speed = staging.text_speed.filter(|s| *s > 0.0).unwrap_or(1.0);
    playing.waits = staging.delay_ms.unwrap_or(0).max(0) as f32 / 1000.0;
    playing.goes_on = staging.auto_advance_ms.map(|ms| ms.max(0) as f32 / 1000.0);
    playing.done = 0.0;
    playing.offers = script
        .book
        .offered(at, memory, &())
        .filter_map(|offer| {
            Some(Offer {
                slot: offer.slot,
                label: script.label(offer.choice)?.to_string(),
                open: offer.open,
            })
        })
        .collect();
    playing.picked = playing.offers.iter().position(|o| o.open).unwrap_or(0);
    playing.said += 1;
    let up = playing.stage.actors.iter();
    let up = up.map(|actor| (0, (actor.who.clone(), actor.expression.clone())));
    playing.ahead = up.chain(script.ahead(at, panel::AHEAD)).collect();
}

/// Opens a conversation, if it has anything to say now.
fn open(
    script: &Script,
    memory: &mut Memory,
    graph: GraphId,
    scripts: &mut Vec<String>,
) -> Option<Playing> {
    let first = script
        .book
        .open(graph, memory, &(), &mut telling(scripts))?;
    let mut playing = Playing {
        at: first,
        graph,
        picks: Vec::new(),
        stage: Stage::default(),
        said: 0,
        line: String::new(),
        speaker: None,
        name: None,
        bubble: DialogueBubble::Speech,
        layout: DialogueLayout::None,
        line_at: 0,
        shown: 0.0,
        spoken: 0.0,
        speed: 1.0,
        pace: 1.0,
        waits: 0.0,
        goes_on: None,
        done: 0.0,
        offers: Vec::new(),
        picked: 0,
        by_itself: false,
        tint: Tint::Clear,
        effects: Vec::new(),
        faces: default(),
        ahead: Vec::new(),
        heard: Vec::new(),
        looking_back: None,
    };
    for staging in script.opening(first) {
        lay(&mut playing, script, staging);
    }
    arrive(&mut playing, script, memory, first);
    Some(playing)
}

fn step(
    book: &Book,
    playing: &mut Playing,
    memory: &mut Memory,
    scripts: &mut Vec<String>,
) -> Option<Step> {
    let mut told = telling(scripts);
    let taken = match playing.offers.get(playing.picked) {
        Some(offer) if !offer.open => return None,
        Some(offer) => {
            playing.picks.push(playing.picked as u32);
            playing.heard.push(Heard {
                name: None,
                line: offer.label.clone(),
                yours: true,
            });
            book.take(playing.at, offer.slot, memory, &(), &mut told)
        }
        None => book.go_on(playing.at, memory, &(), &mut told),
    };
    taken
        .inspect_err(|why| warn!("story: {why:?} at {:?}", playing.at))
        .ok()
}

/// What the conversation of whoever is near would open with.
#[derive(Resource, Default)]
struct Prepared {
    faces: panel::Faces,
    ahead: Vec<(u32, script::Shown)>,
}

/// Loads what would be said first as the player comes near whoever would say
/// it, in what is worn now.
#[allow(clippy::too_many_arguments)]
fn prepare(
    time: Res<Time<Real>>,
    story: Res<Story>,
    script: Res<Script>,
    mut sheets: ResMut<panel::Sheets>,
    assets: Res<AssetServer>,
    near: panel::Beside,
    (rows, journal, standing): (
        Res<quests::Rows>,
        Res<bevy_quests::Journal>,
        Res<shadowcraft::Standing>,
    ),
    mut prepared: ResMut<Prepared>,
    mut next: Local<f32>,
) {
    if story.0.is_some() {
        // What the scene wants of it, it has taken.
        prepared.faces = default();
        return;
    }
    *next -= time.delta_secs();
    if *next <= 0.0 {
        *next = 0.25;
        let graph = near
            .npc_within(NEARING)
            .and_then(|(_, _, npc)| quests::errand(*rows, &journal, npc, *standing)?.1)
            .and_then(|graph| script.book.graph_id(graph));
        prepared.ahead = graph.map_or(Vec::new(), |graph| script.ahead_of(graph, panel::AHEAD));
        if graph.is_some() && sheets.dress(near.wearing()) {
            prepared.faces.clear();
        }
    }
    let Prepared { faces, ahead } = &mut *prepared;
    panel::stream(faces, ahead, &sheets, &assets);
}

/// The words said in the language now spoken, the line up as well.
fn speak(
    spoken: Res<Language>,
    memory: Res<Remembered>,
    mut script: ResMut<Script>,
    mut story: ResMut<Story>,
) {
    if !spoken.is_changed() {
        return;
    }
    script.speak(&spoken.0);
    let Some(playing) = &mut story.0 else {
        return;
    };
    playing.pace = spoken.pace();
    if spoken.is_added() {
        return;
    }
    let at = playing.at;
    let line = script.text(at, playing.line_at).unwrap_or_default();
    // Said whole, rather than typed again from where the other one was.
    playing.line = line.to_string();
    playing.finish();
    playing.name = (playing.speaker.as_deref())
        .and_then(|who| script.name(who))
        .map(str::to_string);
    let labels = script.book.offered(at, &memory.0, &()).filter_map(|offer| {
        let label = script.label(offer.choice)?;
        Some((offer.slot, label.to_string()))
    });
    for (slot, label) in labels.collect::<Vec<_>>() {
        if let Some(offer) = playing.offers.iter_mut().find(|o| o.slot == slot) {
            offer.label = label;
        }
    }
    playing.said += 1;
}

fn stream(mut story: ResMut<Story>, sheets: Res<panel::Sheets>, assets: Res<AssetServer>) {
    if let Some(playing) = &mut story.0 {
        panel::stream(&mut playing.faces, &playing.ahead, &sheets, &assets);
    }
}

#[allow(clippy::too_many_arguments)]
fn begin(
    script: Res<Script>,
    mut sheets: ResMut<panel::Sheets>,
    mut prepared: ResMut<Prepared>,
    (mut memory, mut told): (ResMut<Remembered>, ResMut<Told>),
    mut story: ResMut<Story>,
    mut time: ResMut<Time<Virtual>>,
    near: panel::Beside,
    replay: Option<Res<crate::tools::views::Replay>>,
    mut staged: Local<bool>,
    mut cues: MessageReader<Cue>,
) {
    let cue = cues.read().last().cloned();
    if story.0.is_some() {
        return;
    }
    if !*staged {
        *staged = true;
        sheets.dress(near.wearing());
        if let Some(scene) = replay.as_ref().and_then(|replay| replay.scene()) {
            let picks = scene.picks.iter().map(|pick| *pick as usize).collect();
            let gone = Gone(Some(scene.step), picks);
            let graph = &scene.dialogue_ref;
            story.0 = rehearse(&script, &mut memory.0, graph, gone, &mut told.0);
            return;
        }
        if let Some(graph) = crate::base::dev::get("RENTEARTH_STORY") {
            let steps = crate::base::dev::get("RENTEARTH_STORY_STEPS").and_then(|v| v.parse().ok());
            let gone = Gone(steps, picks());
            story.0 = rehearse(&script, &mut memory.0, graph, gone, &mut told.0);
            return;
        }
    }
    let Some(Cue(graph)) = cue else {
        return;
    };
    if sheets.dress(near.wearing()) {
        prepared.faces.clear();
    }
    story.0 = open(&script, &mut memory.0, graph, &mut told.0);
    if let Some(playing) = &mut story.0 {
        playing.faces = std::mem::take(&mut prepared.faces);
    }
    if story.0.is_some() {
        time.pause();
    }
}

/// H beside someone of the npcdb, or a click on them, plays their errand
/// (`quests::errand`) and cues its scene; with none, or no scene, they say
/// a line of the graph their row names.
#[allow(clippy::too_many_arguments)]
fn called(
    asked: Res<Asked>,
    script: Res<Script>,
    story: Res<Story>,
    near: panel::Beside,
    (rows, journal, standing): (
        Res<quests::Rows>,
        Res<bevy_quests::Journal>,
        Res<shadowcraft::Standing>,
    ),
    mut hearing: ResMut<quests::Hearing>,
    mut clicks: MessageReader<crate::actors::select::Clicked>,
    npcs: Query<(), With<crate::actors::people::Npc>>,
    mut errands: MessageWriter<quests::Asked>,
    mut cues: MessageWriter<Cue>,
    mut spoken: MessageWriter<crate::actors::people::talk::Spoken>,
) {
    let clicked = clicks
        .read()
        .any(|click| click.again && npcs.contains(click.entity));
    if story.0.is_some() || !(asked.talk || clicked) {
        return;
    }
    let Some((_, who, npc)) = near.npc() else {
        return;
    };
    let (ask, scene) = quests::errand(*rows, &journal, npc, *standing).unwrap_or_default();
    let scene = scene.and_then(|scene| script.book.graph_id(scene));
    match (ask, scene) {
        (Some(ask), _) => {
            errands.write(ask);
        }
        (None, Some(graph)) => {
            cues.write(Cue(graph));
        }
        (None, None) => {}
    }
    if scene.is_none()
        && let Some(graph) = script.member(npc).and_then(|member| member.graph)
    {
        spoken.write(crate::actors::people::talk::Spoken { who, graph });
    }
    hearing.heard(who);
}

/// A scene gone through at a set pace, with nobody at the keys.
#[derive(Resource)]
struct Rehearsal {
    every: f32,
    next: f32,
    picks: std::vec::IntoIter<usize>,
    said: u32,
    ended: bool,
    aloud: bool,
}

fn picks() -> Vec<usize> {
    crate::base::dev::get("RENTEARTH_STORY_PICKS")
        .unwrap_or_default()
        .split(',')
        .filter_map(|p| p.trim().parse().ok())
        .collect()
}

fn rehearsed(
    time: Res<Time>,
    script: Res<Script>,
    rehearsal: Option<ResMut<Rehearsal>>,
    mut asked: ResMut<Asked>,
    mut story: ResMut<Story>,
) {
    let Some(mut rehearsal) = rehearsal else {
        return;
    };
    let Some(playing) = story.0.as_mut() else {
        if rehearsal.said > 0 && !rehearsal.ended {
            rehearsal.ended = true;
            info!("story: ended");
        }
        return;
    };
    if rehearsal.said != playing.said {
        rehearsal.said = playing.said;
        if !rehearsal.aloud {
            playing.finish();
        }
        let id = script.book.node(playing.at).map_or("?", |node| &node.id);
        info!("story: line {} {id}", playing.said);
    }
    asked.go_on = time.elapsed_secs() >= rehearsal.next && playing.typed();
    if !asked.go_on {
        return;
    }
    rehearsal.next += rehearsal.every;
    if playing.choosing()
        && let Some(pick) = rehearsal.picks.next()
    {
        playing.picked = pick;
    }
}

/// How many times a conversation is gone on with, and what is picked on the way.
struct Gone(Option<u32>, Vec<usize>);

/// A conversation opened and gone through to the line a shot is of. The world
/// is left running: a shot waits on its clock.
fn rehearse(
    script: &Script,
    memory: &mut Memory,
    graph: &str,
    Gone(steps, picks): Gone,
    scripts: &mut Vec<String>,
) -> Option<Playing> {
    let mut playing = open(script, memory, script.book.graph_id(graph)?, scripts)?;
    let mut picks = picks.into_iter();
    for _ in 0..steps.unwrap_or(0) {
        if !playing.offers.is_empty()
            && let Some(pick) = picks.next()
        {
            playing.picked = pick;
        }
        playing.stage.tick(5.0, None);
        match step(&script.book, &mut playing, memory, scripts) {
            Some(Step::At(next)) => arrive(&mut playing, script, memory, next),
            _ => break,
        }
    }
    if steps.is_some() {
        playing.finish();
    }
    Some(playing)
}

#[allow(clippy::too_many_arguments)]
fn play(
    asked: Res<Asked>,
    real: Res<Time<Real>>,
    script: Res<Script>,
    (mut memory, mut told): (ResMut<Remembered>, ResMut<Told>),
    mut story: ResMut<Story>,
    mut time: ResMut<Time<Virtual>>,
    choices: Query<(&panel::Choice, &ComputedNode, &UiGlobalTransform)>,
    (set, read): (Option<Res<Settings>>, Option<Res<progress::Read>>),
) {
    let Some(playing) = story.0.as_mut() else {
        return;
    };
    let unset = Settings::default();
    let set = set.as_deref().unwrap_or(&unset);
    let dt = real.delta_secs().min(0.1);
    playing.stage.tick(dt, playing.speaker.as_deref());
    for (_, at) in &mut playing.effects {
        *at += dt;
    }
    playing.effects.retain(|(_, at)| *at < EFFECT);

    let letters = playing.line.chars().count();
    if playing.waits > 0.0 {
        playing.waits -= dt;
    } else if !playing.typed() {
        playing.shown += dt * TYPED * playing.speed * playing.pace * set.text_speed.times();
    } else {
        playing.done += dt;
    }
    // A face acted through with the line in it has said it already.
    let speaker = playing
        .speaker
        .as_deref()
        .and_then(|who| playing.stage.actor(who));
    if speaker
        .and_then(|actor| playing.face(actor))
        .is_some_and(|face| face.says)
    {
        playing.spoken = f32::MAX;
    }
    if playing.speaking() && !playing.reacting() {
        playing.spoken += dt * SPOKEN * playing.speed * playing.pace;
    }
    if let Some(back) = playing.looking_back {
        let most = playing.heard.len().saturating_sub(1);
        playing.looking_back = match () {
            _ if asked.back || asked.go_on || asked.click || asked.leave => None,
            _ if asked.up || asked.scroll > 0.0 => Some((back + 1).min(most)),
            _ if asked.down || asked.scroll < 0.0 => back.checked_sub(1),
            _ => Some(back),
        };
        return;
    }
    if asked.back || asked.scroll > 0.0 {
        playing.looking_back = Some(0);
        return;
    }
    if asked.by_itself {
        playing.by_itself = !playing.by_itself;
    }

    let over = asked.pointer.and_then(|at| {
        choices
            .iter()
            .find(|(_, node, place)| node.contains_point(**place, at))
            .map(|(choice, ..)| choice.0)
    });
    let mut go_on = asked.go_on || (asked.click && !playing.choosing());
    let passed = match set.skip {
        Skip::All => true,
        Skip::Seen => read.is_some_and(|read| read.has(playing)),
    };
    go_on |= asked.skip && passed && !playing.choosing();
    if playing.choosing() {
        let n = playing.offers.len();
        if let Some(over) = over {
            playing.picked = over;
        }
        if asked.down {
            playing.picked = (playing.picked + 1) % n;
        }
        if asked.up {
            playing.picked = (playing.picked + n - 1) % n;
        }
        if let Some(pick) = asked.pick.filter(|pick| *pick < n) {
            playing.picked = pick;
            go_on = true;
        }
        go_on |= asked.click && over.is_some();
    } else if playing.typed() {
        let wait = playing.goes_on.or_else(|| {
            let read = (LEFT_UP + READ * letters as f32 / playing.pace) / set.auto_speed.times();
            playing.by_itself.then_some(read)
        });
        go_on |= wait.is_some_and(|wait| playing.done >= wait);
    }

    let mut leave = asked.leave;
    if go_on {
        if !playing.typed() {
            playing.waits = 0.0;
            playing.finish();
        } else {
            match step(&script.book, playing, &mut memory.0, &mut told.0) {
                Some(Step::At(next)) => arrive(playing, &script, &memory.0, next),
                Some(Step::End) => leave = true,
                None => {}
            }
        }
    }
    if leave {
        story.0 = None;
        time.unpause();
    }
}

impl panel::Beside<'_, '_> {
    /// What everyone who could be on stage has on.
    fn wearing(&self) -> HashMap<String, Wears> {
        let allies = self
            .allies_worn
            .iter()
            .map(|(cast, worn)| (cast.0.clone(), worn.cloned().unwrap_or_default()));
        let player = self
            .player
            .single()
            .ok()
            .map(|_| self.worn.single().cloned().unwrap_or_default());
        let npcs = self
            .npcs
            .iter()
            .filter_map(|(.., npc, worn)| Some((npc.0.clone(), worn?.clone())));
        npcs.chain(allies)
            .chain(player.map(|worn| (script::PLAYER.to_string(), worn)))
            .collect()
    }

    /// Who of the npcdb the player stands beside, and how far off.
    fn npc(&self) -> Option<(f32, Entity, &str)> {
        self.npc_within(NEAR)
    }

    fn npc_within(&self, reach: f32) -> Option<(f32, Entity, &str)> {
        if !self.aboard.is_empty() || self.bag.0 {
            return None;
        }
        let player = self.player.single().ok()?;
        self.npcs
            .iter()
            .map(|(who, at, npc, _)| {
                let off = at.translation.distance(player.translation);
                (off, who, npc.0.as_str())
            })
            .filter(|(off, ..)| *off <= reach)
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }
}

/// The name of whoever the player is beside with a quest errand.
fn beckons<'a>(
    near: &panel::Beside,
    script: &'a Script,
    journal: &bevy_quests::Journal,
    standing: shadowcraft::Standing,
) -> Option<&'a str> {
    let (_, _, npc) = near.npc()?;
    quests::errand(quests::Rows::default(), journal, npc, standing)?;
    script.name(npc)
}

#[cfg(test)]
mod tests {
    use super::script::PLAYER;
    use super::*;
    use crate::actors::people::{Ally, Npc, Player, talk};

    #[test]
    fn the_player_s_own_part_is_a_row_with_a_name() {
        assert!(Script::baked("en").name(PLAYER).is_some());
    }

    /// The scene without its drawing, the ally `off` metres from the player.
    fn world(off: f32) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<crate::ui::inventory::Open>()
            .init_resource::<panel::Sheets>()
            .insert_resource(Script::baked("en"))
            .insert_resource(Language("en".into()))
            .init_resource::<Remembered>()
            .init_resource::<Asked>()
            .init_resource::<Story>()
            .add_message::<crate::actors::select::Clicked>()
            .add_systems(PreUpdate, listen)
            .init_resource::<Prepared>()
            .init_resource::<Told>()
            .init_resource::<progress::Read>()
            .add_message::<crate::craft::seat::SitPlayer>()
            .add_message::<Cue>()
            .init_resource::<bevy_quests::Journal>()
            .init_resource::<quests::Hearing>()
            .init_resource::<quests::Rows>()
            .init_resource::<shadowcraft::Standing>()
            .init_resource::<rewards::Earned>()
            .add_message::<moments::Happened>()
            .add_message::<quests::Asked>()
            .add_message::<talk::Spoken>()
            .add_systems(
                Update,
                (
                    speak,
                    prepare,
                    called,
                    quests::heard,
                    begin,
                    quests::heard_out,
                    talk::spoken,
                    play,
                    stream,
                    perform,
                    progress::mark,
                )
                    .chain(),
            );
        app.world_mut().spawn((Player, Transform::default()));
        app.world_mut().spawn((
            Ally,
            Npc("rentearth-lucky".into()),
            crate::actors::model::Cast("rentearth-lucky".into()),
            Transform::from_xyz(off, 0.0, 0.0),
        ));
        app.insert_resource(bountied());
        app.update();
        app
    }

    fn zero_hour() -> bevy_quests::ProtoQuestId {
        crate::base::rows::quests()
            .id_for_ref("rentearth-zero-hour")
            .unwrap()
    }

    /// The broker's bounty taken, so Lucky has Zero Hour to tell.
    fn bountied() -> bevy_quests::Journal {
        let mut journal = bevy_quests::Journal::default();
        journal.accept(crate::base::rows::quests(), zero_hour());
        journal
    }

    /// A conversation just opened.
    pub(super) fn a_scene() -> Option<Playing> {
        let script = Script::baked("en");
        let graph = script.book.graph_id("zero-hour")?;
        open(&script, &mut Memory::default(), graph, &mut Vec::new())
    }

    fn press(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(key);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn playing(app: &App) -> Option<&Playing> {
        app.world().resource::<Story>().0.as_ref()
    }

    fn paused(app: &App) -> bool {
        app.world().resource::<Time<Virtual>>().is_paused()
    }

    #[test]
    fn the_ally_is_talked_to_from_beside_her_and_not_from_afar() {
        let mut far = world(NEAR + 1.0);
        press(&mut far, KeyCode::KeyH);
        assert!(playing(&far).is_none());
        assert!(!paused(&far));

        let mut near = world(1.5);
        press(&mut near, KeyCode::KeyH);
        assert!(playing(&near).is_some());
        assert!(paused(&near), "the world waits");
    }

    #[test]
    fn the_broker_gives_the_bounty_lucky_tells_zero_hour_and_then_only_chats() {
        use bevy_quests::QuestState;
        let mut app = world(1.5);
        app.insert_resource(bevy_quests::Journal::default());
        let state = |app: &App| {
            app.world()
                .resource::<bevy_quests::Journal>()
                .state(zero_hour())
        };
        let step = |app: &App| {
            let journal = app.world().resource::<bevy_quests::Journal>();
            journal
                .step(crate::base::rows::quests(), zero_hour())
                .map(|step| step.id.clone())
        };
        let lucky = app
            .world_mut()
            .query_filtered::<Entity, With<Ally>>()
            .single(app.world())
            .unwrap();
        let says = |app: &App, who| app.world().get::<talk::Says>(who).is_some();

        press(&mut app, KeyCode::KeyH);
        assert!(playing(&app).is_none(), "nothing of hers before the bounty");
        assert!(says(&app, lucky));
        assert_eq!(state(&app), QuestState::Unspecified);

        let broker = app
            .world_mut()
            .spawn((
                Npc("rentearth-broker".into()),
                Transform::from_xyz(1.0, 0.0, 0.0),
            ))
            .id();
        press(&mut app, KeyCode::KeyH);
        assert!(playing(&app).is_none());
        assert!(says(&app, broker));
        assert_eq!(state(&app), QuestState::Accepted);
        app.world_mut()
            .entity_mut(broker)
            .insert(Transform::from_xyz(30.0, 0.0, 0.0));

        press(&mut app, KeyCode::KeyH);
        let scene = Script::baked("en").book.graph_id("zero-hour");
        assert_eq!(playing(&app).map(|playing| playing.graph), scene);
        press(&mut app, KeyCode::Escape);
        app.update();
        app.update();
        assert_eq!(
            step(&app).as_deref(),
            Some("step-kill-h0lybyte"),
            "heard out"
        );

        press(&mut app, KeyCode::KeyH);
        assert!(playing(&app).is_none(), "she has told it");
        assert_eq!(state(&app), QuestState::Accepted);
    }

    #[test]
    fn zero_hour_handed_in_plays_the_broker_s_scene_and_pays_once() {
        use bevy_quests::QuestState;
        let mut app = world(20.0);
        let mut journal = bountied();
        for _ in 0..2 {
            journal.count(crate::base::rows::quests(), zero_hour(), 0, 1);
        }
        assert_eq!(journal.state(zero_hour()), QuestState::Complete);
        app.insert_resource(journal);
        let mut bag = crate::items::inventory::Bag::default();
        let matrix = crate::items::kinds::Item {
            of: Some("rentearth-h0lybyte".into()),
            ..crate::items::kinds::Item::new(crate::combat::hostile::MATRIX)
        };
        bag.0
            .insert(matrix, bevy_inventory::grid::Footprint::cell())
            .unwrap();
        let mut players = app.world_mut().query_filtered::<Entity, With<Player>>();
        let player = players.single(app.world()).unwrap();
        app.world_mut().entity_mut(player).insert(bag);
        app.world_mut().spawn((
            Npc("rentearth-broker".into()),
            Transform::from_xyz(1.0, 0.0, 0.0),
        ));
        let paid = |app: &App| app.world().resource::<rewards::Earned>().0.clone();

        press(&mut app, KeyCode::KeyH);
        let scene = Script::baked("en").book.graph_id("zero-hour-turn-in");
        assert!(scene.is_some());
        assert_eq!(playing(&app).map(|playing| playing.graph), scene);
        let state = |app: &App| {
            let journal = app.world().resource::<bevy_quests::Journal>();
            journal.state(zero_hour())
        };
        assert_eq!(state(&app), QuestState::TurnedIn, "though it is left early");
        let once = paid(&app);
        assert_eq!((once.currency, once.xp), (Some(2500), Some(250)));
        press(&mut app, KeyCode::Escape);
        assert!(playing(&app).is_none());
        press(&mut app, KeyCode::KeyH);
        app.update();
        assert!(playing(&app).is_none(), "the broker only chats after");
        assert_eq!(paid(&app), once);
    }

    /// Lucky gives an errand whose first step is to talk to her.
    fn talking_errand(accept: Option<&str>) -> quests::Rows {
        use bevy_quests::*;
        let step = |id: &str, who: &str| QuestStep {
            id: id.into(),
            objectives: vec![QuestObjective {
                id: "hear".into(),
                r#type: ObjectiveType::Interact as i32,
                target_refs: vec![who.into()],
                required_amount: 1,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut first = step("hear-her-out", "rentearth-lucky");
        first.dialogue_hooks = Some(QuestDialogueHooks {
            accept_ref: accept.map(str::to_string),
            ..Default::default()
        });
        let quest = Quest {
            r#ref: "talking".into(),
            giver_npc_refs: vec!["rentearth-lucky".into()],
            steps: vec![first, step("tell-the-broker", "rentearth-broker")],
            ..Default::default()
        };
        quests::Rows(Box::leak(Box::new(QuestDb::from_proto(QuestRegistry {
            quests: vec![quest],
            ..Default::default()
        }))))
    }

    #[test]
    fn a_quest_whose_giver_is_who_to_talk_to_counts_the_talk_it_is_given_in() {
        // With no scene; with one; and with one the book does not have.
        for (accept, plays) in [
            (None, false),
            (Some("zero-hour"), true),
            (Some("no-such-scene"), false),
        ] {
            let mut app = world(1.5);
            let rows = talking_errand(accept);
            app.insert_resource(rows)
                .insert_resource(bevy_quests::Journal::default());
            let id = rows.0.id_for_ref("talking").unwrap();
            let on = |app: &App| {
                let journal = app.world().resource::<bevy_quests::Journal>();
                journal.step(rows.0, id).map(|step| step.id.clone())
            };
            press(&mut app, KeyCode::KeyH);
            assert_eq!(playing(&app).is_some(), plays, "{accept:?}");
            if plays {
                app.update();
                assert_eq!(on(&app).as_deref(), Some("hear-her-out"), "not heard yet");
                press(&mut app, KeyCode::Escape);
                app.update();
            }
            app.update();
            assert_eq!(on(&app).as_deref(), Some("tell-the-broker"), "{accept:?}");
        }
    }

    #[test]
    fn a_cue_opens_its_conversation_with_nobody_beside() {
        let mut app = world(NEAR + 20.0);
        let graph = Script::baked("en").book.graph_id("zero-hour").unwrap();
        app.world_mut().write_message(Cue(graph));
        app.update();
        assert!(playing(&app).is_some());
        assert!(paused(&app));
    }

    #[test]
    fn a_scene_takes_the_keys_and_gives_the_world_back_when_left() {
        let mut app = world(1.5);
        press(&mut app, KeyCode::KeyH);
        let keys = |app: &mut App| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyW);
            app.update();
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        };
        assert!(!keys(&mut app), "the player does not walk off");
        press(&mut app, KeyCode::Escape);
        assert!(playing(&app).is_none());
        assert!(!paused(&app));
        assert!(keys(&mut app));
    }

    #[test]
    fn a_scene_shows_the_player_in_what_is_on_as_it_opens() {
        let mut app = world(1.5);
        app.insert_resource(panel::Sheets::read());
        let on = |app: &mut App, way: &str| {
            let player = app
                .world_mut()
                .query_filtered::<Entity, With<Player>>()
                .single(app.world())
                .unwrap();
            app.world_mut().entity_mut(player).insert(Wears::parse(way));
            app.insert_resource(bountied());
            press(app, KeyCode::KeyH);
            let face = (PLAYER.to_string(), "confused".to_string());
            app.update();
            let path = playing(app).unwrap().faces[&face].base.path.to_string();
            press(app, KeyCode::Escape);
            path
        };
        assert!(on(&mut app, "soldier_v1").contains("/soldier_v1+soldier_v1+soldier_v1/"));
        assert!(on(&mut app, "soldier_v1,head=0").contains("/bare+soldier_v1+soldier_v1/"));
        assert!(on(&mut app, "soldier_v1,back=0").contains("/soldier_v1+soldier_v1+bare/"));
    }

    #[test]
    fn a_line_up_is_said_again_in_a_language_switched_to() {
        let mut app = world(1.5);
        press(&mut app, KeyCode::KeyH);
        let english = playing(&app).unwrap().line.clone();
        app.insert_resource(Language("es".into()));
        app.update();
        let now = playing(&app).unwrap();
        assert_ne!(now.line, english);
        assert!(now.typed(), "said whole");
        assert_eq!(now.line, Script::baked("es").text(now.at, 0).unwrap());
        assert_eq!(now.pace, 1.0);
    }

    #[test]
    fn a_scene_boards_the_player_and_launches_once_the_crew_are_sat() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<crate::craft::seat::SitPlayer>()
            .init_resource::<Told>()
            .init_resource::<crate::craft::launch::Launch>()
            .add_systems(Update, perform);
        let ally = app.world_mut().spawn(crate::actors::people::Ally).id();
        app.world_mut().resource_mut::<Told>().0 = vec![
            "starship.board".into(),
            "starship.land".into(),
            "starship.launch".into(),
            "no.such.thing".into(),
        ];
        app.update();
        let asked = app
            .world()
            .resource::<Messages<crate::craft::seat::SitPlayer>>();
        assert_eq!(asked.len(), 1, "the player is seated");
        let launch = |app: &App| {
            app.world()
                .resource::<crate::craft::launch::Launch>()
                .moving()
        };
        assert!(!launch(&app), "not while the crew is still standing");
        assert!(
            app.world().resource::<Told>().0.is_empty(),
            "every one let go"
        );
        // Gone aboard, which is what crew::ready reads; sat or gone, it is ready.
        app.world_mut().entity_mut(ally).despawn();
        app.update();
        assert!(launch(&app), "launched once they are");
        let mut told = Vec::new();
        let effect = bevy_kbve_dialogue::DialogueEffect {
            kind: DialogueEffectKind::RunScript as i32,
            slug: Some("starship.launch".into()),
            ..Default::default()
        };
        telling(&mut told)(&effect);
        assert_eq!(told, ["starship.launch"]);
    }

    #[test]
    fn looking_back_shows_what_was_said_and_holds_the_scene() {
        let mut app = world(1.5);
        press(&mut app, KeyCode::KeyH);
        press(&mut app, KeyCode::Space);
        press(&mut app, KeyCode::Space);
        let said = playing(&app).unwrap().said;
        let heard = &playing(&app).unwrap().heard;
        assert_eq!(heard.len(), 2, "both lines so far");
        assert_eq!(heard[1].line, playing(&app).unwrap().line);
        press(&mut app, KeyCode::KeyL);
        assert_eq!(playing(&app).unwrap().looking_back, Some(0));
        press(&mut app, KeyCode::ArrowUp);
        press(&mut app, KeyCode::ArrowUp);
        assert_eq!(
            playing(&app).unwrap().looking_back,
            Some(1),
            "no further than the first"
        );
        press(&mut app, KeyCode::Escape);
        let playing = playing(&app).expect("closing the look back is not leaving");
        assert_eq!(playing.looking_back, None);
        assert_eq!(playing.said, said, "nor going on");
    }

    #[test]
    fn holding_ctrl_passes_lines_read_before_and_every_line_when_set_to() {
        let mut app = world(1.5);
        press(&mut app, KeyCode::KeyH);
        let said = |app: &App| playing(app).unwrap().said;
        let first = said(&app);
        for _ in 0..4 {
            press(&mut app, KeyCode::ControlLeft);
        }
        assert_eq!(said(&app), first, "nothing read yet");
        press(&mut app, KeyCode::Space);
        press(&mut app, KeyCode::Space);
        assert!(
            app.world().resource::<progress::Read>().nodes.len() == 1,
            "the line gone past is read"
        );
        app.insert_resource(Settings {
            skip: Skip::All,
            ..default()
        });
        let second = said(&app);
        for _ in 0..4 {
            press(&mut app, KeyCode::ControlLeft);
        }
        assert!(said(&app) > second, "every line, when set to");
    }

    #[test]
    fn a_press_finishes_the_line_and_the_next_goes_on() {
        let mut app = world(1.5);
        press(&mut app, KeyCode::KeyH);
        let said = playing(&app).unwrap().said;
        assert!(!playing(&app).unwrap().typed());
        press(&mut app, KeyCode::Space);
        assert!(playing(&app).unwrap().typed());
        assert_eq!(playing(&app).unwrap().said, said);
        press(&mut app, KeyCode::Space);
        assert_eq!(playing(&app).unwrap().said, said + 1);
    }

    #[test]
    fn a_scene_played_to_its_end_by_its_keys_lets_the_world_go_on() {
        let mut app = world(1.5);
        press(&mut app, KeyCode::KeyH);
        let mut chose = 0;
        for _ in 0..80 {
            let Some(now) = playing(&app) else { break };
            let pick = now.choosing();
            chose += usize::from(pick);
            // Asks if she is scared, which can be asked once, then fights.
            let key = match (pick, chose) {
                (true, 1) => KeyCode::Digit3,
                (true, _) => KeyCode::Digit1,
                _ => KeyCode::Space,
            };
            press(&mut app, key);
        }
        assert!(playing(&app).is_none(), "the scene ends");
        assert_eq!(chose, 2);
        assert!(!paused(&app));
        app.update();
        app.update();
        press(&mut app, KeyCode::KeyH);
        assert!(playing(&app).is_none(), "she has told it");
    }
}
