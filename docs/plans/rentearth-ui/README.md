---
audited: 2026-12-10
status: partial
issues: []
---

# RentEarth — UI

What RentEarth takes from [bevy_lunex](https://github.com/bytestring-net/bevy_lunex)
(read at `15fdc857`, Bevy 0.20, crate 0.8.0 unpublished) and its showcase
[Bevypunk](https://github.com/IDEDARY/Bevypunk) (read at `1aadb85e`, Bevy
0.19), for the menus, HUD and in-world screens of a sci-fi sandbox. Touches the
cockpit (#97) and
[the languages plan](../rentearth-languages/README.md).

## Where we are

About 7,700 lines of `bevy_ui` under `apps/rentearth/game/src`: the kit in
`ui.rs` (one palette, layout at 1280x720 scaled by `fit`, draggable windows
kept between runs, faces carrying Devanagari and Japanese), and on it
`menu.rs`, `hud.rs`, `flight_hud.rs`, `inventory_ui.rs`, `story/panel.rs`,
`map.rs`, `launch.rs`, `people/talk.rs` and others, each aimed at the `Eye`
with `UiTargetCamera`. Nothing is drawn on a surface in the world yet.

## What lunex is

A retained layout engine apart from `bevy_ui`: nodes are `Sprite`, `Text2d`
or mesh entities placed by `UiLayout` (`window`, `boundary`, `solid` for a
fixed aspect, `flow` for flexbox-like runs) under a `UiLayoutRoot`, 2D under a
camera or 3D in the world (`new_3d`, scale 0.001 m per unit). Per-state
layouts and colours (`UiHover`, `UiClicked`, `UiIntro`, `UiOutro`) are blended
by weights that ease in and out, which is what gives Bevypunk its feel.

## Findings

- **Picking is orthographic only.** `picking.rs` matches only
  `Projection::Orthographic`; a 3D root seen by the perspective `Eye` gets no
  hover or click. Bevypunk's 3D panel is never clicked.
- **Any hierarchy change in the world relays out every UI.**
  `observer_recompute_on_hierarchy_add`/`_remove` trigger
  `RecomputeUiLayout` on every `ChildOf` added or removed anywhere, which
  touches every root. A city spawning and despawning people and shots would
  relay out each frame something is parented. Needs an upstream filter to
  `UiLayout` entities before it is used here.
- **`text3d` is on by default** and builds `Text3dPlugin { load_system_fonts:
  true }`: a scan of system fonts at startup, and its own text path apart
  from our language faces.
- **A second UI stack.** Its glow comes from sprites drawn by a `Camera2d`
  with `Bloom` and colours above 1.0; `bevy_ui` is drawn after post-process
  and does not bloom. Taking lunex for menus means a second camera, the
  sprite pipeline, and two systems of layout, scaling and fonts to keep
  alike.
- **It and `bevy_ui` meet through a texture.** Bevypunk's settings screen
  draws `bevy_ui` to an `Image` with its own camera and shows it in a lunex
  node (`UiEmbedding`). The same route puts our own screens on a mesh in the
  world without lunex.

## What we take

The ideas, onto our own kit; lunex itself only if step 5 shows `bevy_ui` on a
texture cannot carry the cockpit.

## Licences

Lunex and Bevypunk code: MIT OR Apache-2.0; code ported keeps a line of
attribution in the file. Bevypunk's art, video, music and the Ready Player Me
avatars (CC BY-NC-SA) are **not** usable: its README forbids any use outside
the demo. Rajdhani (`assets/fonts/rajdhani`, SIL OFL) is usable, from Google
Fonts, not from that repo.

## Steps done

| Step | What | State |
| ---- | ---- | ----- |
| 1 | `ui/motion.rs`: `Ease` (lit and shown weights, eased in and out on real time, a wait to stagger), `Looks` (fill, edge, glow, ink, shift at rest and lit, and where it comes in from), `Tint` for parts coloured by another's ease, `Held`, `Leaving` (goes out, then despawns). Pointer hover lights through `Hovered`. | done |
| 2 | `ui/reveal.rs`: `Reveal` types or decrypts a `Text` by grapheme; Devanagari and Japanese are typed whole, never scrambled. | done |
| 3 | `ui/frame.rs`: the chamfered frame drawn in code (fill, edge and a glow that follows the cut, white, tinted, laid behind the piece so its padding holds), 9-sliced with corners scaled as the screens are. Rajdhani SemiBold (`kbve-fonts`, OFL) as `ui::display()`, falling through to the kit's faces. `ui::panel`, `button` and `tabs` framed, titles underlined in `ACCENT`; the HUD plates and the loading screen in the same look. | done |
| 4 | The title, pause and settings screens: a left column, the title decrypted, buttons staggering in, sliding and glowing on hover, the screen fading out on leaving; a re-lay for a changed setting stands at once. | done |
| 5 | `holo.rs`: a hologram over each `ship_computer__*` piece, a kit screen drawn by its own `Camera2d` to a 960x540 texture, on a quad turned to the eye, blended and drawn 1.6x bright. Flight and ship pages of the ship's live readings, turned by tabs clicked through the eye's ray (`met`). Cameras run only within 14 m and ahead of the eye. | done |
| 6 | `visor.rs`: the HUD as a helmet's visor. Every plate laid in one 640x768 atlas at 2x, drawn by one UI camera only on a frame a plate changed, and each shown on a panel turned 20° in round its outer edge, by a camera of its own on layer 3 drawn over the world (no TAA smear, no wall cuts). Panels trail the eye's turns and spring back; on a helmet (any `Slot::Head`) they stutter on, off without one, and off the playing screen or with the map up. A panel past the atlas's room is drawn flat. | done |
| 7 | The ship's HUD: flown, the visor's plate reads the ship's hull and shield (the fit's `hull`/`shield`; no shield row unless one is fitted) where it read the pilot's health, mana and stamina, counting up to them. At the foot a console panel leaning back on the visor: speed and altitude in large figures, throttle in twenty segments (amber backward), the guns' slot with its wait drawn down over it, power to spare. The keys show for the first eight seconds aboard. | done |
| 8 | One system: `ui::LIVE` for what reads live, `ACCENT` for what is picked out, `WARN` for what is wrong, `SHADE` under anything over the sky. `ui::Said` words a text from the catalogue and follows the language; `ui::key` caps a key; `ui::scrim` and `ui::band` are the darks words stand on. Vitals are one large bar with what was lost marked on it and two thin ones; a compass (`compass.rs`) across the top; the flight HUD has a pitch ladder. Menus are driven by the keys or the pointer. | done |
| 9 | Settings on the title and pause screens (`settings::Choice`, put into effect by `options.rs`): field of view, shadow quality, reduced motion, VSync, fullscreen, the performance readout, language and the story's. Kept in `settings.json`. | done |

## Areas of focus

| # | Area | First step | Size | Needs |
| - | ---- | ---------- | ---- | ----- |
| 1 | ~~**States that ease.**~~ Done.  A `Tween` in `ui.rs`: a weight 0..1 per state (hover, pressed, shown) moving at its own speed in and out, blending a node's colours, offset and size between a base and a state look. Pointer `Over`/`Out` set it, as `UiHover` does. The menu buttons first. | `Tween` with a test of the weight over time; the title buttons slide and light on hover. | S | — |
| 2 | ~~**Text that decrypts.**~~ Done.  Animators as `fn(t, &str) -> String` (type-on, decrypt, scramble-reveal) on a `Text`, for titles and terminal readouts. They step by grapheme, not by `char`, and leave Devanagari and Japanese whole (shown plain or typed on, never scrambled). | Type-on and decrypt over `unicode-segmentation` graphemes, with a Hindi and a Japanese test. | S | — |
| 3 | ~~**A sci-fi look for the kit.**~~ Done in code, not art: the frames are drawn, not painted.  Our own 9-sliced frames for panels and buttons (`ImageNode` with `NodeImageMode::Sliced`), cut corners and chevrons, and Rajdhani as the Latin display face beside the language faces. Glow from `BoxShadow`, as `bevy_ui` does not bloom. | One frame and one button sprite, the title screen redrawn in them, checked in the game at 1x and 2x. | M | owner's art direction |
| 4 | ~~**Screens come and go.**~~ Done.  The title, pause and settings screens enter and leave by an `Intro`/`Outro` weight (1) rather than appearing whole. | Pause sliding in and out. | S | 1 |
| 5 | ~~**Screens in the world.**~~ Done as holograms over the computers rather than on their glass, which would need the screen's face found on each mesh.  A console or cockpit panel shows one of our `bevy_ui` screens drawn to an `Image` by its own camera, on the panel mesh's material. The pointer is a ray from the `Eye` to the panel, its UV turned into a pointer on that screen, so the screen picks as it would flat. One camera per screen shown, made when the panel is in view and dropped when not. | The ship's console showing the flight HUD, clicked through. Frame cost measured with `rentearth:game-hitches`. | M | #97 |
| 6 | **Lunex, if 5 falls short.** Only for what a texture cannot do well: many panels in one cockpit, or panels that are laid out in metres. Pinned to a rev, `default-features = false` (no `text3d`), a perspective picking backend of our own, and the hierarchy observer filtered to UI entities upstream first. | A patch upstream for the observer; then one 3D root on the console, measured against 5. | M–L | 5 |

| 7 | **What the holograms cost, measured.** An optimized build, `VSYNC=0`, a quiet machine, the cockpit shot's spot, against a build without `HoloPlugin`; a debug build behind other work told nothing. If it shows, draw each only when its words change. | `RENTEARTH_BENCH` at the cockpit, both ways. | S | 5 |
| 8 | **A click on a hologram is the world's too.** `select.rs` still picks what is under the cursor behind it. | `select` skips a press the holo pointer is over. | S | 5 |
| 10 | **The rest of the HUD on the visor.** The target frame and the climb reading are still flat on the eye (the nose, horizon and ring stay flat, as they mark the world); each becomes a panel, and the HUD's bars get a damage trail and a hit flash. Nothing damages the ship yet, so its hull stands full. | The target frame. | M | 6 |
| 9 | **The rest of the screens on the kit.** The map, the talk bubbles, the story's choices and the drone's panel still draw their own boxes; each moves to `ui::frame` and the display face, and buttons to `Ease`/`Looks`. | The map's panel. | M | 3 |

## Known limits

- `bevy_ui` does not bloom; glow is faked with shadows (3).
- Scrambled or decrypted text is Latin only (2).
- A hologram costs a camera and a texture while it is near and ahead (5); its texture is 2 MB.
- The visor costs two cameras however many panels: its own, over the world, while on, and the atlas's, on a frame a plate changed (the fps reading, four times a second). It does not bloom, as its camera is not HDR. A panel past the atlas's room is drawn flat.
- A hologram's UI root is not its child, as a UI node under a mesh is not laid out; it outlives the computer if the computer is despawned.
