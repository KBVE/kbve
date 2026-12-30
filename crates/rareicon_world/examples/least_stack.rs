//! The roads of a province first asked for by the index of a changed estate, on the stack rustc
//! links a browser module with. `least-stack.mjs` runs it here and as wasm and compares the two.

use bevy_math::IVec2;
use rareicon_world::bridge::{BridgeAt, BridgeSwap, Carries, Span, kind_for};
use rareicon_world::estate::{Estate, scoped};
use rareicon_world::settle::{network, province_of, roads_in};

/// The stack of a browser's main thread, and the least any thread we ship runs on.
#[cfg(not(target_arch = "wasm32"))]
const LEAST_STACK: usize = 1 << 20;

const AT: IVec2 = IVec2::new(9_000, -9_000);

/// A hash of the roads round [`AT`], laid with a bridge there `changed` or not.
#[unsafe(no_mangle)]
pub extern "C" fn roads(changed: u32) -> u32 {
    let mut estate = Estate::rows();
    if changed != 0 {
        let at = BridgeAt(AT);
        let to = Span {
            kind: kind_for(Carries::Lane).expect("a footbridge").id,
            low: AT,
            length: 3,
            width: 2,
            along_x: true,
        };
        estate.apply_bridge(BridgeSwap { at, to: Some(to) });
    }
    let province = province_of(AT);
    assert!(!network::is_built(province), "laid before it was asked for");
    scoped(estate, || {
        network::building(|| {
            rareicon_world::structures::worn(AT);
            roads_in(province)
                .iter()
                .flat_map(|road| &road.points)
                .flat_map(|at| [at.x.to_bits(), at.y.to_bits()])
                .fold(0x811c_9dc5, |hash: u32, word| {
                    (hash ^ word).wrapping_mul(0x0100_0193)
                })
        })
    })
}

fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let changed = u32::from(std::env::args().any(|arg| arg == "changed"));
        let hash = std::thread::Builder::new()
            .stack_size(LEAST_STACK)
            .spawn(move || roads(changed))
            .expect("a thread")
            .join()
            .expect("the roads laid");
        println!("{hash}");
    }
}
