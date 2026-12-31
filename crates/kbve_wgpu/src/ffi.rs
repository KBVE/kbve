use std::ffi::c_void;
use std::ptr;
use std::sync::OnceLock;

use crate::handle::{NativeWindow, SurfaceKind, SurfaceSource};
use crate::renderer::triangle::TriangleRenderer;
use crate::renderer::{InputEvent, SurfaceRenderer};

pub struct WgpuSurface {
    renderer: Box<dyn SurfaceRenderer>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiInputEvent {
    pub kind: u32,
    pub x: f32,
    pub y: f32,
    pub id: u32,
}

#[repr(i32)]
pub enum RenderStatus {
    Ok = 0,
    SurfaceLost = 1,
    Error = 2,
}

/// # Safety
/// `raw` must be a valid pointer for `kind` (CAMetalLayer* / ANativeWindow*).
/// Returns null on failure; the returned pointer must be freed with
/// `kbve_wgpu_destroy`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kbve_wgpu_create(
    raw: *mut c_void,
    kind: u32,
    width: u32,
    height: u32,
) -> *mut WgpuSurface {
    let Some(kind) = SurfaceKind::from_u32(kind) else {
        return ptr::null_mut();
    };
    if raw.is_null() {
        return ptr::null_mut();
    }
    if kind.needs_display() {
        log::error!("kbve_wgpu_create: {kind:?} needs kbve_wgpu_create_with_display");
        return ptr::null_mut();
    }
    // SAFETY: the caller's contract, checked above -- `raw` is non-null and
    // matches `kind`.
    let source = unsafe { SurfaceSource::new(raw, kind) };
    match TriangleRenderer::new(source, width, height) {
        Ok(renderer) => Box::into_raw(Box::new(WgpuSurface {
            renderer: Box::new(renderer),
        })),
        Err(err) => {
            log::error!("kbve_wgpu_create failed: {err}");
            ptr::null_mut()
        }
    }
}

/// As [`kbve_wgpu_create`], for a surface that needs a display pointer
/// alongside the window: Wayland and X11 both do, and neither can be described
/// by one pointer.
///
/// # Safety
/// `raw` must be valid for `kind`, and `display` must be the matching
/// `wl_display*` or `Display*`, both for the lifetime of the surface.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kbve_wgpu_create_with_display(
    raw: *mut c_void,
    display: *mut c_void,
    kind: u32,
    width: u32,
    height: u32,
) -> *mut WgpuSurface {
    let Some(kind) = SurfaceKind::from_u32(kind) else {
        return ptr::null_mut();
    };
    // An X11 window is an id, so a zero `raw` is the invalid one rather than a
    // null dereference -- the check is the same either way.
    if raw.is_null() {
        return ptr::null_mut();
    }
    if kind.needs_display() && display.is_null() {
        log::error!("kbve_wgpu_create_with_display: {kind:?} needs a display pointer");
        return ptr::null_mut();
    }
    // SAFETY: the caller's contract, checked above.
    let source = unsafe { SurfaceSource::with_display(raw, display, kind) };
    match TriangleRenderer::new(source, width, height) {
        Ok(renderer) => Box::into_raw(Box::new(WgpuSurface {
            renderer: Box::new(renderer),
        })),
        Err(err) => {
            log::error!("kbve_wgpu_create_with_display failed: {err}");
            ptr::null_mut()
        }
    }
}

/// The renderer a host application registers for [`kbve_wgpu_create_game`] to
/// build.
///
/// This is the seam that keeps the crate agnostic. `kbve_wgpu` knows how to put
/// a surface in front of a renderer; it does not know which game is being
/// rendered, and nothing here names one. An application registers its own
/// factory at startup -- typically one that builds a [`crate::BevyHost`] with
/// its plugin group -- and the C entry point below dispatches to it.
pub type RendererFactory =
    fn(NativeWindow, u32, u32, &str) -> Result<Box<dyn SurfaceRenderer>, String>;

static RENDERER_FACTORY: OnceLock<RendererFactory> = OnceLock::new();

/// Register the factory `kbve_wgpu_create_game` dispatches to. Returns false if
/// one was already registered, which is not an error worth aborting over: the
/// first registration wins and the mobile shells call create exactly once.
pub fn register_renderer_factory(factory: RendererFactory) -> bool {
    RENDERER_FACTORY.set(factory).is_ok()
}

