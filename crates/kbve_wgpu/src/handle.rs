use std::ffi::c_void;

/// What the `raw` pointer handed across the FFI actually is.
///
/// The discriminants are part of the ABI: Swift, Kotlin and any desktop shell
/// pass them as a `uint32_t`, so a value's meaning never changes and a new kind
/// takes the next number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    MetalLayer = 0,
    AndroidNativeWindow = 1,
    /// iOS `UIView*` — required by engines (Bevy) that mount a window handle
    /// and let wgpu attach its own CAMetalLayer.
    UiView = 2,
    /// Win32 `HWND`. The matching `HINSTANCE` is optional for wgpu and is not
    /// carried: it is recoverable from the window and nothing here needs it.
    Win32Hwnd = 3,
    /// Wayland `wl_surface*`. Needs the `wl_display*` as well, which is what
    /// the display pointer is for — a Wayland surface without its display
    /// cannot be turned into a handle.
    WaylandSurface = 4,
    /// X11 window id, passed as a pointer-sized integer rather than a pointer.
    /// Needs the `Display*` alongside it.
    XlibWindow = 5,
}

impl SurfaceKind {
    pub fn from_u32(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::MetalLayer),
            1 => Some(Self::AndroidNativeWindow),
            2 => Some(Self::UiView),
            3 => Some(Self::Win32Hwnd),
            4 => Some(Self::WaylandSurface),
            5 => Some(Self::XlibWindow),
            _ => None,
        }
    }

    /// Whether this kind is meaningless without a display pointer. The two
    /// Linux windowing systems are; every other kind carries everything it
    /// needs in `raw`.
    pub fn needs_display(self) -> bool {
        matches!(self, Self::WaylandSurface | Self::XlibWindow)
    }
}

pub struct SurfaceSource {
    // On a platform where every `*_target` arm below is the `unreachable!`
    // stub, the pointers are genuinely never read and `-D warnings` would
    // reject the crate there.
    #[cfg_attr(
        not(any(
            target_os = "ios",
            target_os = "macos",
            target_os = "android",
            target_os = "windows",
            all(unix, not(any(target_os = "ios", target_os = "macos"))),
        )),
        allow(dead_code)
    )]
    raw: *mut c_void,
    /// `wl_display*` or X11 `Display*`, and null for every other kind.
    #[cfg_attr(
        not(all(unix, not(any(target_os = "ios", target_os = "macos")))),
        allow(dead_code)
    )]
    display: *mut c_void,
    kind: SurfaceKind,
}

unsafe impl Send for SurfaceSource {}

impl SurfaceSource {
    /// # Safety
    /// `raw` must be a valid, non-null pointer matching `kind` for the
    /// lifetime of the resulting surface: a `CAMetalLayer*` for
    /// `MetalLayer`, an `ANativeWindow*` for `AndroidNativeWindow`.
    pub unsafe fn new(raw: *mut c_void, kind: SurfaceKind) -> Self {
        Self {
            raw,
            display: std::ptr::null_mut(),
            kind,
        }
    }

    /// As [`SurfaceSource::new`], for the kinds that also need a display
    /// pointer — see [`SurfaceKind::needs_display`].
    ///
    /// # Safety
    /// Same contract as [`SurfaceSource::new`], and `display` must be the
    /// matching `wl_display*` or `Display*`, valid for the same lifetime.
    pub unsafe fn with_display(raw: *mut c_void, display: *mut c_void, kind: SurfaceKind) -> Self {
        Self { raw, display, kind }
    }

    pub fn into_target(self) -> wgpu::SurfaceTargetUnsafe {
        match self.kind {
            SurfaceKind::MetalLayer => self.metal_target(),
            SurfaceKind::AndroidNativeWindow => self.android_target(),
            SurfaceKind::UiView => self.uiview_target(),
            SurfaceKind::Win32Hwnd => self.win32_target(),
            SurfaceKind::WaylandSurface => self.wayland_target(),
            SurfaceKind::XlibWindow => self.xlib_target(),
        }
    }

