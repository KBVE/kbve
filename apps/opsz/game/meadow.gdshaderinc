float meadow_speck(vec2 at) {
	vec3 p = fract(vec3(at.xyx) * 0.1031);
	p += dot(p, p.yzx + 33.33);
	return fract((p.x + p.y) * p.z);
}

float meadow_field(vec2 at) {
	vec2 cell = floor(at);
	vec2 blend = fract(at);
	blend = blend * blend * (3.0 - 2.0 * blend);
	return mix(
		mix(meadow_speck(cell), meadow_speck(cell + vec2(1.0, 0.0)), blend.x),
		mix(meadow_speck(cell + vec2(0.0, 1.0)), meadow_speck(cell + vec2(1.0, 1.0)), blend.x),
		blend.y
	);
}

float meadow_rough(vec2 at) {
	const mat2 turned = mat2(vec2(0.8, 0.6), vec2(-0.6, 0.8));
	float sum = 0.0;
	float much = 0.5;
	for (int i = 0; i < 4; i++) {
		sum += meadow_field(at) * much;
		at = turned * at * 2.03 + vec2(17.3, 9.1);
		much *= 0.5;
	}
	return sum / 0.9375;
}

vec3 meadow_color(vec2 at) {
	float lush = smoothstep(0.3, 0.7, meadow_rough(at * 0.17));
	float dry = smoothstep(0.52, 0.78, meadow_rough(at * 0.11 + vec2(40.0, 7.0)));
	float mottle = meadow_rough(at * 1.3 + vec2(3.0, 90.0)) - 0.5;
	vec3 color = mix(vec3(0.2, 0.28, 0.11), vec3(0.11, 0.21, 0.08), lush);
	color = mix(color, vec3(0.31, 0.29, 0.14), dry * 0.6);
	return color * (1.0 + mottle * 0.5);
}
