import { OctahedronGeometry, TorusGeometry, type BufferGeometry } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import type { Drill } from './drills';
import { ball, box, part, tube, type Ink } from './gear';
import type { Tool } from './systems/handwork';

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;

/** What stands in the training yard: which way it looks, how high its middle is, and how far before that what is aimed at lies, in metres. */
export interface Ground {
	at: Drill;
	x: number;
	z: number;
	yaw: number;
	high: number;
	before: number;
}
export const YARD: readonly Ground[] = [
	{ at: 'pell', x: -12.5, z: 81.5, yaw: Math.PI / 2, high: 1.2, before: 0.17 },
	{ at: 'wisp', x: -12.5, z: 84, yaw: Math.PI / 2, high: 1.45, before: 0.02 },
	{ at: 'bones', x: -12.5, z: 86.5, yaw: Math.PI / 2, high: 1.3, before: 0.05 },
];

/** A post wound in straw and rope, with arms, its foot at the origin. */
const pell = (): BufferGeometry =>
	whole([
		part(tube(0.09, 0.11, 1.9, 8), 'yew', [0, 0.95, 0]),
		part(tube(0.15, 0.17, 0.62, 9), 'crumb', [0, 1.24, 0]),
		part(tube(0.13, 0.15, 0.3, 9), 'crumb', [0, 0.86, 0]),
		...[0.72, 1.0, 1.24, 1.5].map((y) => part(new TorusGeometry(0.158, 0.012, 5, 12), 'leather', [0, y, 0], [Math.PI / 2, 0, 0])),
		part(tube(0.04, 0.045, 0.86, 6), 'yew', [0, 1.46, 0], [0, 0, Math.PI / 2]),
		...[-1, 1].map((s) => part(tube(0.062, 0.062, 0.2, 7), 'crumb', [s * 0.3, 1.46, 0], [0, 0, Math.PI / 2])),
		part(ball(0.13), 'linen', [0, 1.78, 0], [0, 0, 0], [1, 1.1, 1]),
		part(tube(0.12, 0.135, 0.09, 9), 'iron', [0, 1.88, 0]),
		...[0, 1, 2, 3].map((k) => part(box(0.07, 0.4, 0.07), 'hide', [Math.cos(k * 1.571) * 0.16, 0.16, Math.sin(k * 1.571) * 0.16], [Math.sin(k * 1.571) * -0.5, 0, Math.cos(k * 1.571) * 0.5])),
	]);
/** A ring of slate on a standing stone, for a wisp to be kept in. */
const ring = (): BufferGeometry =>
	whole([
		part(box(0.42, 0.9, 0.26), 'slate', [0, 0.42, -0.02], [0, 0.1, 0.03]),
		part(box(0.62, 0.16, 0.42), 'ash', [0, 0.06, 0], [0, -0.15, 0]),
		part(new TorusGeometry(0.56, 0.035, 6, 20), 'slate', [0, 1.45, 0]),
		...Array.from({ length: 8 }, (_, k) => part(box(0.05, 0.05, 0.085), 'cobalt', [Math.cos(k * 0.785 + 0.39) * 0.56, 1.45 + Math.sin(k * 0.785 + 0.39) * 0.56, 0], [0, 0, k * 0.785 + 0.39])),
	]);
/** A cairn with a skull on it and three candles. */
const cairn = (): BufferGeometry =>
	whole([
		...Array.from({ length: 13 }, (_, k) => {
			const [ring, a] = [k < 7 ? 0 : k < 11 ? 1 : 2, k * 2.4];
			return part(box(0.26 - ring * 0.04, 0.16, 0.2), k % 3 ? 'slate' : 'ash', [Math.cos(a) * (0.27 - ring * 0.1), 0.08 + ring * 0.15, Math.sin(a) * (0.2 - ring * 0.07)], [0.1 * Math.sin(k), a, 0.08 * Math.cos(k * 3)]);
		}),
		part(ball(0.095), 'linen', [0, 0.6, 0.02], [0, 0, 0], [0.9, 1, 1.05]),
		part(box(0.1, 0.06, 0.08), 'linen', [0, 0.52, 0.07]),
		...[-1, 1].map((s) => part(box(0.032, 0.032, 0.02), 'dark', [s * 0.036, 0.6, 0.108])),
		...[[-0.3, 0.17, 0.12], [0.31, 0.15, 0.08], [0.02, 0.44, -0.16]].flatMap(([x, y, z]) => [part(tube(0.022, 0.026, 0.12, 6), 'crumb', [x, y + 0.06, z]), part(box(0.004, 0.02, 0.004), 'dark', [x, y + 0.13, z])]),
	]);
export const STANDS: Record<Drill, () => BufferGeometry> = { pell, wisp: ring, bones: cairn };

/** Where a blow is called for: a disc of rope about a mark, flat to the player. */
export const mark = (ink: Ink): BufferGeometry => whole([part(new TorusGeometry(0.066, 0.013, 5, 14), ink), part(tube(0.026, 0.026, 0.008, 8), ink, [0, 0, 0], [Math.PI / 2, 0, 0])]);
export const wisp = (ink: Ink): BufferGeometry => whole([part(new OctahedronGeometry(0.04), ink), part(new OctahedronGeometry(0.022), 'diamond', [0, 0, 0.026])]);
/** How far out a light of the restless is at its nearest and its furthest, in metres, and which way each goes, in radians. */
export const OUT = { near: 0.12, far: 0.52 };
export const WAYS = [Math.PI / 2, Math.PI * 1.18, Math.PI * 1.82];

export const TOOLS: Record<'waster' | 'wand' | 'charm', Tool> = {
	waster: { shape: whole([part(box(0.05, 0.7, 0.02), 'crumb', [0, 0.45, 0]), part(box(0.17, 0.03, 0.035), 'yew', [0, 0.085, 0]), part(tube(0.015, 0.016, 0.17, 6), 'leather', [0, 0, 0]), part(ball(0.024), 'yew', [0, -0.09, 0])]), tip: 0.62 },
	wand: { shape: whole([part(tube(0.007, 0.012, 0.3, 6), 'yew', [0, 0.1, 0]), part(new OctahedronGeometry(0.018), 'crystal', [0, 0.26, 0])]), tip: 0.27 },
	charm: { shape: whole([part(tube(0.009, 0.013, 0.16, 6), 'linen', [0, 0.05, 0]), part(ball(0.02), 'linen', [-0.012, 0.135, 0]), part(ball(0.02), 'linen', [0.012, 0.135, 0])]), tip: 0.15 },
};
