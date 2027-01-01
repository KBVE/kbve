shader_type spatial;
render_mode unshaded, cull_disabled, shadows_disabled, depth_draw_never;

// The shape of whoever casts it, from the same layer as their picture.
uniform sampler2DArray layers : filter_nearest, repeat_disable;
uniform vec2 cell;
uniform vec2 foot;
uniform vec3 color : source_color = vec3(0.02, 0.03, 0.06);
uniform float dark = 0.72;
instance uniform int layer = 0;
instance uniform float much = 1.0;

float there(vec2 at) {
	if (any(lessThan(at, vec2(0.0))) || any(greaterThanEqual(at, cell))) {
		return 0.0;
	}
	float what = texelFetch(layers, ivec3(ivec2(at), layer), 0).r * 255.0;
	// The air behind a blade, which is the last three colors of gear, lets the light by.
	return what < 0.5 || (what > 76.5 && what < 79.5) ? 0.0 : 1.0;
}

void fragment() {
	vec2 at = UV * cell;
	// Sharp at the feet, and softer and fainter the further off what casts it is.
	float high = clamp((foot.y - at.y) / foot.y, 0.0, 1.0);
	float soft = mix(0.35, 2.5, high);
	float sum = 0.0;
	for (int y = -2; y <= 2; y++) {
		for (int x = -2; x <= 2; x++) {
			sum += there(at + vec2(float(x), float(y)) * soft * 0.5);
		}
	}
	ALBEDO = color;
	float cast = sum / 25.0 * dark * mix(1.0, 0.6, high) * much;
	// Where the feet keep the sky off the ground, whichever of them is down.
	vec2 off = (at - foot) / vec2(13.0, 10.0);
	float under = 0.5 * exp(-dot(off, off) * 1.6);
	ALPHA = 1.0 - (1.0 - cast) * (1.0 - under);
}