/// Create a surface that hosts the registered game renderer instead of the
/// triangle.
///
/// A single symbol in every build, registered factory or not. The Swift and
/// Kotlin views call it unconditionally, so it has to exist or the host app
/// fails to link; with nothing registered it returns null, which those callers
/// already treat as "surface unavailable".
///
/// # Safety
/// Same pointer contract as [`kbve_wgpu_create`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kbve_wgpu_create_game(
    raw: *mut c_void,
    kind: u32,
    width: u32,
    height: u32,
    asset_root: *const u8,
    asset_root_len: usize,
) -> *mut WgpuSurface {
    let Some(kind) = SurfaceKind::from_u32(kind) else {
        return ptr::null_mut();
    };
    if raw.is_null() {
        return ptr::null_mut();
    }
    let Some(factory) = RENDERER_FACTORY.get() else {
        log::error!("kbve_wgpu_create_game: no renderer factory registered");
        return ptr::null_mut();
    };
    let asset_root = if asset_root.is_null() || asset_root_len == 0 {
        "assets".to_string()
    } else {
        // SAFETY: non-null and `asset_root_len` long by the caller's contract.
        let bytes = unsafe { std::slice::from_raw_parts(asset_root, asset_root_len) };
        std::str::from_utf8(bytes).unwrap_or("assets").to_string()
    };
    // SAFETY: the caller's contract, checked above.
    let window = unsafe { NativeWindow::new(raw, kind) };
    match factory(window, width.max(1), height.max(1), &asset_root) {
        Ok(renderer) => Box::into_raw(Box::new(WgpuSurface { renderer })),
        Err(err) => {
            log::error!("kbve_wgpu_create_game failed: {err}");
            ptr::null_mut()
        }
    }
}

/// # Safety
/// `surface` must be a live pointer from `kbve_wgpu_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kbve_wgpu_resize(surface: *mut WgpuSurface, width: u32, height: u32) {
    // SAFETY: a live pointer from kbve_wgpu_create, by the caller's contract.
    let Some(surface) = (unsafe { surface.as_mut() }) else {
        return;
    };
    surface.renderer.resize(width, height);
}

/// # Safety
/// `surface` must be a live pointer from `kbve_wgpu_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kbve_wgpu_render(surface: *mut WgpuSurface) -> i32 {
    // SAFETY: a live pointer from kbve_wgpu_create, by the caller's contract.
    let Some(surface) = (unsafe { surface.as_mut() }) else {
        return RenderStatus::Error as i32;
    };
    match surface.renderer.render() {
        Ok(()) => RenderStatus::Ok as i32,
        Err(crate::renderer::RenderError::SurfaceLost) => RenderStatus::SurfaceLost as i32,
        Err(err) => {
            log::warn!("kbve_wgpu_render: {err}");
            RenderStatus::Error as i32
        }
    }
}

/// # Safety
/// `surface` must be a live pointer from `kbve_wgpu_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kbve_wgpu_pause(surface: *mut WgpuSurface, paused: bool) {
    // SAFETY: a live pointer from kbve_wgpu_create, by the caller's contract.
    if let Some(surface) = unsafe { surface.as_mut() } {
        surface.renderer.set_paused(paused);
    }
}

/// # Safety
/// `surface` must be a live pointer from `kbve_wgpu_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kbve_wgpu_input(surface: *mut WgpuSurface, event: FfiInputEvent) {
    // SAFETY: a live pointer from kbve_wgpu_create, by the caller's contract.
    if let Some(surface) = unsafe { surface.as_mut() } {
        surface.renderer.input(InputEvent {
            kind: event.kind,
            x: event.x,
            y: event.y,
            id: event.id,
        });
    }
}

/// # Safety
/// `surface` must be live; `jwt` must point to `len` valid UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kbve_wgpu_set_jwt(surface: *mut WgpuSurface, jwt: *const u8, len: usize) {
    // SAFETY: a live pointer from kbve_wgpu_create, by the caller's contract.
    let Some(surface) = (unsafe { surface.as_mut() }) else {
        return;
    };
    if jwt.is_null() {
        return;
    }
    // SAFETY: non-null and `len` bytes long by the caller's contract.
    let bytes = unsafe { std::slice::from_raw_parts(jwt, len) };
    if let Ok(token) = std::str::from_utf8(bytes) {
        surface.renderer.set_jwt(token);
    }
}

/// # Safety
/// `surface` must be a pointer from `kbve_wgpu_create`, not previously freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kbve_wgpu_destroy(surface: *mut WgpuSurface) {
    if !surface.is_null() {
        // SAFETY: the pointer came from Box::into_raw above and the caller
        // promises it has not already been freed.
        drop(unsafe { Box::from_raw(surface) });
    }
}
