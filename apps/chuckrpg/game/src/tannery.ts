import { BoxGeometry, ConeGeometry, PlaneGeometry, Shape, ShapeGeometry, Vector2, type BufferGeometry } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { box, part, tube, type Ink } from './gear';
import { PARTS, TUFTS } from './hide';
import type { Tool } from './systems/handwork';

export { BOARDS, type Board } from './worktables';

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;

/** A frame of poles for a hide to be laced into, its foot at the origin. */
export function rack(): BufferGeometry {
	const [w, h] = [0.56, 1.72];
	return whole([
		...[-1, 1].flatMap((s) => [part(tube(0.026, 0.034, h, 6), 'yew', [s * w, h / 2, -0.12], [-0.14, 0, s * -0.02]), part(tube(0.02, 0.026, 1.5, 6), 'yew', [s * w, 0.68, -0.5], [0.42, 0, 0]), part(tube(0.034, 0.034, 0.07, 6), 'linen', [s * w, 1.62, -0.24])]),
		part(tube(0.024, 0.024, 1.36, 6), 'yew', [0, 1.62, -0.215], [0, 0, Math.PI / 2]),
		part(tube(0.024, 0.024, 1.3, 6), 'yew', [0, 0.6, -0.075], [0, 0, Math.PI / 2]),
	]);
}

/** A bench with an apron, its foot at the origin, and what a stitcher has about them on it. */
export function bench(): BufferGeometry {
	return whole([
		part(box(1.25, 0.06, 0.62), 'cork', [0, 0.86, 0]),
		part(box(1.16, 0.1, 0.03), 'hide', [0, 0.78, 0.27]),
		...[-1, 1].flatMap((s) => [-1, 1].map((t) => part(box(0.07, 0.83, 0.07), 'hide', [s * 0.55, 0.415, t * 0.24]))),
		part(tube(0.035, 0.04, 0.1, 7), 'cork', [0.5, 0.94, -0.2]),
		...[-0.012, 0.014].map((x, k) => part(tube(0.004, 0.004, 0.13, 4), 'steel', [0.5 + x, 1.03, -0.2 + x], [0.1 * k, 0, 0.12 - 0.3 * k])),
		part(tube(0.026, 0.026, 0.05, 7), 'linen', [-0.51, 0.915, -0.18]),
		part(box(0.16, 0.05, 0.2), 'leather', [-0.5, 0.915, 0.08], [0, 0.3, 0]),
	]);
}

/** A tailor's table, its foot at the origin: bolts of cloth at its back, a ball of yarn and a pincushion. */
export function table(): BufferGeometry {
	return whole([
		part(box(1.35, 0.05, 0.66), 'yew', [0, 0.865, 0]),
		part(box(1.24, 0.08, 0.03), 'cork', [0, 0.8, 0.29]),
		...[-1, 1].flatMap((s) => [-1, 1].map((t) => part(box(0.065, 0.84, 0.065), 'cork', [s * 0.6, 0.42, t * 0.26]))),
		part(box(1.15, 0.03, 0.5), 'cork', [0, 0.24, 0]),
		...(['red', 'sapphire', 'gold', 'cloth'] as const).map((ink, k) => part(tube(0.07, 0.07, 0.5, 9), ink, [-0.42 + k * 0.17, 0.325, 0], [Math.PI / 2, 0, 0])),
		part(box(0.26, 0.06, 0.2), 'linen', [-0.48, 0.92, -0.18], [0, 0.12, 0]),
		part(box(0.25, 0.05, 0.19), 'red', [-0.48, 0.975, -0.18], [0, -0.08, 0]),
		part(tube(0.03, 0.055, 0.05, 8), 'linen', [0.5, 0.915, -0.2]),
		part(tube(0.05, 0.03, 0.04, 8), 'linen', [0.5, 0.96, -0.2]),
		part(tube(0.035, 0.03, 0.035, 8), 'red', [0.55, 0.907, 0.08]),
		...[-0.012, 0.012].map((x) => part(tube(0.002, 0.002, 0.06, 4), 'steel', [0.55 + x, 0.95, 0.08], [0, 0, x * -14])),
	]);
}

