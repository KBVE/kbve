shader_type spatial;
render_mode cull_disabled, specular_disabled;

uniform vec3 player_at = vec3(10000.0, 0.0, 10000.0);

void vertex() {
	vec3 origin = MODEL_MATRIX[3].xyz;
	vec2 away = origin.xz - player_at.xz;
	float distance = length(away);
	float contact = 1.0 - smoothstep(0.22, 0.9, distance);
	vec2 direction = away / max(distance, 0.001);
	vec2 local_away = vec2(
		dot(direction, normalize(MODEL_MATRIX[0].xz)),
		dot(direction, normalize(MODEL_MATRIX[2].xz))
	);
	if (IN_SHADOW_PASS && length(VERTEX.xz) < 0.01) {
		VERTEX.xz *= 4.0;
	}
	float free = COLOR.a > 0.0 ? COLOR.a : smoothstep(0.04, 0.38, VERTEX.y);
	VERTEX.x += free * (sin(TIME * 1.5 + origin.x * 1.4 + origin.z) * 0.018 + local_away.x * contact * 0.2);
	VERTEX.z += free * (sin(TIME * 1.3 - origin.x + origin.z * 1.6) * 0.012 + local_away.y * contact * 0.2);
	VERTEX.y -= free * contact * 0.12;
}

void fragment() {
	NORMAL = (VIEW_MATRIX * vec4(0.0, 1.0, 0.0, 0.0)).xyz;
	ALBEDO = COLOR.rgb;
	ROUGHNESS = 1.0;
}