    #[cfg(target_os = "windows")]
    fn win32_target(self) -> wgpu::SurfaceTargetUnsafe {
        use raw_window_handle::{
            RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
        };
        use std::num::NonZeroIsize;

        let hwnd = NonZeroIsize::new(self.raw as isize).expect("null HWND");
        wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
            raw_window_handle: RawWindowHandle::Win32(Win32WindowHandle::new(hwnd)),
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn win32_target(self) -> wgpu::SurfaceTargetUnsafe {
        unreachable!("Win32Hwnd surface kind is only valid on Windows")
    }

    #[cfg(all(unix, not(any(target_os = "ios", target_os = "macos"))))]
    fn wayland_target(self) -> wgpu::SurfaceTargetUnsafe {
        use raw_window_handle::{
            RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
        };
        use std::ptr::NonNull;

        let surface = NonNull::new(self.raw).expect("null wl_surface");
        let display = NonNull::new(self.display).expect("null wl_display");
        wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(RawDisplayHandle::Wayland(WaylandDisplayHandle::new(
                display,
            ))),
            raw_window_handle: RawWindowHandle::Wayland(WaylandWindowHandle::new(surface)),
        }
    }

    #[cfg(not(all(unix, not(any(target_os = "ios", target_os = "macos")))))]
    fn wayland_target(self) -> wgpu::SurfaceTargetUnsafe {
        unreachable!("WaylandSurface surface kind is only valid on Wayland")
    }

    #[cfg(all(unix, not(any(target_os = "ios", target_os = "macos"))))]
    fn xlib_target(self) -> wgpu::SurfaceTargetUnsafe {
        use raw_window_handle::{
            RawDisplayHandle, RawWindowHandle, XlibDisplayHandle, XlibWindowHandle,
        };
        use std::ptr::NonNull;

        // The window is an XID, not an address: the caller passes it in the
        // pointer slot because the ABI has one word for it and no more. The
        // handle type is c_ulong, which is 32-bit on Windows and 64-bit on the
        // Unixes -- spelling it that way keeps this compiling for every target
        // the enum is checked against, not just the ones that can run X11.
        let window = self.raw as usize as std::ffi::c_ulong;
        let display = NonNull::new(self.display);
        wgpu::SurfaceTargetUnsafe::RawHandle {
            // Screen 0: the caller has one surface on one screen, and X11
            // multi-screen is not something this bridge has ever been handed.
            raw_display_handle: Some(RawDisplayHandle::Xlib(XlibDisplayHandle::new(display, 0))),
            raw_window_handle: RawWindowHandle::Xlib(XlibWindowHandle::new(window)),
        }
    }

    #[cfg(not(all(unix, not(any(target_os = "ios", target_os = "macos")))))]
    fn xlib_target(self) -> wgpu::SurfaceTargetUnsafe {
        unreachable!("XlibWindow surface kind is only valid on X11")
    }

    #[cfg(target_os = "ios")]
    fn uiview_target(self) -> wgpu::SurfaceTargetUnsafe {
        use raw_window_handle::{
            RawDisplayHandle, RawWindowHandle, UiKitDisplayHandle, UiKitWindowHandle,
        };
        use std::ptr::NonNull;

        let view = NonNull::new(self.raw).expect("null UIView");
        wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(RawDisplayHandle::UiKit(UiKitDisplayHandle::new())),
            raw_window_handle: RawWindowHandle::UiKit(UiKitWindowHandle::new(view)),
        }
    }

    #[cfg(not(target_os = "ios"))]
    fn uiview_target(self) -> wgpu::SurfaceTargetUnsafe {
        unreachable!("UiView surface kind is only valid on iOS")
    }

    #[cfg(any(target_os = "ios", target_os = "macos"))]
    fn metal_target(self) -> wgpu::SurfaceTargetUnsafe {
        wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(self.raw)
    }

    #[cfg(not(any(target_os = "ios", target_os = "macos")))]
    fn metal_target(self) -> wgpu::SurfaceTargetUnsafe {
        unreachable!("MetalLayer surface kind is only valid on Apple platforms")
    }

    #[cfg(target_os = "android")]
    fn android_target(self) -> wgpu::SurfaceTargetUnsafe {
        use raw_window_handle::{
            AndroidDisplayHandle, AndroidNdkWindowHandle, RawDisplayHandle, RawWindowHandle,
        };
        use std::ptr::NonNull;

        let window = NonNull::new(self.raw).expect("null ANativeWindow");
        let raw_window_handle = RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(window));
        let raw_display_handle = RawDisplayHandle::Android(AndroidDisplayHandle::new());
        wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(raw_display_handle),
            raw_window_handle,
        }
    }

    #[cfg(all(
        not(target_os = "android"),
        any(target_os = "ios", target_os = "macos")
    ))]
    fn android_target(self) -> wgpu::SurfaceTargetUnsafe {
        wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(self.raw)
    }

    #[cfg(all(
        not(target_os = "android"),
        not(any(target_os = "ios", target_os = "macos"))
    ))]
    fn android_target(self) -> wgpu::SurfaceTargetUnsafe {
        unreachable!("AndroidNativeWindow surface kind is only valid on Android")
    }
}

