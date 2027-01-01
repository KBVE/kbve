shader_type spatial;

uniform int kind = 0;

varying vec3 world_at;

float speck(vec2 at) {
	return fract(sin(dot(at, vec2(127.1, 311.7))) * 43758.5453);
}

void vertex() {
	world_at = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

void fragment() {
	vec2 at = world_at.xz;
	float fleck = speck(floor(at * 9.0)) - 0.5;
	vec3 color;
	if (kind == 0) {
		float patch = speck(floor(at * 1.8));
		color = mix(vec3(0.18, 0.27, 0.15), vec3(0.29, 0.36, 0.18), patch);
		vec2 blade = fract(at * 4.0);
		float grass = step(0.83, speck(floor(at * 4.0))) * step(blade.x, 0.18) * step(0.25, blade.y);
		color = mix(color, vec3(0.39, 0.43, 0.2), grass * 0.45);
	} else if (kind == 1) {
		color = vec3(0.17, 0.18, 0.19) + fleck * 0.045;
		float crack = 1.0 - step(0.014, abs(fract(at.x * 0.37 + sin(at.y * 2.0) * 0.016) - 0.5));
		color *= 1.0 - crack * 0.16;
		float stripe = 1.0 - step(0.035, abs(at.y - 15.5));
		stripe *= 1.0 - step(0.54, fract(at.x * 0.18));
		color = mix(color, vec3(0.77, 0.65, 0.34), stripe * 0.86);
	} else if (kind == 2) {
		color = vec3(0.43, 0.42, 0.38) + fleck * 0.035;
		vec2 paver = fract(at * 2.0 + vec2(mod(floor(at.y * 2.0), 2.0) * 0.5, 0.0));
		float joint = step(paver.x, 0.025) + step(paver.y, 0.025);
		color *= 1.0 - min(joint, 1.0) * 0.19;
	} else if (kind == 3) {
		color = vec3(0.42, 0.3, 0.21) + fleck * 0.04;
		float seam = 1.0 - step(0.025, fract(at.y * 2.5));
		color *= 1.0 - seam * 0.26;
	} else {
		color = vec3(0.23, 0.27, 0.29) + fleck * 0.035;
		vec2 slate = fract(at * 3.0 + vec2(mod(floor(at.y * 3.0), 2.0) * 0.5, 0.0));
		float seam = step(slate.x, 0.025) + step(slate.y, 0.025);
		color *= 1.0 - min(seam, 1.0) * 0.22;
	}
	ALBEDO = color;
	ROUGHNESS = 0.94;
}
