// One of the air's tables, as far from clear to murk as it rains (`air.rs`).

@group(0) @binding(0) var clear_air: texture_2d<f32>;
@group(0) @binding(1) var murk: texture_2d<f32>;
@group(0) @binding(2) var<uniform> share: vec4<f32>;

@fragment
fn fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = vec2<i32>(at.xy);
    return mix(textureLoad(clear_air, texel, 0), textureLoad(murk, texel, 0), share.x);
}
