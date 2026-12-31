//! Each character's file loaded once and its figures' models attached when it is in.

use crate::actors::figure::Figure;
use bevy::gltf::Gltf;

use super::*;

/// Each character's file while it loads, by its [`Cast`] name; its
/// sequences are found by name. One that is not exported is never sent for
/// again: its figures are not drawn.
#[derive(Resource, Default)]
pub(super) struct Loading(pub(super) std::collections::HashMap<String, Option<Sent>>);

/// A character's file sent for, and its animation packs (`bake/anim_pack.sh`),
/// each by its name: the skeleton and sequences alone, played on the
/// character beside its own.
pub(super) struct Sent {
    pub(super) file: Handle<Gltf>,
    pub(super) packs: Vec<(String, Handle<Gltf>)>,
}

/// The packs a character has, by name, in its folder's `packs/`.
pub(super) fn packs_of(cast: &str) -> Vec<String> {
    let dir = crate::assets_dir().join(model_dir(cast)).join("packs");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some(name.strip_suffix(".glb")?.to_owned())
        })
        .collect();
    names.sort();
    names
}

/// The default character sent for at once, as it was: the player wears it.
pub(super) fn load(mut loading: ResMut<Loading>, assets: Res<AssetServer>) {
    send_for(default_cast(), &mut loading, &assets);
}

pub(super) fn send_for(cast: &str, loading: &mut Loading, assets: &AssetServer) {
    if loading.0.contains_key(cast) {
        return;
    }
    let path = character(cast);
    let file = crate::assets_dir().join(&path).is_file();
    if !file {
        warn!(
            "model: no {path}; its figures will not show until bake/export_fbx.sh {cast} makes it"
        );
    }
    let sent = file.then(|| Sent {
        file: assets.load(path),
        packs: packs_of(cast)
            .into_iter()
            .map(|pack| {
                let handle = assets.load(format!("{}/packs/{pack}.glb", model_dir(cast)));
                (pack, handle)
            })
            .collect(),
    });
    loading.0.insert(cast.to_owned(), sent);
}

pub(super) fn loaded(
    mut loading: ResMut<Loading>,
    mut models: ResMut<Models>,
    gltfs: Res<Assets<Gltf>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    clips: Res<Assets<AnimationClip>>,
) {
    let mut done = Vec::new();
    for (cast, sent) in &loading.0 {
        let Some(sent) = sent else {
            continue;
        };
        let Some(gltf) = gltfs.get(&sent.file) else {
            continue;
        };
        let packs: Option<Vec<(&str, &Gltf)>> = sent
            .packs
            .iter()
            .map(|(name, handle)| Some((name.as_str(), gltfs.get(handle)?)))
            .collect();
        let Some(packs) = packs else {
            continue;
        };
        if let Some(model) = made(cast, gltf, &packs, &mut graphs, &clips) {
            models.0.insert(cast.clone(), model);
        }
        done.push(cast.clone());
    }
    // Kept as sent for, so it is not sent for again.
    for cast in done {
        loading.0.insert(cast, None);
    }
}

