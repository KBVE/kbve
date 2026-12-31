//! `RENTEARTH_RECORD=<file.mp4>` films the window through ffmpeg, a frame
//! held for as long as it was on screen, so a second into the film is a
//! second into the run; `<file>.json` says when it began. With
//! `RENTEARTH_CANVAS=window` and no shot or bench, the eye draws to a picture
//! the window's size in its own points instead of the window, so a play test
//! films with the screen asleep or locked, and the cursor still lands where
//! the picture shows.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};

const FPS: f32 = 15.0;
/// Rows of the film; the window is scaled down to it, never up.
const HEIGHT: u32 = 720;

struct Frame {
    at: Instant,
    bgra: bool,
    width: u32,
    height: u32,
    data: Vec<u8>,
}

static FILM: Mutex<Option<(Sender<Frame>, std::thread::JoinHandle<()>)>> = Mutex::new(None);

pub struct RecordPlugin;

/// The picture the eye draws to in place of the window, if it does.
#[derive(Resource, Clone)]
pub struct Canvas(Handle<Image>, UVec2);

/// A screenshot of what the eye draws: the canvas, or else the window.
pub fn screenshot(canvas: Option<&Canvas>) -> Screenshot {
    canvas.map_or_else(Screenshot::primary_window, |c| {
        Screenshot::image(c.0.clone())
    })
}

impl Plugin for RecordPlugin {
    fn build(&self, app: &mut App) {
        let own = ["RENTEARTH_SHOT", "RENTEARTH_BENCH"]
            .iter()
            .any(|n| crate::base::dev::set(n));
        if !own && crate::base::dev::get("RENTEARTH_CANVAS") == Some("window") {
            app.insert_resource(bevy::picking::input::PointerInputSettings {
                is_mouse_enabled: false,
                ..default()
            })
            .add_systems(Update, offscreen);
        }
        let Some(path) = crate::base::dev::get("RENTEARTH_RECORD").map(PathBuf::from) else {
            return;
        };
        let (send, frames) = channel();
        let writer = std::thread::spawn(move || write(path, frames));
        *FILM.lock().unwrap() = Some((send, writer));
        app.add_systems(Last, take);
    }
}

/// Ends the film and waits for ffmpeg to close it; true if there was one.
pub fn finish() -> bool {
    let Some((send, writer)) = FILM.lock().unwrap().take() else {
        return false;
    };
    drop(send);
    let _ = writer.join();
    true
}

fn offscreen(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    canvas: Option<ResMut<Canvas>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    eye: Query<Entity, With<crate::actors::camera::Eye>>,
) {
    let (Ok(window), Ok(eye)) = (window.single(), eye.single()) else {
        return;
    };
    let size = UVec2::new(window.width() as u32, window.height() as u32).max(UVec2::ONE);
    let image = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    match canvas {
        Some(mut canvas) if canvas.1 != size => {
            let _ = images.insert(&canvas.0, image);
            canvas.1 = size;
        }
        Some(_) => {}
        None => {
            let image = images.add(image);
            commands
                .entity(eye)
                .insert(RenderTarget::Image(image.clone().into()));
            commands.insert_resource(Canvas(image, size));
        }
    }
}

/// A click of the play test's at `at` on the canvas, a stage a frame: there
/// the pointer, then pressed, then let go. The window's own mouse is not
/// read in canvas mode: a hand on the machine would move what is clicked.
pub fn click(
    inputs: &mut MessageWriter<bevy::picking::pointer::PointerInput>,
    canvas: &Canvas,
    at: Vec2,
    stage: u8,
) {
    use bevy::picking::pointer::{Location, PointerAction, PointerButton, PointerId, PointerInput};
    let Some(target) = RenderTarget::Image(canvas.0.clone().into()).normalize(None) else {
        return;
    };
    let action = match stage {
        0 => PointerAction::Move { delta: Vec2::ZERO },
        1 => PointerAction::Press(PointerButton::Primary),
        _ => PointerAction::Release(PointerButton::Primary),
    };
    let location = Location {
        target,
        position: at,
    };
    inputs.write(PointerInput::new(PointerId::Mouse, location, action));
}

