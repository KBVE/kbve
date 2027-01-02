shader_type spatial;
render_mode unshaded, cull_disabled;

varying vec3 world_at;

void vertex() {
	vec3 at = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	world_at = at;
	float breeze = sin(TIME * 1.7 + at.x * 1.4 + at.z * 1.1);
	VERTEX.x += VERTEX.y * breeze * 0.12;
	VERTEX.z += VERTEX.y * sin(TIME * 1.3 - at.x + at.z * 1.6) * 0.08;
}

void fragment() {
	float shade = fract(sin(dot(floor(world_at.xz * 3.0), vec2(127.1, 311.7))) * 43758.5453);
	ALBEDO = mix(vec3(0.06, 0.11, 0.03), vec3(0.12, 0.19, 0.055), shade);
	ROUGHNESS = 1.0;
}