/// A character's file made into what draws and plays it.
pub(super) fn made(
    cast: &str,
    gltf: &Gltf,
    packs: &[(&str, &Gltf)],
    graphs: &mut Assets<AnimationGraph>,
    lengths: &Assets<AnimationClip>,
) -> Option<Model> {
    let named = |name: &str| gltf.named_animations.get(name).cloned();
    // `RENTEARTH_GAITS=manny` plays the idle, the gaits and the jump the
    // model had first, Manny's retargeted in Unreal, which the file keeps
    // beside the mannequin's own that replaced them.
    let older = crate::base::dev::get("RENTEARTH_GAITS").is_some_and(|v| v == "manny");
    let own = |name: &str| match older
        && ["idle", "walk", "jog", "jump", "fall", "land"].contains(&name)
    {
        true => format!("manny_{name}"),
        false => name.to_owned(),
    };
    let (Some(idle), Some(walk), Some(scene)) = (
        named(&own("idle")),
        named(&own("walk")),
        gltf.scenes.first(),
    ) else {
        warn!("model: {} has no idle and walk", character(cast));
        return None;
    };
    let path = crate::assets_dir()
        .join(model_dir(cast))
        .join("character.json");
    let measures: Measures = crate::base::kept::read(&path).unwrap_or_else(|| {
        warn!("model: {} not read; gaits guessed", path.display());
        Measures::default()
    });
    let measured =
        |name: &str, guess: Measure| measures.sequences.get(name).copied().unwrap_or(guess);
    let jog = named(&own("jog"));
    let mut clips = vec![idle, walk];
    clips.extend(jog.clone());
    // What is played over the gaits, each after them in the graph, if exported.
    let air: Vec<_> = [
        "jump",
        "fall",
        "land",
        "step_up",
        "climb_1m",
        "climb_2m",
        "ledge",
        "swim",
        "tread",
        "rifle_idle",
        "rifle_walk",
        "rifle_jog",
        "rifle_jump",
        "rifle_fall",
        "rifle_land",
        "rifle_sprint",
        "rifle_crouch_idle",
        "rifle_crouch_walk",
        "sprint",
        "crouch_idle",
        "crouch_walk",
    ]
    .into_iter()
    .map(str::to_owned)
    .chain(WAYS.iter().flat_map(|gait| {
        ["fr", "r", "br", "b", "bl", "l", "fl"].map(|way| format!("rifle_{gait}_{way}"))
    }))
    .chain(["relaxed_idle", "relaxed_walk", "relaxed_jog"].map(str::to_owned))
    .chain(
        BREAKS
            .iter()
            .flat_map(|kind| (1..=9).map(move |n| format!("{kind}_{n}"))),
    )
    .chain((1..=9).map(|n| format!("rifle_idle_break_{n}")))
    .chain(ACTS.map(str::to_owned))
    .chain(["mantle".to_owned()])
    .collect::<Vec<_>>()
    .into_iter()
    .map(|name| own(&name))
    .map(|name| named(&name).map(|clip| (name, clip)))
    .collect();
    let air_from = clips.len();
    clips.extend(air.iter().flatten().map(|(_, clip)| clip.clone()));
    let (mut graph, nodes) = AnimationGraph::from_clips(clips);
    // By name, not counted off in the order they are asked for, which one
    // name asked for out of its place would put every part after it wrong.
    let part = |name: &str| {
        let node = nodes[air_from + air.iter().flatten().position(|(n, _)| n == name)?];
        Some(Part {
            node,
            cycle: measured(
                name,
                Measure {
                    speed: 0.0,
                    start: 0.0,
                    length: 0.5,
                    support: [1.0; 16],
                    swung: 0.0,
                    drift: None,
                    heading: None,
                    faced: None,
                    rises: None,
                    high: None,
                },
            ),
        })
    };
    let jump = part(&own("jump"));
    let fall = part(&own("fall"));
    let land = part(&own("land"));
    let climbs = [
        part("step_up"),
        part("mantle").or(part("climb_1m")),
        part("climb_2m"),
        part("ledge"),
    ];
    let swim = part("swim");
    let tread = part("tread");
    let bare = {
        let sprint = part("sprint");
        let crouch = [part("crouch_idle"), part("crouch_walk")];
        Stances {
            sprint,
            crouch: match crouch {
                [Some(still), Some(moving)] => Some([still, moving]),
                _ => None,
            },
        }
    };
    let relaxed = match [
        part("relaxed_idle"),
        part("relaxed_walk"),
        part("relaxed_jog"),
    ] {
        [Some(idle), Some(walk), Some(jog)] => Some([idle, walk, jog]),
        _ => None,
    };
    let breaks = BREAKS.map(|kind| {
        (1..=9)
            .filter_map(|n| part(&format!("{kind}_{n}")))
            .collect::<Vec<_>>()
    });
    let acts: std::collections::HashMap<&'static str, Part> = ACTS
        .into_iter()
        .filter_map(|name| Some((name, part(name)?)))
        .collect();
    let hits = ['f', 'b', 'l', 'r'].map(|side| {
        (1..=5)
            .filter_map(|n| acts.get(format!("rifle_hit_{side}_{n}").as_str()).copied())
            .collect()
    });
    let above: std::collections::HashMap<&'static str, Part> = ABOVE
        .into_iter()
        .filter_map(|name| {
            let whole = acts.get(name)?;
            let node = graph.add_clip_with_mask(named(name)?, 1 << BELOW, 1.0, graph.root);
            Some((
                name,
                Part {
                    node,
                    cycle: whole.cycle,
                },
            ))
        })
        .collect();
    let mut apart: std::collections::HashMap<AnimationNodeIndex, Part> = above
        .iter()
        .filter_map(|(name, above)| Some((acts.get(name)?.node, *above)))
        .collect();
    let guess = Measure {
        speed: 0.0,
        start: 0.0,
        length: 1.0,
        support: [0.0; 16],
        swung: 0.0,
        drift: None,
        heading: None,
        faced: None,
        rises: None,
        high: None,
    };
    let mut every = std::collections::BTreeMap::new();
    for (name, clip) in &gltf.named_animations {
        let name = name.to_string();
        let node = match name.as_str() {
            n if n == own("idle") => Some(nodes[0]),
            n if n == own("walk") => Some(nodes[1]),
            n if jog.is_some() && n == own("jog") => Some(nodes[2]),
            n => part(n).map(|p| p.node),
        };
        let node = node.unwrap_or_else(|| graph.add_clip(clip.clone(), 1.0, graph.root));
        let cycle = measured(&name, guess);
        every.insert(name, Part { node, cycle });
    }
    let mut packed = std::collections::HashMap::new();
    let mut grips = std::collections::HashMap::new();
    let mut shelved = Vec::new();
    let played = played();
    for (pack, file) in packs {
        let path = crate::assets_dir()
            .join(model_dir(cast))
            .join("packs")
            .join(format!("{pack}.json"));
        let measures: Measures = crate::base::kept::read(&path).unwrap_or_default();
        let carriers: Carriers = crate::base::kept::read(&path).unwrap_or_default();
        for (name, carrying) in carriers.sequences {
            let Some(length) = measures.sequences.get(&name).map(|m| m.length) else {
                continue;
            };
            if !carrying.carrier.is_empty() {
                grips.insert(name, Grip::of(carrying.carrier, length));
            }
        }
        for (name, clip) in &file.named_animations {
            let name = name.to_string();
            if every.contains_key(&name) {
                warn!("model: {pack} pack's {name} is the character's own already");
                continue;
            }
            let mut cycle = measures.sequences.get(&name).copied().unwrap_or(guess);
            // A sequence made at another frame rate than it was baked at is
            // measured longer than it plays.
            if let Some(clip) = lengths.get(clip) {
                cycle.length = cycle.length.min((clip.duration() - cycle.start).max(0.1));
            }
            packed.insert(name.clone(), pack.to_string());
            if !played.contains(name.as_str()) {
                shelved.push((name, clip.clone(), cycle));
                continue;
            }
            let node = graph.add_clip(clip.clone(), 1.0, graph.root);
            every.insert(name, Part { node, cycle });
        }
    }
    let reel = |name: &str| every.get(name).copied();
    let knocks = KNOCKS.map(reel);
    let stun = match STUN.map(reel) {
        [Some(start), Some(hold), Some(end)] => Some([start, hold, end]),
        _ => None,
    };
    let falls = FALLS
        .into_iter()
        .filter_map(|name| Some((name, reel(name)?)))
        .collect();
    let rifle = drilled(Firearm::Rifle, &part);
    let mut sidearm = drilled(Firearm::Pistol, &|name| {
        part(name).or_else(|| every.get(name).copied())
    });
    if sidearm.gaits.is_some() {
        sidearm.trimmed_as(&rifle);
        for (role, name) in SIDEARM {
            let (Some(whole), Some(clip)) = (
                sidearm.acts.get(role).copied(),
                packs
                    .iter()
                    .find_map(|(_, file)| file.named_animations.get(name)),
            ) else {
                continue;
            };
            if ABOVE
                .iter()
                .any(|of| of.strip_prefix("rifle_") == Some(role))
                || role == DRAWN
            {
                let node = graph.add_clip_with_mask(clip.clone(), 1 << BELOW, 1.0, graph.root);
                let above = Part {
                    node,
                    cycle: whole.cycle,
                };
                apart.insert(whole.node, above);
                sidearm.above.push(above);
            }
        }
        sidearm.borrowing(&rifle);
    }
    let walking = measured(
        &own("walk"),
        Measure {
            speed: 2.8,
            start: 0.0,
            length: 1.5,
            support: [1.0; 16],
            swung: 0.0,
            drift: None,
            heading: None,
            faced: None,
            rises: None,
            high: None,
        },
    );
    let gait = |node, m: Measure| Gait {
        node,
        start: m.start,
        length: m.length,
        speed: m.speed,
    };
    let carried = carried(&every);
    Some(Model {
        scene: scene.clone(),
        graph: graphs.add(graph),
        idle: nodes[0],
        idle_cycle: measured(
            &own("idle"),
            Measure {
                speed: 0.0,
                start: 0.0,
                length: 7.5,
                support: [1.0; 16],
                swung: 0.0,
                drift: None,
                heading: None,
                faced: None,
                rises: None,
                high: None,
            },
        ),
        walk: gait(nodes[1], walking),
        jog: jog.map(|_| {
            gait(
                nodes[2],
                measured(
                    &own("jog"),
                    Measure {
                        speed: 5.6,
                        start: 0.0,
                        length: 1.8,
                        support: [1.0; 16],
                        swung: 0.0,
                        drift: None,
                        heading: None,
                        faced: None,
                        rises: None,
                        high: None,
                    },
                ),
            )
        }),
        jump,
        fall,
        land,
        climbs,
        swim,
        tread,
        arms: [rifle, sidearm],
        bare,
        relaxed,
        breaks,
        acts,
        hits,
        above,
        knocks,
        stun,
        falls,
        apart,
        every,
        packed,
        grips,
        shelved,
        carried,
    })
}

