shader_type spatial;
render_mode unshaded, cull_disabled;

void vertex() {
	vec3 at = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	float free = smoothstep(0.04, 0.38, VERTEX.y);
	VERTEX.x += free * sin(TIME * 1.5 + at.x * 1.4 + at.z) * 0.018;
	VERTEX.z += free * sin(TIME * 1.3 - at.x + at.z * 1.6) * 0.012;
}

void fragment() {
	ALBEDO = COLOR.rgb;
	ROUGHNESS = 1.0;
}
