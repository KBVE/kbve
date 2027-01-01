shader_type spatial;

uniform int kind = 0;
uniform vec4 tint : source_color = vec4(1.0);

varying vec3 world_at;

float speck(vec2 at) {
	return fract(sin(dot(at, vec2(127.1, 311.7))) * 43758.5453);
}

float field(vec2 at) {
	vec2 cell = floor(at);
	vec2 blend = fract(at);
	blend = blend * blend * (3.0 - 2.0 * blend);
	return mix(
		mix(speck(cell), speck(cell + vec2(1.0, 0.0)), blend.x),
		mix(speck(cell + vec2(0.0, 1.0)), speck(cell + vec2(1.0, 1.0)), blend.x),
		blend.y
	);
}

void vertex() {
	world_at = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

void fragment() {
	vec2 at = world_at.xz;
	float fleck = speck(floor(at * 22.0)) - 0.5;
	vec3 color;
	if (kind == 0) {
		float meadow = field(at * 0.72);
		color = mix(vec3(0.17, 0.25, 0.14), vec3(0.28, 0.34, 0.18), meadow);
		color += fleck * 0.024;
		float tuft = step(0.91, speck(floor(at * 5.0))) * (1.0 - smoothstep(0.02, 0.09, abs(fract(at.x * 5.0) - 0.48)));
		color = mix(color, vec3(0.34, 0.39, 0.19), tuft * 0.45);
	} else if (kind == 1) {
		color = vec3(0.17, 0.18, 0.19) + (field(at * 1.4) - 0.5) * 0.025 + fleck * 0.018;
		float rut = exp(-pow((abs(at.y - 15.5) - 0.85) * 5.0, 2.0));
		color *= 1.0 - rut * 0.055;
		float crack = 1.0 - step(0.014, abs(fract(at.x * 0.37 + sin(at.y * 2.0) * 0.016) - 0.5));
		color *= 1.0 - crack * 0.11;
		float stripe = 1.0 - step(0.035, abs(at.y - 15.5));
		stripe *= 1.0 - step(0.54, fract(at.x * 0.18));
		color = mix(color, vec3(0.77, 0.65, 0.34), stripe * 0.86);
	} else if (kind == 2) {
		color = vec3(0.43, 0.42, 0.38) + fleck * 0.014;
		vec2 paver = fract(at * 2.0 + vec2(mod(floor(at.y * 2.0), 2.0) * 0.5, 0.0));
		float joint = step(paver.x, 0.025) + step(paver.y, 0.025);
		color *= 1.0 - min(joint, 1.0) * 0.19;
	} else if (kind == 3) {
		color = vec3(0.42, 0.3, 0.21) + fleck * 0.018;
		float seam = 1.0 - step(0.025, fract(at.y * 2.5));
		color *= 1.0 - seam * 0.26;
	} else if (kind == 4) {
		color = vec3(0.23, 0.27, 0.29) + fleck * 0.014;
		vec2 slate = fract(at * 3.0 + vec2(mod(floor(at.y * 3.0), 2.0) * 0.5, 0.0));
		float seam = step(slate.x, 0.025) + step(slate.y, 0.025);
		color *= 1.0 - min(seam, 1.0) * 0.22;
	} else {
		color = tint.rgb * (0.92 + field(at * 2.0 + world_at.y) * 0.12);
		float siding = 1.0 - smoothstep(0.0, 0.035, fract(world_at.y * 3.4));
		color *= 1.0 - siding * 0.13;
		color *= mix(0.78, 1.0, smoothstep(0.3, 0.37, world_at.y));
	}
	ALBEDO = color;
	ROUGHNESS = 0.94;
}
