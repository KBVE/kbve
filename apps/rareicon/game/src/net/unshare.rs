//! `WebSocket.send` refuses a view onto a `SharedArrayBuffer`, and on a
//! threaded module every `&[u8]` wasm-bindgen hands web-sys is one.
//!
//! So the first packet `aeronet_websocket` writes throws, its send loop ends,
//! and the reason it posts is dropped unawaited — the socket stays open, no
//! bytes reach the wire, and netcode times out fifteen seconds later with
//! nothing to say. Copying out of shared memory before the call is the whole
//! fix, at one packet-sized copy per packet.

/// Installs the copy. Call before anything opens a socket.
#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
pub fn install() {
    shim::rareicon_unshare_websocket_send();
}

#[cfg(not(all(target_arch = "wasm32", target_feature = "atomics")))]
pub fn install() {}

#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
mod shim {
    use wasm_bindgen::prelude::*;

    // Patching the prototype rather than the call site because the call site is
    // in a dependency. Idempotent, since a second patch would copy twice.
    #[wasm_bindgen(inline_js = r#"
        export function rareicon_unshare_websocket_send() {
            const send = WebSocket.prototype.send;
            if (send.rareiconUnshared) return;
            const copied = function (data) {
                if (
                    typeof SharedArrayBuffer !== "undefined" &&
                    ArrayBuffer.isView(data) &&
                    data.buffer instanceof SharedArrayBuffer
                ) {
                    return send.call(this, new Uint8Array(data).buffer);
                }
                return send.call(this, data);
            };
            copied.rareiconUnshared = true;
            WebSocket.prototype.send = copied;
        }
    "#)]
    extern "C" {
        pub fn rareicon_unshare_websocket_send();
    }
}
