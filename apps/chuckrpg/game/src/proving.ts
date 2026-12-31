import { TorusGeometry, type BufferGeometry } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { ball, box, part, tube, type Ink } from './gear';
import { along, reach, type Bone, type Proof } from './proofs';

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;
const half = Math.PI / 2;

/** What stands on the proving ground: which way it looks, how high its middle is, and how far before that what is aimed at lies, in metres. */
export interface Stand {
	at: Proof;
	x: number;
	z: number;
	yaw: number;
	high: number;
	before: number;
}
export const GROUNDS: readonly Stand[] = [
	{ at: 'quintain', x: -12.5, z: 22, yaw: Math.PI, high: 1.3, before: 0.4 },
	{ at: 'glyph', x: -10, z: 22, yaw: Math.PI, high: 1.4, before: 0.06 },
	{ at: 'ossuary', x: -7.5, z: 22, yaw: Math.PI, high: 1.35, before: 0.06 },
];

const quintain = (): BufferGeometry =>
	whole([
		part(tube(0.1, 0.13, 1.7, 8), 'yew', [0, 0.85, 0]),
		part(tube(0.19, 0.2, 0.3, 9), 'iron', [0, 1.3, 0]),
		part(box(0.4, 0.46, 0.05), 'hide', [0, 1.32, 0.2]),
		part(box(0.1, 0.3, 0.02), 'red', [0, 1.32, 0.23]),
		part(ball(0.12), 'linen', [0, 1.78, 0]),
		part(tube(0.05, 0.135, 0.14, 9), 'iron', [0, 1.88, 0]),
		...[0, 1, 2, 3].map((k) => part(box(0.08, 0.1, 0.8), 'hide', [Math.sin(k * half) * 0.3, 0.05, Math.cos(k * half) * 0.3], [0, k * half, 0])),
	]);
const slate = (): BufferGeometry =>
	whole([
		part(box(1.02, 1.0, 0.09), 'slate', [0, 1.4, 0]),
		...[-1, 1].flatMap((s) => [part(box(0.09, 2.05, 0.12), 'yew', [s * 0.55, 1, 0]), part(box(0.09, 0.09, 0.7), 'yew', [s * 0.55, 0.06, 0]), part(box(1.2, 0.08, 0.13), 'yew', [0, 1.4 + s * 0.54, 0])]),
		...[-0.4, 0, 0.4].map((x) => part(ball(0.03), 'cobalt', [x, 1.94, 0.07])),
	]);
const board = (): BufferGeometry =>
	whole([
		part(box(1.36, 1.2, 0.06), 'hide', [0, 1.35, 0]),
		part(box(0.56, 1.16, 0.02), 'cloth', [0, 1.35, 0.035]),
		...[-1, 1].flatMap((s) => [part(box(0.08, 2.0, 0.1), 'yew', [s * 0.72, 1, 0]), part(box(0.08, 0.08, 0.6), 'yew', [s * 0.72, 0.05, 0]), part(tube(0.025, 0.028, 0.12, 6), 'crumb', [s * 0.72, 2.06, 0])]),
		part(box(1.52, 0.06, 0.12), 'yew', [0, 1.98, 0]),
		part(box(1.52, 0.06, 0.12), 'yew', [0, 0.72, 0]),
	]);
export const STANDS: Record<Proof, () => BufferGeometry> = { quintain, glyph: slate, ossuary: board };

/** A mace of the quintain on its bar, its head at the origin and the bar back along -z. */
export const mace = (ink: Ink): BufferGeometry => whole([part(ball(0.085), ink), part(tube(0.022, 0.022, 0.5, 6), 'yew', [0, 0, -0.3], [half, 0, 0]), ...[0, 1, 2, 3].map((k) => part(box(0.03, 0.03, 0.03), ink, [Math.cos(k * half) * 0.09, Math.sin(k * half) * 0.09, 0], [0, 0, k * half + 0.78]))]);
/** How long each piece of a drawn line is, in metres. */
export const PIECE = 0.04;
/** How many corners of triangles a piece has: a box's. */
export const CORNERS = 36;
/** A line in pieces, in order, for as many of them to be shown as there are. */
export function line(g: readonly { x: number; y: number }[], ink: Ink, broad: number): BufferGeometry {
	const many = Math.floor(reach(g) / PIECE);
	return whole(Array.from({ length: many }, (_, k) => {
		const [a, b] = [along(g, k * PIECE), along(g, (k + 1) * PIECE)];
		return part(box(PIECE * 1.15, broad, 0.012), ink, [(a.x + b.x) / 2, (a.y + b.y) / 2, 0], [0, 0, Math.atan2(b.y - a.y, b.x - a.x)]);
	}));
}
const long = (r: number, l: number) => [part(tube(r * 0.75, r * 0.75, l, 6), 'linen'), ...[-1, 1].flatMap((s) => [-1, 1].map((e) => part(ball(r * 1.05), 'linen', [s * r * 0.7, (e * l) / 2, 0])))];
export const SHAPES: Record<Bone, () => BufferGeometry> = {
	skull: () => whole([part(ball(0.07), 'linen', [0, 0.015, 0], [0, 0, 0], [0.92, 1, 0.8]), part(box(0.07, 0.045, 0.06), 'linen', [0, -0.055, 0.012]), ...[-1, 1].map((s) => part(box(0.026, 0.026, 0.02), 'dark', [s * 0.028, 0.008, 0.056])), part(box(0.05, 0.006, 0.01), 'dark', [0, -0.05, 0.045])]),
	ribs: () => whole([part(box(0.02, 0.17, 0.02), 'linen', [0, 0, 0.035]), ...[0.07, 0.03, -0.01, -0.05].map((y, k) => part(new TorusGeometry(1, 0.14, 5, 12), 'linen', [0, y, 0], [half + 0.35, 0, 0], [0.058 + 0.007 * k, 0.045, 0.06]))]),
	arm: () => whole([...long(0.017, 0.13), part(box(0.05, 0.035, 0.014), 'linen', [0, -0.095, 0]), ...[-1, 0, 1].map((k) => part(box(0.01, 0.04, 0.01), 'linen', [k * 0.017, -0.125, 0]))]),
	spine: () => whole([-2, -1, 0, 1, 2].flatMap((k) => [part(box(0.04, 0.024, 0.03), 'linen', [0.004 * k * k, k * 0.032, 0]), part(box(0.075, 0.01, 0.016), 'linen', [0.004 * k * k, k * 0.032, 0])])),
	hips: () => whole([part(box(0.05, 0.05, 0.03), 'linen'), ...[-1, 1].flatMap((s) => [part(ball(0.05), 'linen', [s * 0.056, 0.012, 0], [0, 0, s * -0.5], [0.8, 1.1, 0.4]), part(box(0.025, 0.05, 0.02), 'linen', [s * 0.034, -0.046, 0], [0, 0, s * 0.4])])]),
	thigh: () => whole(long(0.024, 0.17)),
	foot: () => whole([part(box(0.045, 0.05, 0.03), 'linen', [-0.045, 0.012, 0]), part(box(0.09, 0.028, 0.03), 'linen', [0.01, -0.004, 0]), ...[-1, 0, 1].map((k) => part(box(0.042, 0.009, 0.02), 'linen', [0.07, k * 0.014 - 0.004, 0]))]),
};
/** Where a bone is called for. */
export const called = (): BufferGeometry => part(new TorusGeometry(0.075, 0.011, 5, 16), 'gold');
