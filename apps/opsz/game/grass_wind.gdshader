shader_type spatial;
render_mode unshaded, cull_disabled;

uniform vec3 player_at = vec3(10000.0, 0.0, 10000.0);
varying vec3 world_at;

void vertex() {
	vec3 at = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	world_at = at;
	vec2 away = at.xz - player_at.xz;
	float distance = length(away);
	float contact = 1.0 - smoothstep(0.2, 0.95, distance);
	vec2 direction = away / max(distance, 0.001);
	vec2 local_away = vec2(
		dot(direction, normalize(MODEL_MATRIX[0].xz)),
		dot(direction, normalize(MODEL_MATRIX[2].xz))
	);
	float breeze = sin(TIME * 1.7 + at.x * 1.4 + at.z * 1.1);
	VERTEX.x += VERTEX.y * (breeze * 0.12 + local_away.x * contact * 0.8);
	VERTEX.z += VERTEX.y * (sin(TIME * 1.3 - at.x + at.z * 1.6) * 0.08 + local_away.y * contact * 0.8);
	VERTEX.y *= 1.0 - contact * 0.55;
}

void fragment() {
	float shade = fract(sin(dot(floor(world_at.xz * 3.0), vec2(127.1, 311.7))) * 43758.5453);
	ALBEDO = COLOR.rgb * (0.84 + shade * 0.28);
	ROUGHNESS = 1.0;
}
