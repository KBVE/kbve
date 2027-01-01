shader_type spatial;
render_mode cull_disabled;
// A horse's hair, whose sheet has root to tip in red, which strand in green, how far in front in blue; as `dyed` in ../../game/src/horse.ts colours it.

uniform sampler2D sheet : filter_linear_mipmap;
uniform vec3 mane = vec3(0.322, 0.18, 0.094);
uniform vec3 hide = vec3(0.38, 0.247, 0.145);

void fragment() {
	vec4 texel = texture(sheet, UV);
	float off = (texel.r - 0.3) / 0.12;
	float shines = 1.0 + 0.7 * texel.b * exp(-off * off);
	float much = mix(0.45, 1.55, texel.r) * (1.0 + 0.5 * (texel.g - 0.5)) * mix(0.55, 1.0, texel.b) * shines;
	vec3 color = clamp(mix(mane, hide, 0.3 * max(0.0, 2.0 * texel.g - 1.0)) * much, 0.0, 1.0);
	ALBEDO = pow(color, vec3(2.2));
	ROUGHNESS = 0.7;
	ALPHA = texel.a;
	ALPHA_SCISSOR_THRESHOLD = 0.5;
}
