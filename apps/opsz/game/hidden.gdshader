shader_type spatial;
render_mode unshaded, cull_disabled, shadows_disabled, depth_draw_never, depth_test_disabled, fog_disabled;
stencil_mode read, compare_not_equal, 1;

uniform sampler2D seen : hint_depth_texture, filter_nearest, repeat_disable;
uniform sampler2DArray layers : filter_nearest, repeat_disable;
uniform vec2 cell;
uniform vec3 edge : source_color = vec3(0.45, 0.95, 1.0);
uniform vec3 inside : source_color = vec3(0.1, 0.45, 0.6);
uniform float filled = 0.35;
uniform float nearer = 0.3;
instance uniform int layer = 0;

bool body(ivec2 at) {
	if (any(lessThan(at, ivec2(0))) || any(greaterThanEqual(at, ivec2(cell)))) {
		return false;
	}
	int place = int(round(texelFetch(layers, ivec3(at, layer), 0).r * 255.0)) & 127;
	return place > 0 && (place < 93 || place > 95);
}

void fragment() {
	float depth = texture(seen, SCREEN_UV).r;
#if CURRENT_RENDERER == RENDERER_COMPATIBILITY
	depth = depth * 2.0 - 1.0;
#endif
	vec4 before = INV_PROJECTION_MATRIX * vec4(SCREEN_UV * 2.0 - 1.0, depth, 1.0);
	if (before.z / before.w < VERTEX.z + nearer) {
		discard;
	}
	ivec2 at = ivec2(floor(UV * cell));
	bool within = body(at);
	bool beside = body(at + ivec2(1, 0)) || body(at - ivec2(1, 0)) || body(at + ivec2(0, 1)) || body(at - ivec2(0, 1));
	if (!within && !beside) {
		discard;
	}
	ALBEDO = within ? inside : edge;
	ALPHA = within ? filled : 0.95;
}
