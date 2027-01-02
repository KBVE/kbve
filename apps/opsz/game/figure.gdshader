shader_type spatial;
render_mode unshaded, cull_disabled, shadows_disabled;
// For shadows to leave people out: they are flat, and a shadow would lie on them as on a wall.
stencil_mode write, compare_always, 1;

// Places in a row of the palette, and not colors, so not source_color.
uniform sampler2DArray layers : filter_nearest, repeat_disable;
uniform sampler2D palette : source_color, filter_nearest, repeat_disable;
uniform sampler2D faces : source_color, filter_nearest, repeat_disable;
uniform vec2 cell;
uniform int side = 80;
uniform int finer = 2;
instance uniform int layer = 0;
instance uniform int scheme = 0;
instance uniform float flash = 0.0;

int strip(int at) {
	ivec2 size = ivec2(cell);
	return int(round(texelFetch(layers, ivec3(at % size.x, size.y + at / size.x, layer), 0).r * 255.0));
}

vec4 seen(ivec2 at, ivec2 corner) {
	ivec2 on = at - corner;
	if (all(greaterThanEqual(on, ivec2(0))) && all(lessThan(on, ivec2(side)))) {
		int shade = strip(4 + on.y * side + on.x);
		if (shade > 0) {
			return vec4(texelFetch(faces, ivec2(shade, scheme), 0).rgb, 1.0);
		}
	}
	int place = int(round(texelFetch(layers, ivec3(at / finer, layer), 0).r * 255.0)) & 127;
	return place < 16 ? vec4(0.0) : vec4(texelFetch(palette, ivec2(place, scheme), 0).rgb, 1.0);
}

void fragment() {
	// A pixel of the art is one of the world's, and lies right on it: see Figure.snap.
	vec2 fine = cell * float(finer);
	vec2 at = UV * fine;
	ivec2 corner = ivec2(strip(0) + strip(1) * 256, strip(2) + strip(3) * 256);
	vec4 sum;
	if (max(fwidth(at.x), fwidth(at.y)) > 1.3) {
		ivec2 low = ivec2(clamp(floor(at - 0.5), vec2(0.0), fine - 2.0));
		sum = seen(low, corner) + seen(low + ivec2(1, 0), corner) + seen(low + ivec2(0, 1), corner) + seen(low + ivec2(1, 1), corner);
	} else {
		sum = seen(ivec2(clamp(at, vec2(0.0), fine - 1.0)), corner) * 4.0;
	}
	if (sum.a < 2.0) {
		discard;
	}
	ALBEDO = mix(sum.rgb / sum.a, vec3(1.0, 0.25, 0.15), flash);
}
