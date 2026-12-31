// Where a war's orders land, and whose each soldier is. The view's constants
// are put in front of this; see `net::war_marks`.

import bevy_pbr::render::forward_io::VertexOutput;

// The layer's colour, and how far in from the edge its ring is cut.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> look: vec4<f32>;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let out = length(in.uv * 2.0 - 1.0);
    // A share of a ring that grows smaller, so it keeps its weight as it closes.
    if out > 1.0 || out < look.w {
        discard;
    }
    // Under `ISO_STANDING` the shown pass reads a shade the kit left, and over
    // it the ground's: this is what anything standing on it writes.
    return vec4<f32>(look.rgb, ISO_STANDING);
}
