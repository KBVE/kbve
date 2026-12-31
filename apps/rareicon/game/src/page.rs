//! What the page told the game, and what the game tells the page.
//!
//! On the page these are its own tags, storage and globals. In the game's own
//! worker (see `offscreen`) there is no document: the page sends what it has
//! with the canvas, as `__rareicon_page`, and anything the game writes back
//! goes to it as a message. Every reader asks here and works the same in both.

// The storage, timers and tags are read by `net`, which an offline build leaves
// out.
#![cfg_attr(not(feature = "net"), allow(dead_code))]

use wasm_bindgen::prelude::*;

#[wasm_bindgen(inline_js = r#"
    const handed = () => globalThis.__rareicon_page ?? {};
    const on_the_page = () => typeof document !== 'undefined';

    export function rareicon_page_meta(name) {
        if (on_the_page()) {
            const tag = document.querySelector(`meta[name='${name}']`);
            return tag ? tag.getAttribute('content') : null;
        }
        return handed().meta?.[name] ?? null;
    }

    export function rareicon_page_stored(key) {
        if (on_the_page()) {
            try {
                return localStorage.getItem(key);
            } catch {
                return null;
            }
        }
        return handed().storage?.[key] ?? null;
    }

    export function rareicon_page_store(key, value) {
        if (on_the_page()) {
            try {
                localStorage.setItem(key, value);
            } catch {}
            return;
        }
        const page = (globalThis.__rareicon_page ??= {});
        (page.storage ??= {})[key] = value;
        postMessage({ kind: 'store', key, value });
    }

    export function rareicon_page_tell(kind) {
        if (on_the_page()) {
            if (kind === 'ready') globalThis.rareiconReady = true;
            return;
        }
        postMessage({ kind });
    }

    export function rareicon_page_play() {
        const asked = globalThis.__rareicon_play;
        return asked?.length ? asked.shift() : null;
    }

    export function rareicon_page_mirror(name, value, push, cap) {
        if (!on_the_page()) postMessage({ kind: 'trace', name, value, push, cap });
    }

    export function rareicon_page_fetch(request) {
        return fetch(request);
    }

    let asked = 0;

    export function rareicon_page_token() {
        if (on_the_page()) {
            return Promise.resolve(globalThis.rareiconToken?.() ?? null).catch(() => null);
        }
        const id = ++asked;
        return new Promise((resolve) => {
            const waiting = (globalThis.__rareicon_waiting ??= new Map());
            waiting.set(id, resolve);
            postMessage({ kind: 'token', id });
            // A page that never answers leaves the knock a guest, not stuck.
            setTimeout(() => {
                if (waiting.delete(id)) resolve(null);
            }, 10000);
        });
    }

    export function rareicon_page_report(url, body) {
        if (on_the_page()) {
            globalThis.rareiconReport?.(url, body);
            return;
        }
        postMessage({ kind: 'report', url, body });
    }

    export function rareicon_page_mail(method, path, body) {
        if (on_the_page()) {
            return Promise.resolve(globalThis.rareiconMail?.(method, path, body) ?? null).catch(() => null);
        }
        const id = ++asked;
        return new Promise((resolve) => {
            const waiting = (globalThis.__rareicon_waiting ??= new Map());
            waiting.set(id, resolve);
            postMessage({ kind: 'mail', id, method, path, body });
            // An unanswered page reads as the post being out of reach.
            setTimeout(() => {
                if (waiting.delete(id)) resolve({ status: 0, body: null });
            }, 30000);
        });
    }

    export function rareicon_page_after(ms, then) {
        setTimeout(then, ms);
    }