/// Persistent, clonable window handle for engines (e.g. Bevy) that mount a
/// `RawHandleWrapper` and create the surface themselves. Unlike
/// [`SurfaceSource`] it does not consume the pointer.
#[derive(Clone, Copy)]
pub struct NativeWindow {
    raw: *mut c_void,
    display: *mut c_void,
    kind: SurfaceKind,
}

/// The name this was called while the crate only served phones.
pub use self::NativeWindow as MobileWindow;

unsafe impl Send for NativeWindow {}
unsafe impl Sync for NativeWindow {}

impl NativeWindow {
    /// # Safety
    /// Same contract as [`SurfaceSource::new`].
    pub unsafe fn new(raw: *mut c_void, kind: SurfaceKind) -> Self {
        Self {
            raw,
            display: std::ptr::null_mut(),
            kind,
        }
    }

    /// # Safety
    /// Same contract as [`SurfaceSource::with_display`].
    pub unsafe fn with_display(raw: *mut c_void, display: *mut c_void, kind: SurfaceKind) -> Self {
        Self { raw, display, kind }
    }

    pub fn kind(&self) -> SurfaceKind {
        self.kind
    }
}

impl raw_window_handle::HasWindowHandle for NativeWindow {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        use raw_window_handle::{RawWindowHandle, WindowHandle};
        use std::ptr::NonNull;
        let raw = NonNull::new(self.raw).ok_or(raw_window_handle::HandleError::Unavailable)?;
        let handle = match self.kind {
            SurfaceKind::MetalLayer => {
                let mut h = raw_window_handle::AppKitWindowHandle::new(raw);
                let _ = &mut h;
                RawWindowHandle::AppKit(h)
            }
            SurfaceKind::AndroidNativeWindow => {
                RawWindowHandle::AndroidNdk(raw_window_handle::AndroidNdkWindowHandle::new(raw))
            }
            SurfaceKind::UiView => {
                RawWindowHandle::UiKit(raw_window_handle::UiKitWindowHandle::new(raw))
            }
            SurfaceKind::Win32Hwnd => {
                let hwnd = std::num::NonZeroIsize::new(self.raw as isize)
                    .ok_or(raw_window_handle::HandleError::Unavailable)?;
                RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(hwnd))
            }
            SurfaceKind::WaylandSurface => {
                RawWindowHandle::Wayland(raw_window_handle::WaylandWindowHandle::new(raw))
            }
            // An XID rather than an address, carried in the pointer slot. See
            // the c_ulong note in xlib_target.
            SurfaceKind::XlibWindow => RawWindowHandle::Xlib(
                raw_window_handle::XlibWindowHandle::new(self.raw as usize as std::ffi::c_ulong),
            ),
        };
        Ok(unsafe { WindowHandle::borrow_raw(handle) })
    }
}

impl raw_window_handle::HasDisplayHandle for NativeWindow {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        use raw_window_handle::{DisplayHandle, RawDisplayHandle};
        let raw = match self.kind {
            SurfaceKind::MetalLayer => {
                RawDisplayHandle::AppKit(raw_window_handle::AppKitDisplayHandle::new())
            }
            SurfaceKind::AndroidNativeWindow => {
                RawDisplayHandle::Android(raw_window_handle::AndroidDisplayHandle::new())
            }
            SurfaceKind::UiView => {
                RawDisplayHandle::UiKit(raw_window_handle::UiKitDisplayHandle::new())
            }
            SurfaceKind::Win32Hwnd => {
                RawDisplayHandle::Windows(raw_window_handle::WindowsDisplayHandle::new())
            }
            SurfaceKind::WaylandSurface => {
                let display = std::ptr::NonNull::new(self.display)
                    .ok_or(raw_window_handle::HandleError::Unavailable)?;
                RawDisplayHandle::Wayland(raw_window_handle::WaylandDisplayHandle::new(display))
            }
            SurfaceKind::XlibWindow => RawDisplayHandle::Xlib(
                raw_window_handle::XlibDisplayHandle::new(std::ptr::NonNull::new(self.display), 0),
            ),
        };
        Ok(unsafe { DisplayHandle::borrow_raw(raw) })
    }
}
