// Ported from Small Magic 2.2.1 src/meadow/world.js (MIT, © 2026 Patch); see apps/chuckrpg/THIRD-PARTY.md.
/** For a shader: how much of rune number `id` is at `at`, each way -1 to 1: a stave, strokes off it, and sometimes a dot. `px` is how wide a pixel is there. */
export const glyph = /* glsl */ `
float chance(float n) { return fract(sin(n * 91.7 + 3.1) * 43758.5453); }
float stroke(vec2 p, vec2 a, vec2 b) {
	vec2 way = b - a, to = p - a;
	return length(to - way * clamp(dot(to, way) / max(dot(way, way), 1e-4), 0.0, 1.0));
}
vec2 spot(float column, float row) { return vec2(column * 0.55 - 0.55, 0.9 - row * 0.45); }
float glyph(float id, vec2 at, float px) {
	float stave = floor(chance(id) * 3.0);
	float far = stroke(at, spot(stave, 0.0), spot(stave, 4.0));
	for (float s = 0.0; s < 3.0; s++) {
		float n = id * 7.0 + s * 3.0;
		if (s > 1.0 && chance(n) < 0.5) break;
		float from = floor(chance(n + 0.3) * 4.0);
		float column = mod(stave + 1.0 + floor(chance(n + 0.6) * 2.0), 3.0);
		float to = clamp(from + (chance(n + 0.9) < 0.5 ? 1.0 : -1.0) * (1.0 + floor(chance(n + 1.2) * 2.0)), 0.0, 4.0);
		far = min(far, stroke(at, spot(stave, from), spot(column, to)));
		if (chance(n + 1.5) < 0.35) far = min(far, stroke(at, spot(column, to), spot(stave, min(4.0, to + 1.0))));
	}
	return step(far, max(0.09, px * 0.7));
}`;
