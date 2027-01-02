shader_type spatial;
render_mode unshaded, depth_test_disabled, cull_disabled, blend_mix;

void fragment() {
	vec2 at = (UV - vec2(0.5)) * vec2(1.0, 0.78);
	float core = length(at);
	float edge = 1.0 - smoothstep(0.3, 0.49, core);
	float rim = smoothstep(0.22, 0.34, core) * (1.0 - smoothstep(0.4, 0.49, core));
	ALBEDO = mix(vec3(0.04, 0.36, 0.44), vec3(0.25, 0.86, 0.81), rim);
	ALPHA = edge * (0.65 + rim * 0.18);
}
