shader_type spatial;
render_mode cull_disabled, depth_draw_opaque, specular_disabled;

uniform sampler2D atlas : source_color, filter_linear_mipmap, repeat_disable;
instance uniform float crown_fade = 1.0;
varying vec3 world_at;

void vertex() {
	vec3 at = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	world_at = at;
	float free = smoothstep(0.8, 3.4, VERTEX.y);
	float breeze = sin(TIME * 1.3 + at.x * 0.72 + at.z * 0.59);
	float flutter = sin(TIME * 2.9 + at.x * 3.3 - at.z * 2.1);
	VERTEX.x += free * (breeze * 0.025 + flutter * 0.008);
	VERTEX.z += free * (breeze * 0.018 - flutter * 0.006);
}

void fragment() {
	float fleck = fract(sin(dot(floor(world_at * 45.0), vec3(127.1, 311.7, 73.9))) * 43758.5453);
	if (fleck > crown_fade) discard;
	if (UV.x < 0.0) {
		ALBEDO = COLOR.rgb;
		ALPHA = 1.0;
	} else {
		vec4 leaf = texture(atlas, UV);
		ALBEDO = leaf.rgb * COLOR.rgb;
		ALPHA = leaf.a;
	}
	ROUGHNESS = 1.0;
	ALPHA_SCISSOR_THRESHOLD = 0.5;
}
