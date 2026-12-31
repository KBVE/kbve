import type { BufferGeometry } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { box, part, tube } from './gear';
import type { Tool } from './systems/handwork';
import { JOINTS, LENGTHS, TURNS, limbs, type Way } from './woodwork';

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;

/** Where the carpenter's bench stands, before the woodcutter's house, which way whoever works at it faces it from, how high and how far toward them what is worked on lies, and how wide and deep that is, in metres. */
export const SHOP = { x: -5.2, z: 137.95, yaw: 0, high: 0.915, near: 0.09, size: [0.84, 0.4] as [number, number] };

/** The bench, its foot at the origin: a thick top with a vice, a stack of boards under it and shavings about it. */
export function shop(): BufferGeometry {
	return whole([
		part(box(1.5, 0.09, 0.62), 'cork', [0, 0.85, 0]),
		part(box(1.36, 0.14, 0.05), 'yew', [0, 0.74, 0.25]),
		...[-1, 1].flatMap((s) => [...[-1, 1].map((t) => part(box(0.1, 0.81, 0.1), 'yew', [s * 0.64, 0.405, t * 0.22])), part(box(0.05, 0.08, 0.42), 'hide', [s * 0.64, 0.2, 0])]),
		// The vice.
		part(box(0.3, 0.16, 0.05), 'crust', [-0.45, 0.81, 0.355]),
		part(tube(0.017, 0.017, 0.16, 6), 'iron', [-0.45, 0.79, 0.4], [Math.PI / 2, 0, 0]),
		part(tube(0.008, 0.008, 0.2, 5), 'yew', [-0.45, 0.79, 0.47], [0, 0, 0.9]),
		// Boards under it, and one that leans on its end.
		...[0, 1, 2].map((k) => part(box(1.1, 0.03, 0.2), k % 2 ? 'crust' : 'crumb', [0.02 * k, 0.26 + k * 0.032, 0.02 - k * 0.03], [0, 0.03 * k, 0])),
		part(box(0.18, 1.3, 0.03), 'crumb', [0.84, 0.64, -0.06], [0, Math.PI / 2, 0.14]),
		// A mallet and a pot of pegs.
		part(box(0.07, 0.07, 0.12), 'yew', [0.62, 0.932, -0.2], [0, 0.5, 0]),
		part(tube(0.012, 0.012, 0.2, 5), 'cork', [0.53, 0.92, -0.14], [0, 0.5, Math.PI / 2]),
		part(tube(0.04, 0.034, 0.09, 8), 'crust', [-0.64, 0.94, -0.21]),
		...Array.from({ length: 14 }, (_, k) => part(box(0.05, 0.006, 0.02), k % 3 ? 'crumb' : 'linen', [Math.sin(k * 7.3) * 0.7, 0.012, 0.35 + Math.cos(k * 4.1) * 0.3], [0.5 * Math.sin(k * 3), k * 1.9, 0.4 * Math.cos(k * 5)])),
	]);
}

const handle = part(tube(0.013, 0.016, 0.11, 6), 'yew');
export const TOOLS: Record<'saw' | 'drawknife' | 'card' | 'wrench', Tool> = {
	saw: { shape: whole([part(box(0.024, 0.1, 0.045), 'yew', [0, 0, 0.004]), part(box(0.0035, 0.3, 0.075), 'steel', [0, 0.2, 0.004], [0.04, 0, 0]), ...Array.from({ length: 12 }, (_, k) => part(box(0.004, 0.012, 0.012), 'iron', [0, 0.065 + k * 0.024, -0.034 + k * 0.001], [Math.PI / 4, 0, 0]))]), tip: 0.3 },
	drawknife: { shape: whole([handle, part(tube(0.006, 0.008, 0.06, 5), 'iron', [0, 0.08, 0]), part(box(0.15, 0.008, 0.03), 'iron', [0, 0.115, 0]), part(box(0.14, 0.02, 0.006), 'steel', [0, 0.13, 0.008])]), tip: 0.145 },
	card: { shape: whole([handle, part(box(0.006, 0.05, 0.012), 'iron', [0, 0.075, 0]), part(box(0.075, 0.06, 0.004), 'steel', [0, 0.125, 0])]), tip: 0.155 },
	wrench: { shape: whole([part(box(0.018, 0.2, 0.012), 'steel', [0, 0.06, 0]), part(box(0.05, 0.024, 0.016), 'steel', [0, 0.165, 0]), ...[-1, 1].map((s) => part(box(0.014, 0.04, 0.016), 'steel', [s * 0.02, 0.19, 0]))]), tip: 0.2 },
};
export const TAKES: Record<Way, keyof typeof TOOLS> = { saw: 'saw', shave: 'drawknife', tiller: 'card', bolt: 'wrench' };