/** Pulls a square in where a hide has no leg: wide at its corners, narrow between them. */
function drawn(g: BufferGeometry): BufferGeometry {
	const p = g.getAttribute('position');
	for (let i = 0; i < p.count; i++) {
		const [x, y] = [p.getX(i) * 2, p.getY(i) * 2];
		p.setXY(i, (x * (0.78 + 0.22 * y * y)) / 2, (y * (0.86 + 0.14 * x * x)) / 2);
	}
	return g;
}

/** One of `across` by `down` parts of a hide a metre wide and high about the origin, its flesh side to +z. */
function patch(k: number, across: number, down: number, ink: Ink, gap = 0): BufferGeometry {
	const [i, j] = [k % across, Math.floor(k / across)];
	return part(drawn(new PlaneGeometry(1 / across - gap, 1 / down - gap, 4, 4).translate((i + 0.5) / across - 0.5, 0.5 - (j + 0.5) / down, 0)), ink);
}
export const sheet = (ink: Ink): BufferGeometry => patch(0, 1, 1, ink);
export const damp = (k: number): BufferGeometry => patch(k, PARTS.across, PARTS.down, 'linen', 0.006);

/** A tuft of fur of a pelt a metre wide and high, combed downward. */
export function tuft(k: number): BufferGeometry {
	const { across, down } = TUFTS;
	const [i, j] = [k % across, Math.floor(k / across)];
	const [x, y] = [(i + 0.5) / across - 0.5, 0.5 - (j + 0.5) / down];
	const uneven = (n: number) => (Math.sin(k * 12.9 + n * 78.2) * 43758.5) % 1;
	// Locks that hang down over one another, each a spike flat to the hide.
	const locks = Array.from({ length: 15 }, (_, n) => {
		const [a, b] = [n % 5, Math.floor(n / 5)];
		const ink = (['fur', 'chalk', 'fur', 'fur', 'horn', 'fur', 'chalk'] as const)[(k * 5 + n * 3 + (k >> 2)) % 7];
		return part(new ConeGeometry(0.036, 0.15, 4).rotateX(Math.PI), ink, [x + (a - 2) * 0.052 + uneven(n) * 0.022, y + (1 - b) * 0.05 - 0.02 + uneven(n + 9) * 0.02, 0.014 + 0.005 * (2 - b)], [-0.1, uneven(n + 4), uneven(n + 2) * 0.22], [1, 1, 0.5]);
	});
	return drawn(whole(locks));
}

/** The lacing that holds a hide in its frame, for one a metre wide and high. */
export function lacing(): BufferGeometry {
	const cords = [-1, 1].flatMap((s) => [-0.42, -0.21, 0, 0.21, 0.42].flatMap((y) => [part(box(0.24, 0.008, 0.008), 'linen', [s * (0.6 - 0.09 * (1 - 4 * y * y)), y, 0.004], [0, 0, s * (y + 0.05) * 0.7])]));
	return whole([...cords, ...[-1, 1].flatMap((s) => [-0.36, -0.12, 0.12, 0.36].map((x) => part(box(0.008, 0.16, 0.008), 'linen', [x, s * 0.52, 0.004], [0, 0, x * s * 0.5])))]);
}