/// What a weapon held as `firearm` is stood, gone and fought with, of the
/// sequences `part` finds by name.
pub(super) fn drilled(firearm: Firearm, part: &dyn Fn(&str) -> Option<Part>) -> Drill {
    let of = |role: &str| part(&firearm.sequence(role)?);
    Drill {
        gaits: match [of("idle"), of("walk"), of("jog")] {
            [Some(idle), Some(walk), Some(jog)] => Some([idle, walk, jog]),
            _ => None,
        },
        air: [of("jump"), of("fall"), of("land")],
        low: Stances {
            sprint: of("sprint"),
            crouch: match [of("crouch_idle"), of("crouch_walk")] {
                [Some(still), Some(moving)] => Some([still, moving]),
                _ => None,
            },
        },
        ways: WAYS.map(|gait| {
            ["fr", "r", "br", "b", "bl", "l", "fl"].map(|way| of(&format!("{gait}_{way}")))
        }),
        acts: (ACTS.iter())
            .filter_map(|name| name.strip_prefix("rifle_"))
            .chain([DRAWN])
            .filter_map(|role| Some((role, of(role)?)))
            .collect(),
        above: Vec::new(),
        breaks: (1..=9)
            .filter_map(|n| of(&format!("idle_break_{n}")))
            .collect(),
    }
}

