shader_type canvas_item;

uniform sampler2D map_data : filter_nearest, repeat_disable;
uniform vec2 map_size = vec2(96.0, 64.0);
uniform vec2 player_at = vec2(23.0, 15.0);

float hash(vec2 at) {
	return fract(sin(dot(at, vec2(127.1, 311.7))) * 43758.5453);
}

void fragment() {
	vec2 tile = floor(UV * map_size);
	vec4 data = texture(map_data, (tile + 0.5) / map_size);
	float kind = floor(data.r * 255.0 + 0.5);
	vec3 color = vec3(0.18, 0.29, 0.19) + (hash(tile) - 0.5) * 0.045;
	if (kind > 3.5) {
		color = vec3(0.85, 0.71, 0.55);
	} else if (kind > 2.5) {
		color = vec3(0.47, 0.36, 0.27);
	} else if (kind > 1.5) {
		color = vec3(0.58, 0.56, 0.48);
	} else if (kind > 0.5) {
		color = vec3(0.26, 0.31, 0.31);
	}
	if (data.g > 0.5) {
		float crown = length(fract(UV * map_size) - 0.5);
		color = mix(color, vec3(0.37, 0.65, 0.35), 1.0 - smoothstep(0.5, 0.7, crown));
	}
	vec2 pos = UV * map_size;
	float marker = length(pos - player_at - vec2(0.5));
	float ring = 1.0 - smoothstep(0.75, 1.1, marker);
	color = mix(color, vec3(0.98, 0.76, 0.35), ring);
	color = mix(color, vec3(0.11, 0.14, 0.13), 1.0 - smoothstep(0.35, 0.48, marker));
	COLOR = vec4(color, 1.0);
}
