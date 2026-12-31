// The meshlet prepass's shader for an opaque material no meshlet wears: Bevy
// builds that pass for every opaque material, and its own stand-in has two
// entry points.

import bevy_pbr::prepass::io::FragmentOutput;

@fragment
fn fragment() -> FragmentOutput {
    var out: FragmentOutput;
    return out;
}
