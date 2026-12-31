/** The sky of the soul realm, towers of cloud with a pale light behind them. It needs `uNoise` and `uNow`. */
export const heavens = /* glsl */ `
const vec3 MOON = vec3(-0.232, 0.387, -0.893);
float cloud(vec3 p) {
	// They stand back from the way ahead and lean over it.
	float off = abs(p.x + 2.5 * sin(p.z * 0.09));
	float many = texture(uNoise, p * 0.021 + vec3(0.0, uNow * 0.0012, uNow * 0.0022)).r * 0.72 + texture(uNoise, p * 0.083 - vec3(uNow * 0.003, 0.0, 0.0)).g * 0.28;
	return many - 0.7 + 0.24 * smoothstep(2.0, 15.0, off) - 0.24 * smoothstep(7.0, 24.0, p.y);
}
vec3 heavens(vec3 d) {
	d.y = abs(d.y);
	float to = max(0.0, dot(d, MOON));
	vec3 back = mix(vec3(0.34, 0.47, 0.5), vec3(0.03, 0.06, 0.12), pow(d.y, 0.55));
	back += vec3(0.7, 0.85, 0.82) * (smoothstep(0.9975, 0.9985, to) * 0.8 + pow(to, 60.0) * 0.35 + pow(to, 7.0) * 0.22);
	vec3 color = vec3(0.0);
	float clear = 1.0;
	float start = 0.35 + 0.3 * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
	for (int i = 0; i < 20 && clear > 0.04; i++) {
		float t = 7.0 + pow((float(i) + start) / 20.0, 1.4) * 62.0;
		vec3 p = vec3(0.0, 1.6, 0.0) + d * t;
		float thick = cloud(p);
		if (thick <= 0.0) continue;
		float shade = clamp((thick - cloud(p + MOON * 3.2)) * 6.0 + 0.22, 0.0, 1.0);
		vec3 lit = mix(vec3(0.045, 0.075, 0.13), vec3(0.62, 0.74, 0.74), shade) + vec3(0.35, 0.4, 0.36) * pow(to, 9.0);
		float part = (1.0 - exp(-thick * (1.4 + t * 0.22))) * clear;
		color += mix(lit, vec3(0.32, 0.44, 0.48), smoothstep(16.0, 68.0, t) * 0.6) * part;
		clear -= part;
	}
	return color + back * clear;
}`;