/// On a figure not to be drawn, until whatever owns how it is seen takes
/// this away: a figure is posed and held by the ground whether it is drawn
/// or not.
#[derive(Component)]
pub struct Undrawn;

/// A figure not yet drawn, and to be.
pub(super) type Unworn = (With<Figure>, Without<Worn>, Without<Undrawn>);

pub(super) fn attach(
    mut commands: Commands,
    models: Res<Models>,
    mut loading: ResMut<Loading>,
    assets: Res<AssetServer>,
    figures: Query<(Entity, Option<&Cast>), Unworn>,
) {
    let fallback = default_cast();
    for (figure, cast) in &figures {
        let cast = cast.map_or(fallback, |c| c.0.as_str());
        let Some(model) = models.0.get(cast) else {
            send_for(cast, &mut loading, &assets);
            continue;
        };
        let worn = commands
            .spawn((
                WorldAssetRoot(model.scene.clone()),
                Plays(model.graph.clone()),
                Afloat::default(),
                Transform::default(),
                ChildOf(figure),
            ))
            .observe(dress)
            .id();
        commands.entity(figure).insert(Worn {
            cast: cast.to_owned(),
            model: worn,
            player: None,
            stride: 0.0,
            // Each starts somewhere else in the idle, so a crowd standing
            // about does not breathe in step.
            resting: (figure.index_u32() as f32 * 1.618).fract() * 7.0,
            moving: 0.0,
            started: false,
            asleep: false,
            wet: 0.0,
            armed: 0.0,
            armed_stride: 0.0,
            firearm: Firearm::Rifle,
            drilled: false,
            up: false,
            drew: f32::MAX,
            support: 1.0,
            swung: 0.0,
            // `RENTEARTH_BREAK_AFTER=<seconds>` has every figure take its
            // first that soon, for a shot of one.
            calm: crate::base::dev::get("RENTEARTH_BREAK_AFTER")
                .and_then(|v| v.parse().ok())
                .unwrap_or(BEFORE_A_BREAK.0 + (figure.index_u32() as f32 * 0.618).fract() * 15.0),
            fidget: None,
            faced: f32::NAN,
            turn: None,
            was_low: false,
            shift: None,
            slid: 0.0,
            seat: 0.0,
            sighted: 0.0,
            steady: 0.0,
            low: 0.0,
            creep: 0.0,
            dash: 0.0,
            stroke: 0.0,
            treading: 0.0,
            fell: None,
            rose: None,
            letting_go: None,
            turned_up: 0.0,
            risen: false,
            thrown: false,
            exhibited: false,
            loose: Vec::new(),
            carriage: None,
        });
    }
}
