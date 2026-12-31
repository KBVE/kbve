# kbve_wgpu

Reusable native `wgpu` render-surface bridge. Renders through the device GPU —
Metal on iOS, Vulkan on Android, whatever the desktop offers — into a surface
handed in from somewhere else: a React Native Fabric view, or a Tauri window.
Not WebGPU-in-WebView.

The crate knows how to put a surface in front of a renderer. It does not know
what is being rendered, and nothing in it names a game.

## Layout

- `src/renderer/mod.rs` — the `SurfaceRenderer` trait and `InputEvent`.
- `src/renderer/triangle.rs` — a clear-colour and triangle renderer, the vertical slice.
- `src/renderer/bevy_host.rs` — `bevy` feature: hosts a Bevy `App` on the surface.
- `src/desktop.rs` — `tauri` feature: builds that host on a Tauri window.
- `src/handle.rs` — `CAMetalLayer*` / `ANativeWindow*` → `wgpu::SurfaceTargetUnsafe`, plus `MobileWindow`.
- `src/ffi.rs` — the C ABI and the renderer registry.
- `src/lib.rs` — Android JNI shim and a headless offscreen test.

## Hosting a game

`BevyHost` stands up the engine against the surface: wgpu device, the base
plugin set, `RenderCreation::Manual`, the raw handle mounted onto the primary
window. What it deliberately leaves out is the game, which arrives through a
closure:

```rust
use kbve_wgpu::{BevyHost, HostConfig, SurfaceRenderer};

let host = BevyHost::new(window, HostConfig {
    title: "My Game".into(),
    asset_root: asset_root.into(),
    width, height, scale,
    ..Default::default()
}, |app| {
    app.add_plugins(PhysicsPlugins::default());
    app.add_plugins(MyGamePlugins);
});
```

There is no `WinitPlugin`: the platform owns the event loop, and one `render()`
is one `App::update()` driven from CADisplayLink, Choreographer, or the desktop
shell's timer.

A game that wants the input and auth hooks wraps `BevyHost` in its own type and
forwards `render` and `resize` to it. Those hooks reach into the game's systems,
which is why they are not the host's business.

## The renderer registry

`kbve_wgpu_create_game` is one `#[no_mangle]` symbol in every build, because the
Swift and Kotlin views call it unconditionally and a missing symbol fails the
link. It dispatches to whatever the application registered:

```rust
kbve_wgpu::register_renderer_factory(|window, width, height, asset_root| {
    Ok(Box::new(MyGameRenderer::new(window, width, height, asset_root)?))
});
```

With nothing registered it returns null, which the callers already treat as
"surface unavailable". This is the seam that keeps the dependency pointing the
right way: applications depend on this crate, never the reverse.

## FFI contract

```c
WgpuSurface* kbve_wgpu_create(void* raw, uint32_t kind, uint32_t w, uint32_t h);
WgpuSurface* kbve_wgpu_create_with_display(void* raw, void* display, uint32_t kind,
                                           uint32_t w, uint32_t h);
WgpuSurface* kbve_wgpu_create_game(void* raw, uint32_t kind, uint32_t w, uint32_t h,
                                   const uint8_t* asset_root, size_t asset_root_len);
void kbve_wgpu_resize(WgpuSurface*, uint32_t w, uint32_t h);
int  kbve_wgpu_render(WgpuSurface*);   // 0 ok, 1 surface-lost (recreate), 2 error
void kbve_wgpu_pause(WgpuSurface*, bool);
void kbve_wgpu_input(WgpuSurface*, FfiInputEvent);
void kbve_wgpu_set_jwt(WgpuSurface*, const uint8_t* jwt, size_t len);
void kbve_wgpu_destroy(WgpuSurface*);
```

| `kind` | pointer | display pointer |
| --- | --- | --- |
| `0` | `CAMetalLayer*` | — |
| `1` | `ANativeWindow*` | — |
| `2` | iOS `UIView*` | — |
| `3` | Win32 `HWND` | — |
| `4` | Wayland `wl_surface*` | `wl_display*` |
| `5` | X11 window id | `Display*` |

Kinds `4` and `5` cannot be described by one pointer, so they go through
`kbve_wgpu_create_with_display`; `kbve_wgpu_create` refuses them rather than
building half a handle. The discriminants are ABI: a new kind takes the next
number and an existing one never moves.

The X11 window is an id rather than an address, passed in the pointer slot
because the ABI has one word for it. Its handle type is `c_ulong`, which is
32-bit on Windows and 64-bit on the Unixes, and the code spells it that way so
every target compiles even where X11 cannot run.

## Features

| feature | what it adds |
| --- | --- |
| _(none)_ | Surface handles, the trait, the triangle renderer, the FFI. No engine. |
| `bevy` | `BevyHost`. |
| `tauri` | `desktop::host_on_window`, and `bevy` with it. |

## Platform coverage

Every surface kind is `cfg`-gated to the platform it means something on, with an
`unreachable!` arm everywhere else, so the host's build says nothing about the
others. `check-windows` and `check-linux` compile the Win32, Wayland and X11
arms; both need their target installed and neither runs in CI until the runners
have them.

Android and iOS have no such check: their targets are not installed here. The
JNI shim and the UIKit handle paths were migrated as they stood, last built in
KBVE/kbve, and the first mobile shell to migrate is what will exercise them
again. Treat them as unverified since the edition move.

## Tasks

- `moon run kbve_wgpu:test` — the headless offscreen render test.
- `moon run kbve_wgpu:check-bevy` / `:check-tauri` — the feature builds.
- `moon run kbve_wgpu:check-windows` / `:check-linux` — the desktop surface kinds.

The iOS xcframework and Android jniLibs lanes from KBVE/kbve are not here yet:
they write into a React Native app that has not migrated.
