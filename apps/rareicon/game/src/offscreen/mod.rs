//! The game run inside a worker of its own, off the page's main thread: the
//! page hands over the canvas as an `OffscreenCanvas` before the module starts,
//! and nothing the page does -- layout, sign-in, a collection -- holds a frame.
//!
//! There is no winit here. Bevy is given the canvas as a raw window handle and
//! its frames are driven from the worker's own `requestAnimationFrame`, which
//! is all winit does in a browser anyway.

mod input;

use std::cell::{OnceCell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;
use std::thread::ThreadId;

use bevy::app::PluginsState;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, RawHandleWrapper, RawHandleWrapperHolder, WindowWrapper};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    WebOffscreenCanvasWindowHandle, WindowHandle,
};
use wasm_bindgen::prelude::*;
use web_sys::OffscreenCanvas;

#[wasm_bindgen(inline_js = r#"
    export function rareicon_handed_canvas() {
        return globalThis.__rareicon_canvas ?? null;
    }

    export function rareicon_next_frame(step) {
        requestAnimationFrame(step);
    }
"#)]
extern "C" {
    fn rareicon_handed_canvas() -> Option<OffscreenCanvas>;
    fn rareicon_next_frame(step: &Closure<dyn FnMut(f64)>);
}

/// The canvas the page handed this worker, if it is the game's worker. Told
/// rather than guessed: every thread here is a worker, and only the one given
/// the canvas runs the game.
pub fn handed() -> Option<OffscreenCanvas> {
    rareicon_handed_canvas()
}

/// Frames drawn before the page is told the renderer works, as the page waited
/// on two frames after the surface was configured when it could see it.
const DREW_AFTER: u32 = 3;

/// Unit, and the canvas fetched again here: a plugin must be `Send`, and on a
/// build with shared memory no JavaScript value is.
pub struct OffscreenPlugin;

thread_local! {
    /// Kept for the life of the program: the window handle points at it, and
    /// a resource can be moved when its storage grows.
    static CANVAS: OnceCell<&'static OffscreenCanvas> = const { OnceCell::new() };
}

/// The page's canvas changed size: the backing store is the worker's to set
/// now, and the surface is configured from the window bevy is told about.
fn resize(width: u32, height: u32) {
    CANVAS.with(|canvas| {
        if let Some(canvas) = canvas.get() {
            canvas.set_width(width);
            canvas.set_height(height);
        }
    });
}

impl Plugin for OffscreenPlugin {
    fn build(&self, app: &mut App) {
        app.set_runner(run).add_plugins(input::InputBridgePlugin);
        let Some(canvas) = handed() else {
            return;
        };
        let canvas: &'static OffscreenCanvas = Box::leak(Box::new(canvas));
        CANVAS.with(|kept| {
            let _ = kept.set(canvas);
        });
        let handle = RawHandleWrapper::new(&WindowWrapper::new(Handle::new(canvas)))
            .expect("the canvas handle is made on the thread that draws with it");
        let world = app.world_mut();
        let Ok((window, holder)) = world
            .query_filtered::<(Entity, &RawHandleWrapperHolder), With<PrimaryWindow>>()
            .single(world)
        else {
            return;
        };
        // Filled now, while the app is being built, rather than by a startup
        // system: the renderer reads it to find its adapter before any of
        // those run, and WebGL2 has no adapter without a canvas to draw on.
        if let Ok(mut held) = holder.0.lock() {
            *held = Some(handle.clone());
        }
        world.entity_mut(window).insert(handle);
    }
}

/// Advances the app once a frame. Without winit nothing finishes the plugins:
/// the renderer's device arrives asynchronously a few frames in, and only
/// once every plugin is ready may the app be finished and stepped.
fn run(app: App) -> AppExit {
    let app = Rc::new(RefCell::new(app));
    let drawn = Rc::new(RefCell::new(0u32));
    let mut beat = crate::beat::Beat::default();
    let step: Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>> = Rc::new(RefCell::new(None));
    let again = step.clone();
    *step.borrow_mut() = Some(Closure::new(move |now: f64| {
        {
            let mut app = app.borrow_mut();
            match app.plugins_state() {
                PluginsState::Cleaned => {
                    // The refresh this frame will be shown on, not the wall
                    // clock as it starts; see `beat`.
                    if let Some(advance) = beat.advance(now) {
                        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                            advance,
                        ));
                    }
                    app.update();
                    let mut drawn = drawn.borrow_mut();
                    *drawn += 1;
                    if *drawn == DREW_AFTER {
                        crate::page::tell("drew");
                    }
                }
                PluginsState::Ready => {
                    app.finish();
                    app.cleanup();
                }
                _ => {}
            }
        }
        if let Some(step) = again.borrow().as_ref() {
            rareicon_next_frame(step);
        }
    }));
    if let Some(step) = step.borrow().as_ref() {
        rareicon_next_frame(step);
    }
    AppExit::Success
}

/// The canvas as a window handle. Raw handles are meant to be shared between
/// threads and a canvas cannot be, so the handle answers only on the thread
/// that made it -- which is the one thread this worker runs.
struct Handle {
    window: RawWindowHandle,
    made_on: ThreadId,
}

impl Handle {
    fn new(canvas: &OffscreenCanvas) -> Self {
        let canvas = NonNull::from(canvas).cast();
        Self {
            window: RawWindowHandle::WebOffscreenCanvas(WebOffscreenCanvasWindowHandle::new(
                canvas,
            )),
            made_on: std::thread::current().id(),
        }
    }
}

// SAFETY: never dereferenced off the thread that made it; `window_handle`
// refuses any other.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl HasWindowHandle for Handle {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        if std::thread::current().id() != self.made_on {
            return Err(HandleError::NotSupported);
        }
        // SAFETY: the canvas is the non-send resource the app holds for its
        // whole life, so the pointer outlives every borrow of it.
        Ok(unsafe { WindowHandle::borrow_raw(self.window) })
    }
}

impl HasDisplayHandle for Handle {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::web())
    }
}