"#)]
extern "C" {
    fn rareicon_page_meta(name: &str) -> Option<String>;
    fn rareicon_page_stored(key: &str) -> Option<String>;
    fn rareicon_page_store(key: &str, value: &str);
    fn rareicon_page_tell(kind: &str);
    fn rareicon_page_mirror(name: &str, value: &JsValue, push: bool, cap: u32);
    fn rareicon_page_fetch(request: &web_sys::Request) -> js_sys::Promise;
    fn rareicon_page_report(url: &str, body: &str);
    #[cfg(feature = "net")]
    fn rareicon_page_token() -> js_sys::Promise;
    #[cfg(feature = "net")]
    fn rareicon_page_mail(method: &str, path: &str, body: Option<String>) -> js_sys::Promise;
    fn rareicon_page_after(ms: i32, then: &JsValue);
    fn rareicon_page_play() -> Option<String>;
}

/// The way the page's menu chose, once, after play was left for it: `off`,
/// `1` or `local`, as its `net` pick says.
pub fn asked_to_play() -> Option<String> {
    rareicon_page_play()
}

/// A `<meta>` tag's content, by its full name, trimmed; `None` when absent or
/// empty.
pub fn meta(name: &str) -> Option<String> {
    rareicon_page_meta(name)
        .map(|content| content.trim().to_string())
        .filter(|content| !content.is_empty())
}

/// Whether the page carries the tag at all, whatever it says.
pub fn tagged(name: &str) -> bool {
    rareicon_page_meta(name).is_some()
}

/// A value the page keeps for this player across visits.
pub fn stored(key: &str) -> Option<String> {
    rareicon_page_stored(key)
}

pub fn store(key: &str, value: &str) {
    rareicon_page_store(key, value);
}

/// A word to the page: `drew` once frames reach the canvas, `ready` once the
/// world around the player is laid.
pub fn tell(kind: &str) {
    rareicon_page_tell(kind);
}

/// `fetch` from whichever global this is running on: a worker has its own.
pub fn fetch(request: &web_sys::Request) -> js_sys::Promise {
    rareicon_page_fetch(request)
}

/// The signed-in player's session token as the page has it now, or `None` for
/// a guest: `window.rareiconToken`, which may refresh before it answers. From
/// the game's worker the page is asked over a message and has ten seconds.
#[cfg(feature = "net")]
pub async fn token() -> Option<String> {
    wasm_bindgen_futures::JsFuture::from(rareicon_page_token())
        .await
        .ok()?
        .as_string()
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty())
}

/// A report sent by the page, as whoever is signed in there, and not at all
/// for a guest: the session is the page's. See `play-auth.ts`.
pub fn report(url: &str, body: &str) {
    rareicon_page_report(url, body);
}

/// A `/mail` route asked by the page as the signed-in player: its status and
/// its body as JSON text, or `None` for a guest. Status 0 never reached it.
/// See `window.rareiconMail` in `play-auth.ts`.
#[cfg(feature = "net")]
pub async fn mail(method: &str, path: &str, body: Option<String>) -> Option<(u16, String)> {
    let answer = wasm_bindgen_futures::JsFuture::from(rareicon_page_mail(method, path, body))
        .await
        .ok()?;
    if answer.is_null() || answer.is_undefined() {
        return None;
    }
    let status = js_sys::Reflect::get(&answer, &JsValue::from_str("status"))
        .ok()
        .and_then(|status| status.as_f64())
        .unwrap_or(0.0) as u16;
    let body = js_sys::Reflect::get(&answer, &JsValue::from_str("body"))
        .ok()
        .and_then(|body| js_sys::JSON::stringify(&body).ok())
        .and_then(|text| text.as_string())
        .unwrap_or_default();
    Some((status, body))
}

/// Runs `then` after `ms`, on this thread's own timer.
pub fn after(ms: i32, then: &JsValue) {
    rareicon_page_after(ms, then);
}

/// A dev trace just written onto [`global`], copied to the page when that is
/// not the page: its readers -- `web/e2e`, a console -- look on `window`.
/// `push` appends, keeping the last `cap`; otherwise the value replaces.
pub fn mirror(name: &str, value: &JsValue, push: bool, cap: u32) {
    rareicon_page_mirror(name, value, push, cap);
}

/// The global the game's dev traces are left on: the page's `window` there,
/// the worker's own scope here.
pub fn global() -> js_sys::Object {
    js_sys::global()
}
