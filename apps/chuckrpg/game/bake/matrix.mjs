/** A column-major a * b. */
export const times = (a, b) => Array.from({ length: 16 }, (_, i) => [0, 1, 2, 3].reduce((sum, k) => sum + a[k * 4 + (i % 4)] * b[(i & ~3) + k], 0));
/** The inverse of a matrix that only turns, scales evenly and shifts. */
export function undo(m) {
	const k = m[0] ** 2 + m[1] ** 2 + m[2] ** 2;
	const turn = [0, 4, 8, 0, 1, 5, 9, 0, 2, 6, 10, 0].map((from, i) => (i % 4 === 3 ? 0 : m[from] / k));
	return [...turn, ...[0, 1, 2].map((r) => -(turn[r] * m[12] + turn[r + 4] * m[13] + turn[r + 8] * m[14])), 1];
}
export const apply = (m, p) => [0, 1, 2].map((k) => m[k] * p[0] + m[k + 4] * p[1] + m[k + 8] * p[2] + m[k + 12]);
export const sub = (a, b) => a.map((v, i) => v - b[i]);
export const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
export const unit = (a) => a.map((v) => v / (Math.hypot(...a) || 1));

/** Whether a line from `p` along `d` meets a triangle within `lo` to `hi` of its length. */
export function meets(p, d, a, b, c, lo, hi) {
	const [e, f] = [sub(b, a), sub(c, a)];
	const h = cross(d, f);
	const det = dot(e, h);
	if (Math.abs(det) < 1e-12) return false;
	const s = sub(p, a);
	const u = dot(s, h) / det;
	if (u < 0 || u > 1) return false;
	const q = cross(s, e);
	const v = dot(d, q) / det;
	if (v < 0 || u + v > 1) return false;
	const t = dot(f, q) / det;
	return t >= lo && t <= hi;
}