fn take(
    mut commands: Commands,
    time: Res<Time<Real>>,
    canvas: Option<Res<Canvas>>,
    mut due: Local<f32>,
) {
    if time.elapsed_secs() < *due {
        return;
    }
    *due = time.elapsed_secs() + 1.0 / FPS;
    commands
        .spawn(screenshot(canvas.as_deref()))
        .observe(|shot: On<ScreenshotCaptured>| {
            let at = Instant::now();
            let image = &shot.image;
            let bgra = match image.texture_descriptor.format {
                TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => true,
                TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => false,
                _ => return,
            };
            let (Some(data), Some((send, _))) = (&image.data, &*FILM.lock().unwrap()) else {
                return;
            };
            let _ = send.send(Frame {
                at,
                bgra,
                width: image.width(),
                height: image.height(),
                data: data.clone(),
            });
        });
}

fn write(path: PathBuf, frames: Receiver<Frame>) {
    let Some(first) = settled(&frames) else {
        return;
    };
    let began = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
        - first.at.elapsed().as_secs_f64();
    let _ = std::fs::write(
        path.with_extension("json"),
        format!("{{\"began\": {began:.3}, \"fps\": {FPS}}}"),
    );
    let Some((mut ffmpeg, mut into)) = ffmpeg(&path, &first) else {
        return;
    };
    let (start, mut written) = (first.at, 0u64);
    let mut last = first;
    loop {
        let next = frames.recv_timeout(Duration::from_secs_f32(1.0 / FPS));
        let now = match &next {
            Ok(frame) => frame.at,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Instant::now(),
            Err(_) => break,
        };
        let due = ((now - start).as_secs_f32() * FPS) as u64;
        while written < due {
            if into.write_all(&last.data).is_err() {
                return;
            }
            written += 1;
        }
        if let Ok(frame) = next {
            last = fit(frame, &last);
        }
    }
    let _ = into.write_all(&last.data);
    drop(into);
    let _ = ffmpeg.wait();
}

/// The first frame of a window that has kept its size for a second: one
/// opens small and grows to the screen's scale over its first frames.
fn settled(frames: &Receiver<Frame>) -> Option<Frame> {
    let mut since = frames.recv().ok()?;
    loop {
        let frame = frames.recv().ok()?;
        if (frame.width, frame.height) != (since.width, since.height) {
            since = frame;
        } else if frame.at - since.at >= Duration::from_secs(1) {
            return Some(frame);
        }
    }
}

/// A frame cut or padded to the film's size, if the window was resized.
fn fit(frame: Frame, film: &Frame) -> Frame {
    if (frame.width, frame.height) == (film.width, film.height) {
        return frame;
    }
    let (from, to) = (frame.width as usize * 4, film.width as usize * 4);
    let mut data = vec![0; film.data.len()];
    for (row, out) in frame.data.chunks(from).zip(data.chunks_mut(to)) {
        let n = from.min(to);
        out[..n].copy_from_slice(&row[..n]);
    }
    Frame {
        data,
        width: film.width,
        height: film.height,
        ..frame
    }
}

fn ffmpeg(path: &std::path::Path, first: &Frame) -> Option<(Child, ChildStdin)> {
    let pixels = if first.bgra { "bgra" } else { "rgba" };
    let size = format!("{}x{}", first.width, first.height);
    let rows = HEIGHT.min(first.height) & !1;
    let mut child = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "rawvideo", "-pix_fmt", pixels, "-s", &size])
        .args(["-r", &FPS.to_string(), "-i", "-"])
        .args(["-vf", &format!("scale=-2:{rows}"), "-pix_fmt", "yuv420p"])
        .args(if cfg!(target_os = "macos") {
            ["-c:v", "h264_videotoolbox", "-b:v", "3M"]
        } else {
            ["-c:v", "libx264", "-crf", "26"]
        })
        // Fragmented, so a run that dies mid-film still leaves one to watch.
        .args(["-movflags", "+frag_keyframe+empty_moov+default_base_moof"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .inspect_err(|e| warn!("record: ffmpeg did not start: {e}"))
        .ok()?;
    let into = child.stdin.take()?;
    Some((child, into))
}
