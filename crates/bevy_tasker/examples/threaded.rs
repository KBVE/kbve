//! Browser-only fixture for tests/browser/index.html.
#![cfg(all(target_arch = "wasm32", target_feature = "atomics"))]

use bevy_tasker::{is_worker, spawn, spawn_local, spawn_quick, start_workers};
use std::cell::Cell;
use std::future::poll_fn;
use std::rc::Rc;
use std::task::Poll;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    fn report(label: &str, worker: bool);
}

#[wasm_bindgen]
pub fn start(worker: &str, bundle: &str, count: usize) -> usize {
    start_workers(worker, bundle, Some(count))
}

#[wasm_bindgen]
pub fn probe() {
    spawn(async { report("normal", is_worker()) }).detach();
    spawn_quick(async { report("quick", is_worker()) }).detach();
    let pending = Rc::new(Cell::new(true));
    spawn_local(poll_fn(move |cx| {
        if pending.replace(false) {
            let waker = cx.waker().clone();
            spawn(async move {
                report("wake", is_worker());
                waker.wake();
            })
            .detach();
            return Poll::Pending;
        }
        report("resumed", is_worker());
        Poll::Ready(())
    }))
    .detach();
}

/// Only the waker crosses threads. The future and its Rc stay on the first worker.
static OWNER_WAKER: std::sync::Mutex<Option<std::task::Waker>> = std::sync::Mutex::new(None);

#[wasm_bindgen]
pub fn owner_probe() {
    let pending = Rc::new(Cell::new(true));
    spawn_local(poll_fn(move |cx| {
        if pending.replace(false) {
            *OWNER_WAKER.lock().unwrap() = Some(cx.waker().clone());
            report("owner_pending", is_worker());
            return Poll::Pending;
        }
        assert!(OWNER_WAKER.lock().unwrap().is_none());
        report("owner_resumed", is_worker());
        Poll::Ready(())
    }))
    .detach();
}

#[wasm_bindgen]
pub fn wake_owner() {
    let waker = OWNER_WAKER.lock().unwrap().take().unwrap();
    report("owner_wake", is_worker());
    waker.wake();
}