/** The line each is sawn to: how far from the middle of the board it is, in half widths of it, 0 to 1 along it. */
const LINES: Record<string, (t: number) => number> = {
	'build-stool': (t) => 0.62 * Math.sin(t * Math.PI) - 0.3,
	'build-buckler': (t) => 0.7 * Math.sin(t * Math.PI) - 0.35,
	'build-wooden-shield': (t) => 0.45 - 0.75 * t * t,
	'build-chest': (t) => 0.18 * Math.sin(t * Math.PI * 2),
	'build-table': (t) => 0.35 * Math.cos(t * Math.PI),
};
export const line = (ref: string, t: number): number => LINES[ref]?.(t) ?? 0;
/** The width of the board that is sawn, in metres, and the most that whoever saws looks aside of the cut to lean the saw all the way over. */
export const BOARD = { wide: 0.26, leans: 0.07 };

/** Streaks along a board, in each part up or down as its grain pulls. */
export const streaks = (part_: number, side: number): BufferGeometry => {
	const [w] = SHOP.size;
	const long = w / TURNS;
	return whole(Array.from({ length: 6 }, (_, k) => part(box(long * 0.72, 0.004, 0.002), k % 2 ? 'cork' : 'crust', [(part_ + 0.5) * long - w / 2 + ((k * 7) % 3) * 0.01 - 0.01, ((k + 0.5) / 6 - 0.5) * BOARD.wide * 0.94, 0], [0, 0, side * 0.3])));
};

/** One length of a stave, `coats` shavings from done, along x about the origin. */
export function length(coats: number): BufferGeometry {
	const r = 0.021 + coats * 0.0065;
	return part(tube(r, r, SHOP.size[0] / LENGTHS - 0.003, coats ? 6 : 10), coats > 1 ? 'chalk' : coats ? 'crust' : 'crumb', [0, 0, 0], [0, 0, Math.PI / 2]);
}
/** The grain on one: feathers that open toward where they come from, so that they point the way the knife goes. */
export const feathers = (): BufferGeometry =>
	whole([-1, 0, 1].flatMap((k) => [-1, 1].map((s) => part(box(0.034, 0.008, 0.004), 'dark', [k * 0.036 - 0.01, s * 0.0115, 0], [0, 0, -s * 0.72]))));

/** How far from the middle of the frame its bolts stand, across and up, in metres, how far one stands out for each turn it still wants, and how far the frame tips for each it is pulled aside, in radians. */
export const FRAME = { wide: 0.27, deep: 0.11, stands: 0.009, tips: 0.05 };
/** Sharpened boards side by side over two rails. */
export const frame = (): BufferGeometry =>
	whole([
		...[-0.1, 0.08].map((y) => part(box(0.74, 0.045, 0.02), 'yew', [0, y, 0])),
		...[-2, -1, 0, 1, 2].flatMap((k) => [part(box(0.128, 0.32, 0.018), k % 2 ? 'crumb' : 'crust', [k * 0.134, -0.02, 0.019]), part(box(0.0905, 0.0905, 0.018), k % 2 ? 'crumb' : 'crust', [k * 0.134, 0.14, 0.019], [0, 0, Math.PI / 4])]),
	]);
/** A bolt's head over its washer, facing up off the bench. */
export const bolt = (ink: 'iron' | 'gold'): BufferGeometry => whole([part(tube(0.026, 0.026, 0.004, 10), 'dark', [0, 0, 0.002], [Math.PI / 2, 0, 0]), part(tube(0.008, 0.008, 0.04, 6), ink, [0, 0, -0.01], [Math.PI / 2, 0, 0]), part(box(0.03, 0.03, 0.016), ink, [0, 0, 0.012])]);

/** How long each limb of the bow on the bench is, in metres, how far a part of it turns when it is right, in radians, how far down the bench its grip lies, and how thick it is there when it is right. */
export const BOW = { long: 0.4, most: 0.27, low: -0.12, thick: 0.03 };
/** Where the parts of the bow run as it is bent, from the tip of one limb to that of the other, on the bench. */
export function bent(bends: readonly number[]): [from: [number, number], to: [number, number]][] {
	const [l, r] = limbs(bends, BOW.long, BOW.most);
	const grip: [number, number] = [0, 0];
	const all = [...l.map((p, k): [[number, number], [number, number]] => [p, k ? l[k - 1] : grip]).reverse(), ...r.map((p, k): [[number, number], [number, number]] => [k ? r[k - 1] : grip, p])];
	return all.map(([a, b]) => [[a[0], a[1] + BOW.low], [b[0], b[1] + BOW.low]]);
}
/** Which part of the bow a place on the bench is on, or null if it is beside it. */
export function touched(bends: readonly number[], x: number, y: number, within = 0.05): number | null {
	const far = bent(bends).map(([[ax, ay], [bx, by]]) => {
		const [dx, dy] = [bx - ax, by - ay];
		const t = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)));
		return Math.hypot(ax + dx * t - x, ay + dy * t - y);
	});
	const least = Math.min(...far);
	return least < within ? far.indexOf(least) : null;
}
export const PIECES = JOINTS * 2;