const handle = (ink: Ink = 'yew') => part(tube(0.013, 0.016, 0.11, 6), ink, [0, 0, 0]);
export const TOOLS: Record<'knife' | 'scraper' | 'brush' | 'awl' | 'needle', Tool> = {
	knife: { shape: whole([handle(), part(box(0.018, 0.012, 0.026), 'iron', [0, 0.06, 0]), part(box(0.004, 0.11, 0.024), 'steel', [0, 0.12, 0]), part(new BoxGeometry(0.004, 0.026, 0.026), 'steel', [0, 0.172, 0.0], [Math.PI / 4, 0, 0])]), tip: 0.19 },
	scraper: { shape: whole([handle(), part(tube(0.006, 0.008, 0.06, 5), 'iron', [0, 0.08, 0]), part(tube(0.055, 0.055, 0.006, 10), 'steel', [0, 0.13, 0], [0, 0, Math.PI / 2])]), tip: 0.185 },
	brush: { shape: whole([part(tube(0.01, 0.012, 0.2, 6), 'yew', [0, 0.03, 0]), part(tube(0.024, 0.016, 0.03, 7), 'hide', [0, 0.14, 0]), part(tube(0.018, 0.028, 0.055, 7), 'linen', [0, 0.18, 0])]), tip: 0.21 },
	awl: { shape: whole([part(tube(0.021, 0.013, 0.07, 7), 'yew', [0, 0, 0]), part(tube(0.0015, 0.005, 0.1, 5), 'steel', [0, 0.085, 0])]), tip: 0.135 },
	needle: { shape: whole([part(tube(0.0035, 0.0012, 0.12, 5), 'steel', [0, 0.06, 0]), part(tube(0.0018, 0.0018, 0.09, 4), 'linen', [0.006, -0.03, 0], [0, 0, 0.14])]), tip: 0.12 },
};

