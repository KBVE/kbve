shader_type spatial;
render_mode cull_disabled, specular_disabled;

#include "res://meadow.gdshaderinc"

uniform vec3 player_at = vec3(10000.0, 0.0, 10000.0);

varying vec3 tone;
varying float rise;

void vertex() {
	vec3 foot = MODEL_MATRIX[3].xyz;
	vec3 at = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
	float own = meadow_speck(floor(foot.xz * 97.0) + UV.xx * 31.0);
	float high = at.y - foot.y;
	rise = UV.y;
	tone = meadow_color(foot.xz) * mix(0.7, 1.35, own);
	tone = mix(tone, tone * vec3(1.35, 1.2, 0.8), step(0.86, own));

	float gust = meadow_field(foot.xz * 0.35 - vec2(TIME * 0.55, TIME * 0.3)) - 0.35;
	float flutter = sin(TIME * (2.0 + own) + own * 40.0) * 0.07;
	vec2 push = vec2(0.8, 0.45) * (gust * 0.5 + flutter);

	vec2 away = at.xz - player_at.xz;
	float distance = length(away);
	float contact = 1.0 - smoothstep(0.15, 0.6, distance);
	push += away / max(distance, 0.001) * contact * 0.9;

	float bend = rise * rise;
	at.xz += push * high * bend;
	at.y -= high * bend * min(dot(push, push) * 0.6, 0.6);
	VERTEX = (inverse(MODEL_MATRIX) * vec4(at, 1.0)).xyz;
}

void fragment() {
	NORMAL = (VIEW_MATRIX * vec4(0.0, 1.0, 0.0, 0.0)).xyz;
	ALBEDO = tone * mix(0.6, 1.75, rise);
	ROUGHNESS = 1.0;
}
