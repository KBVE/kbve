shader_type spatial;
render_mode unshaded, cull_disabled, shadows_disabled;
// For shadows to leave people out: they are flat, and a shadow would lie on them as on a wall.
stencil_mode write, compare_always, 1;

// Places in a row of the palette, and not colors, so not source_color.
uniform sampler2DArray layers : filter_nearest, repeat_disable;
uniform sampler2D palette : source_color, filter_nearest, repeat_disable;
uniform vec2 cell;
instance uniform int layer = 0;
instance uniform int scheme = 0;
instance uniform float flash = 0.0;

void fragment() {
	// A pixel of the art is one of the world's, and lies right on it: see Figure.snap.
	ivec2 pixel = ivec2(clamp(UV * cell, vec2(0.0), cell - 1.0));
	int place = int(round(texelFetch(layers, ivec3(pixel, layer), 0).r * 255.0));
	// What is above this says which leg it is, for the shadow.
	place &= 127;
	if (place == 0) {
		discard;
	}
	ALBEDO = mix(texelFetch(palette, ivec2(place, scheme), 0).rgb, vec3(1.0, 0.25, 0.15), flash);
}