/** What a piece is sewn as: clothes that differ only in their colour are cut alike. */
const kindOf = (ref: string): string => (ref in SEAMS ? ref : `sew-${ref.split('-').at(-1)}`);
const DYES: Record<string, Ink> = { blue: 'sapphire', green: 'cloth', red: 'red', yellow: 'gold', knights: 'red' };
/** The seams of what is stitched, over a piece one wide and high from its lower left. */
const SEAMS: Record<string, (t: number) => [number, number]> = {
	'stitch-leather-gloves': (t) => [0.08 + 0.84 * t, 0.5 + 0.24 * Math.sin(t * Math.PI * 2)],
	'stitch-leather-boots': (t) => [0.1 + 0.8 * t, 0.84 - 0.66 * (t * t * (3 - 2 * t))],
	'stitch-leather-shoes': (t) => [0.08 + 0.84 * t, 0.3 + 0.34 * Math.sin(t * Math.PI) * (1 - 0.5 * t)],
	'stitch-leather-vest': (t) => [0.5 + 0.36 * Math.sin((t - 0.5) * Math.PI), 0.88 - 0.72 * Math.sin(t * Math.PI)],
	'stitch-ranger-hood': (t) => [0.14 + 0.72 * t, 0.16 + 0.68 * Math.sin(t * Math.PI) ** 0.7],
	'stitch-pack': (t) => [0.5 + 0.38 * Math.cos(t * Math.PI * 1.5 + Math.PI / 4) / Math.max(Math.abs(Math.cos(t * Math.PI * 1.5 + Math.PI / 4)), Math.abs(Math.sin(t * Math.PI * 1.5 + Math.PI / 4))), 0.46 + 0.34 * Math.sin(t * Math.PI * 1.5 + Math.PI / 4) / Math.max(Math.abs(Math.cos(t * Math.PI * 1.5 + Math.PI / 4)), Math.abs(Math.sin(t * Math.PI * 1.5 + Math.PI / 4)))],
	'stitch-riding-saddle': (t) => [0.08 + 0.84 * t, 0.62 - 0.34 * Math.sin(t * Math.PI) + 0.14 * Math.sin(t * Math.PI * 3)],
	'sew-tears': (t) => [0.08 + 0.84 * t, 0.5 + 0.1 * Math.asin(Math.sin(t * Math.PI * 5))],
	'weave-cloth': (t) => [0.5 + 0.42 * (2 / Math.PI) * Math.asin(Math.sin((t * 5 - 0.5) * Math.PI)), 0.12 + 0.76 * t],
	'roll-bandage': (t) => [0.06 + 0.88 * t, 0.5],
	'darn-cloth': (t) => [0.08 + 0.84 * t, 0.5 + 0.12 * Math.sin(t * Math.PI * 4)],
	'sew-bycocket': (t) => [0.06 + 0.86 * t, 0.26 + 0.2 * Math.sin(t * Math.PI)],
	'sew-trousers': (t) => (t < 0.5 ? [0.2 + 0.28 * Math.sin(t * Math.PI) ** 2, 0.08 + 1.28 * t] : [0.8 - 0.28 * Math.sin(t * Math.PI) ** 2, 0.08 + 1.28 * (1 - t)]),
	'sew-jacket': (t) => [0.5 + 0.28 * Math.sin((t - 0.5) * Math.PI), 0.86 - 0.74 * Math.sin(t * Math.PI)],
	'sew-dress': (t) => [0.5 + 0.38 * Math.sin((t - 0.5) * Math.PI), 0.88 - 0.8 * Math.sin(t * Math.PI) ** 0.8],
	'sew-cloak': (t) => [0.5 - 0.43 * Math.cos(t * Math.PI), 0.86 - 0.76 * Math.sin(t * Math.PI)],
	'sew-cape': (t) => [0.1 + 0.8 * t, 0.12 + 0.05 * Math.sin(t * Math.PI)],
	'stitch-leather-pauldron': (t) => [0.5 - 0.42 * Math.cos(t * Math.PI), 0.16 + 0.68 * Math.sin(t * Math.PI)],
};
/** What each is cut to before it is sewn. */
const CUTS: Record<string, [number, number][]> = {
	'stitch-leather-gloves': [[0, 0.2], [0, 0.84], [0.25, 0.92], [0.6, 0.98], [0.9, 0.9], [1, 0.65], [1, 0.4], [0.92, 0.18], [0.7, 0.1], [0.58, 0.12], [0.52, 0.02], [0.38, 0], [0.3, 0.12]],
	'stitch-leather-boots': [[0.03, 1], [0.28, 0.98], [0.5, 0.72], [0.7, 0.42], [0.95, 0.34], [1, 0.12], [0.96, 0], [0, 0], [0.05, 0.45]],
	'stitch-leather-shoes': [[0, 0.12], [0.02, 0.42], [0.2, 0.72], [0.45, 0.8], [0.7, 0.6], [0.95, 0.44], [1, 0.22], [0.92, 0.06], [0.08, 0]],
	'stitch-leather-vest': [[0.08, 0], [0, 0.55], [0.06, 1], [0.3, 1], [0.38, 0.74], [0.62, 0.74], [0.7, 1], [0.94, 1], [1, 0.55], [0.92, 0]],
	'stitch-ranger-hood': [[0, 0], [0.04, 0.5], [0.2, 0.86], [0.5, 1], [0.8, 0.86], [0.96, 0.5], [1, 0], [0.62, 0.06], [0.5, 0.2], [0.38, 0.06]],
	'stitch-pack': [[0.02, 0], [0, 0.8], [0.12, 0.96], [0.5, 1], [0.88, 0.96], [1, 0.8], [0.98, 0]],
	'stitch-riding-saddle': [[0, 0.62], [0.06, 0.96], [0.3, 0.8], [0.6, 0.8], [0.94, 1], [1, 0.6], [0.8, 0.44], [0.72, 0], [0.34, 0], [0.24, 0.42]],
	'sew-tears': [[0, 0.08], [0.02, 0.94], [0.5, 1], [1, 0.9], [0.97, 0.04], [0.45, 0]],
	'weave-cloth': [[0, 0], [0, 1], [1, 1], [1, 0]],
	'roll-bandage': [[0, 0.3], [0, 0.7], [1, 0.72], [1, 0.28]],
	'darn-cloth': [[0, 0.04], [0.03, 0.96], [0.52, 1], [1, 0.93], [0.96, 0.02], [0.4, 0]],
	'sew-bycocket': [[0, 0.16], [0.16, 0.44], [0.34, 0.88], [0.62, 0.94], [0.78, 0.5], [1, 0.22], [0.7, 0.1], [0.3, 0.08]],
	'sew-trousers': [[0.14, 0], [0.12, 1], [0.88, 1], [0.86, 0], [0.62, 0], [0.5, 0.66], [0.38, 0]],
	'sew-jacket': [[0.18, 0], [0.18, 0.5], [0.06, 0.3], [0, 0.36], [0.16, 0.92], [0.36, 1], [0.5, 0.9], [0.64, 1], [0.84, 0.92], [1, 0.36], [0.94, 0.3], [0.82, 0.5], [0.82, 0]],
	'sew-dress': [[0, 0], [0.32, 0.56], [0.16, 0.5], [0.14, 0.62], [0.32, 0.98], [0.5, 0.88], [0.68, 0.98], [0.86, 0.62], [0.84, 0.5], [0.68, 0.56], [1, 0], [0.5, -0.04]],
	'sew-cloak': [[0, 0.9], [0.05, 0.5], [0.2, 0.18], [0.5, 0], [0.8, 0.18], [0.95, 0.5], [1, 0.9], [0.62, 0.94], [0.5, 0.84], [0.38, 0.94]],
	'sew-cape': [[0, 0], [0.16, 0.96], [0.5, 0.88], [0.84, 0.96], [1, 0]],
	'stitch-leather-pauldron': Array.from({ length: 13 }, (_, k): [number, number] => [0.5 - 0.5 * Math.cos((k / 12) * Math.PI), 0.02 + 0.97 * Math.sin((k / 12) * Math.PI)]),
};
/** The piece a seam runs over, one wide and high about the origin, on a scrap that shows round its edge. */
export function cut(ref: string): BufferGeometry {
	const flat = (ink: Ink, more: number, z: number) => part(new ShapeGeometry(new Shape(CUTS[kindOf(ref)].map(([u, v]) => new Vector2(u, v)))), ink, [-0.5 * more, -0.5 * more, z], [0, 0, 0], [more, more, 1]);
	return whole([flat('dark', 1.03, 0.004), flat(/^(stitch|sew-tears)/.test(ref) ? 'hide' : (DYES[ref.split('-')[1]] ?? 'linen'), 1, 0.007)]);
}
const FINE = 96;

