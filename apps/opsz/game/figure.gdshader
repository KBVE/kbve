shader_type spatial;
render_mode unshaded, cull_disabled, shadows_disabled;

// Places in a row of the palette, and not colors, so not source_color.
uniform sampler2DArray layers : filter_nearest, repeat_disable;
uniform sampler2D palette : source_color, filter_nearest, repeat_disable;
uniform vec2 cell;
instance uniform int layer = 0;
instance uniform int scheme = 0;
instance uniform float flash = 0.0;

vec4 paint(vec2 at) {
	ivec2 pixel = ivec2(clamp(at, vec2(0.0), cell - 1.0));
	int place = int(round(texelFetch(layers, ivec3(pixel, layer), 0).r * 255.0));
	return place == 0 ? vec4(0.0) : vec4(texelFetch(palette, ivec2(place, scheme), 0).rgb, 1.0);
}

void fragment() {
	// The mean of what a screen pixel covers, so that art drawn smaller or a little larger than
	// its size keeps its thin lines.
	vec2 at = UV * cell;
	vec2 wide = max(fwidth(at), vec2(0.001));
	vec4 sum = vec4(0.0);
	for (int y = 0; y < 3; y++) {
		for (int x = 0; x < 3; x++) {
			sum += paint(at + (vec2(float(x), float(y)) - 1.0) / 3.0 * wide);
		}
	}
	if (sum.a < 4.5) {
		discard;
	}
	ALBEDO = mix(sum.rgb / sum.a, vec3(1.0, 0.25, 0.15), flash);
}
