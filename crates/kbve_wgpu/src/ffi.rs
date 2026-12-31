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

// Unsupported target arms panic, which would abort across the C boundary.
fn native_kind(value: u32) -> Option<SurfaceKind> {
    let kind = SurfaceKind::from_u32(value)?;
    let supported = match kind {
        SurfaceKind::MetalLayer => cfg!(any(target_os = "ios", target_os = "macos")),
        SurfaceKind::UiView => cfg!(target_os = "ios"),
        SurfaceKind::AndroidNativeWindow => cfg!(target_os = "android"),
        SurfaceKind::Win32Hwnd => cfg!(target_os = "windows"),
        SurfaceKind::WaylandSurface | SurfaceKind::XlibWindow => cfg!(all(
            unix,
            not(any(
                target_os = "ios",
                target_os = "macos",
                target_os = "android"
            ))
        )),
    };
    supported.then_some(kind)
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
    let Some(kind) = native_kind(kind) else {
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
    let Some(kind) = native_kind(kind) else {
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
/// Register at startup before a mobile view asks for a game surface.
pub type RendererFactory =
    fn(NativeWindow, u32, u32, &str) -> Result<Box<dyn SurfaceRenderer>, String>;

static RENDERER_FACTORY: OnceLock<RendererFactory> = OnceLock::new();

/// Register the factory `kbve_wgpu_create_game` dispatches to. Returns false if
/// one was already registered, which is not an error worth aborting over: the
/// first registration wins and the mobile shells call create exactly once.
pub fn register_renderer_factory(factory: RendererFactory) -> bool {
    register_factory(&RENDERER_FACTORY, factory)
}

fn register_factory(slot: &OnceLock<RendererFactory>, factory: RendererFactory) -> bool {
    slot.set(factory).is_ok()
}

// ANativeWindow_fromSurface acquires a reference. Do not acquire it when
// game creation would immediately fail for lack of a registered renderer.
#[cfg(any(test, all(target_os = "android", feature = "bevy")))]
pub(crate) fn game_window(acquire: impl FnOnce() -> *mut c_void) -> *mut c_void {
    if RENDERER_FACTORY.get().is_none() {
        return ptr::null_mut();
    }
    acquire()
}

/// Create a surface using the registered game renderer.
/// Returns null without a factory, even when the Bevy feature is enabled.
///
/// # Safety
/// A null window is rejected. For other windows, follow [`kbve_wgpu_create`].
/// A non-null `asset_root`
/// must point to at least `asset_root_len` readable bytes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kbve_wgpu_create_game(
    raw: *mut c_void,
    kind: u32,
    width: u32,
    height: u32,
    asset_root: *const u8,
    asset_root_len: usize,
) -> *mut WgpuSurface {
    let Some(factory) = RENDERER_FACTORY.get() else {
        log::error!("kbve_wgpu_create_game: no renderer factory registered");
        return ptr::null_mut();
    };
    let Some(kind) = native_kind(kind) else {
        return ptr::null_mut();
    };
    if raw.is_null() {
        return ptr::null_mut();
    }
    if kind.needs_display() {
        return ptr::null_mut();
    }
    let root: &[u8] = if asset_root.is_null() || asset_root_len == 0 {
        &[]
    } else {
        // SAFETY: non-null and readable for the duration of the call.
        unsafe { std::slice::from_raw_parts(asset_root, asset_root_len) }
    };
    // SAFETY: the caller supplies the live window for this platform.
    let window = unsafe { NativeWindow::new(raw, kind) };
    dispatch_game(factory, window, width, height, root)
}

// Keep the native handle opaque to the dispatch logic.
fn dispatch_game<W>(
    factory: impl FnOnce(W, u32, u32, &str) -> Result<Box<dyn SurfaceRenderer>, String>,
    window: W,
    width: u32,
    height: u32,
    root: &[u8],
) -> *mut WgpuSurface {
    let root = if root.is_empty() {
        "assets"
    } else {
        std::str::from_utf8(root).unwrap_or("assets")
    };
    // Keep the host buffer separate from any work performed by the callback.
    let asset_root = root.to_owned();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_kind_numbers_match_the_native_contract() {
        use SurfaceKind::*;
        let kinds = [
            MetalLayer,
            AndroidNativeWindow,
            UiView,
            Win32Hwnd,
            WaylandSurface,
            XlibWindow,
        ];
        for (id, kind) in kinds.into_iter().enumerate() {
            assert_eq!(SurfaceKind::from_u32(id as u32), Some(kind));
            assert_eq!(kind as u32, id as u32);
            assert_eq!(kind.needs_display(), id >= 4);
        }
        assert_eq!(SurfaceKind::from_u32(6), None);
        assert_eq!(SurfaceKind::from_u32(u32::MAX), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_ffi_rejects_foreign_surface_kinds_before_dispatch() {
        for id in [0, 1, 2, 3, 6, u32::MAX] {
            assert_eq!(native_kind(id), None);
        }
        assert_eq!(native_kind(4), Some(SurfaceKind::WaylandSurface));
        assert_eq!(native_kind(5), Some(SurfaceKind::XlibWindow));
    }

    #[test]
    fn missing_factory_does_not_acquire_a_game_window() {
        let window = game_window(|| panic!("unexpected native window acquisition"));
        assert!(window.is_null());
    }

    #[test]
    fn missing_factory_returns_null_before_reading_native_handles() {
        assert!(RENDERER_FACTORY.get().is_none());
        // SAFETY: without a registered factory the bridge never accesses a window.
        let surface = unsafe {
            kbve_wgpu_create_game(
                ptr::null_mut(),
                SurfaceKind::UiView as u32,
                1,
                1,
                ptr::null(),
                0,
            )
        };
        assert!(surface.is_null());
    }

    #[test]
    fn duplicate_factory_registration_preserves_the_first_renderer() {
        // Keep the process-wide slot untouched so other tests can run in parallel.
        let slot = OnceLock::new();
        let first: RendererFactory = |_, _, _, _| Err("first renderer".into());
        let other: RendererFactory = |_, _, _, _| Err("other renderer".into());

        assert!(register_factory(&slot, first));
        assert!(!register_factory(&slot, first));
        assert!(!register_factory(&slot, other));
        let chosen = slot.get().copied().unwrap();
        assert!(std::ptr::fn_addr_eq(chosen, first));
    }

    #[test]
    fn game_dispatch_forwards_the_window_dimensions_and_asset_root() {
        struct Probe;
        impl SurfaceRenderer for Probe {
            fn resize(&mut self, _: u32, _: u32) {}
            fn render(&mut self) -> Result<(), crate::renderer::RenderError> {
                Ok(())
            }
        }

        let surface = dispatch_game(
            |window, width, height, root| {
                assert_eq!((window, width, height, root), ("view", 1, 720, "assets/雪"));
                Ok(Box::new(Probe))
            },
            "view",
            0,
            720,
            "assets/雪".as_bytes(),
        );
        assert!(!surface.is_null());
        // SAFETY: dispatch returned a live surface owned exclusively by this test.
        unsafe {
            let status = kbve_wgpu_render(surface);
            kbve_wgpu_destroy(surface);
            assert_eq!(status, RenderStatus::Ok as i32);
        }
    }

    #[test]
    fn game_dispatch_returns_null_on_factory_failure() {
        for bytes in [b"".as_slice(), &[0xff]] {
            let mut called = false;
            let surface = dispatch_game(
                |(), width, height, root| {
                    called = true;
                    assert_eq!((width, height, root), (640, 1, "assets"));
                    Err("controlled factory failure".into())
                },
                (),
                640,
                0,
                bytes,
            );
            assert!(called);
            assert!(surface.is_null());
        }
    }

    #[test]
    fn renderer_failures_have_distinct_native_statuses() {
        struct Probe(u32);
        impl SurfaceRenderer for Probe {
            fn resize(&mut self, width: u32, _: u32) {
                self.0 = width;
            }
            fn render(&mut self) -> Result<(), crate::renderer::RenderError> {
                use crate::renderer::RenderError;
                match self.0 {
                    0 => Ok(()),
                    1 => Err(RenderError::SurfaceLost),
                    _ => Err(RenderError::Other("test failure".into())),
                }
            }
        }
        let mut surface = WgpuSurface {
            renderer: Box::new(Probe(0)),
        };
        // SAFETY: the local surface is live, exclusively borrowed and never freed by FFI.
        unsafe {
            assert_eq!(kbve_wgpu_render(&mut surface), 0);
            kbve_wgpu_resize(&mut surface, 1, 1);
            assert_eq!(kbve_wgpu_render(&mut surface), 1);
            kbve_wgpu_resize(&mut surface, 2, 1);
            assert_eq!(kbve_wgpu_render(&mut surface), 2);
        }
    }
}