/** A line of places each as far from the next, in metres over a piece `size` large with its middle at the origin. */
export function seam(ref: string, [w, h]: [number, number]): [number, number][] {
	const all = Array.from({ length: FINE + 1 }, (_, k) => SEAMS[kindOf(ref)](k / FINE)).map(([u, v]): [number, number] => [(u - 0.5) * w, (v - 0.5) * h]);
	const far = [0];
	for (let k = 1; k <= FINE; k++) far.push(far[k - 1] + Math.hypot(all[k][0] - all[k - 1][0], all[k][1] - all[k - 1][1]));
	return Array.from({ length: FINE + 1 }, (_, k) => {
		const to = (k / FINE) * far[FINE];
		const i = Math.max(1, far.findIndex((f) => f >= to - 1e-9));
		const t = (to - far[i - 1]) / (far[i] - far[i - 1]);
		return [all[i - 1][0] + (all[i][0] - all[i - 1][0]) * t, all[i - 1][1] + (all[i][1] - all[i - 1][1]) * t];
	});
}

/** How far along a line a place is nearest it, 0 to 1, and how far from it. */
export function along(line: readonly (readonly number[])[], p: readonly number[]): { along: number; off: number } {
	let best = { along: 0, off: Infinity };
	for (let k = 1; k < line.length; k++) {
		const [a, b] = [line[k - 1], line[k]];
		const d = b.map((v, i) => v - a[i]);
		const long = d.reduce((n, v) => n + v * v, 0);
		const t = Math.max(0, Math.min(1, long ? d.reduce((n, v, i) => n + v * (p[i] - a[i]), 0) / long : 0));
		const off = Math.hypot(...a.map((v, i) => v + d[i] * t - p[i]));
		if (off < best.off) best = { along: (k - 1 + t) / (line.length - 1), off };
	}
	return best;
}
/** The place so far along a line. */
export function on(line: readonly (readonly number[])[], t: number): number[] {
	const at = Math.max(0, Math.min(1, t)) * (line.length - 1);
	const k = Math.min(line.length - 2, Math.floor(at));
	return line[k].map((v, i) => v + (line[k + 1][i] - v) * (at - k));
}
