import { TorusGeometry, type BufferGeometry } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { ball, box, part, tube, type Ink } from './gear';
import { EDGE } from './mending';
import type { Tool } from './systems/handwork';

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;

/** What metal is made good at, beside the leatherworker's things: where each stands, which way whoever works at it faces it from, how high what is worked on lies, and how wide that is, in metres. */
export interface Post {
	at: 'grindstone' | 'anvil';
	x: number;
	z: number;
	yaw: number;
	high: number;
	wide: number;
}
export const POSTS: readonly Post[] = [
	{ at: 'grindstone', x: -7, z: 86.4, yaw: Math.PI / 2, high: 1.0, wide: 0.6 },
	{ at: 'anvil', x: -7, z: 88.2, yaw: Math.PI / 2, high: 0.98, wide: 0.4 },
];

/** How large the stone is, in metres. */
export const STONE = { r: 0.3, thick: 0.09 };
/** The stone by itself, turning about x. */
export const stone = (): BufferGeometry =>
	whole([
		part(tube(STONE.r, STONE.r, STONE.thick, 18), 'chalk', [0, 0, 0], [0, 0, Math.PI / 2]),
		part(tube(STONE.r * 0.86, STONE.r * 0.86, STONE.thick + 0.004, 12), 'slate', [0, 0, 0], [0, 0, Math.PI / 2]),
		part(tube(0.016, 0.016, 0.36, 6), 'iron', [0, 0, 0], [0, 0, Math.PI / 2]),
		part(box(0.014, 0.14, 0.03), 'iron', [0.18, 0.06, 0]),
	]);
/** The trestle it turns in, with its trough and its treadle, the foot at the origin. */
export const trestle = (): BufferGeometry =>
	whole([
		...[-1, 1].flatMap((s) => [...[-1, 1].map((t) => part(box(0.06, 0.78, 0.07), 'yew', [s * 0.13, 0.36, t * 0.17], [t * -0.32, 0, 0])), part(box(0.06, 0.07, 0.3), 'yew', [s * 0.13, 0.68, 0]), part(box(0.05, 0.05, 0.5), 'yew', [s * 0.13, 0.2, 0])]),
		part(box(0.2, 0.1, 0.44), 'cork', [0, 0.44, 0]),
		part(box(0.17, 0.02, 0.4), 'dark', [0, 0.492, 0]),
		part(box(0.2, 0.025, 0.34), 'cork', [0, 0.07, 0.3], [0.16, 0, 0]),
	]);
/** One place of a blade's edge, about the origin of the blade. */
export const place = (k: number, wide: number, ink: Ink): BufferGeometry => whole([part(box(wide / EDGE - 0.002, 0.012, 0.022), ink, [((k + 0.5) / EDGE - 0.5) * wide, 0.006, 0.03]), part(box(wide / EDGE - 0.002, 0.006, 0.016), ink, [((k + 0.5) / EDGE - 0.5) * wide, 0.004, 0.047])]);
/** The rest of the blade, its grip to the right. */
export const spine = (wide: number): BufferGeometry => whole([part(box(wide, 0.014, 0.036), 'steel', [0, 0.008, 0]), part(box(0.02, 0.026, 0.13), 'gold', [wide / 2 + 0.01, 0.008, 0.01]), part(tube(0.015, 0.015, 0.13, 6), 'leather', [wide / 2 + 0.085, 0.008, 0.01], [0, 0, Math.PI / 2])]);

/** A stake in a block of oak, for a plate to be beaten over, its foot at the origin. */
export const stake = (): BufferGeometry => whole([part(tube(0.2, 0.23, 0.56, 9), 'yew', [0, 0.28, 0]), part(tube(0.19, 0.19, 0.006, 9), 'cork', [0, 0.562, 0]), part(tube(0.03, 0.05, 0.36, 6), 'iron', [0, 0.72, 0]), part(ball(0.1), 'steel', [0, 0.9, 0], [0, 0, 0], [1.2, 0.5, 1])]);
/** A plate that is beaten, a metre about the origin and bulging toward +z. */
export const plate = (ink: Ink): BufferGeometry => part(ball(0.5), ink, [0, 0, 0], [0, 0, 0], [1, 1, 0.12]);
/** A dent so deep: a ring about a dark hollow, wider the deeper it is. */
export const dent = (deep: number): BufferGeometry => {
	const r = 0.012 + deep * 0.011;
	return whole([part(new TorusGeometry(r, 0.0035, 4, 12), 'steel'), part(tube(r, r * 0.6, 0.004, 10), 'dark', [0, 0, 0], [Math.PI / 2, 0, 0]), ...(deep > 1 ? [part(tube(r * 0.55, r * 0.5, 0.005, 8), 'slate', [0, 0, 0.001], [Math.PI / 2, 0, 0])] : []), ...(deep > 2 ? [part(tube(r * 0.28, r * 0.28, 0.006, 6), 'dark', [0, 0, 0.002], [Math.PI / 2, 0, 0])] : [])]);
};

const handle = part(tube(0.012, 0.015, 0.24, 6), 'yew', [0, 0.06, 0]);
export const TOOLS: Record<'grip' | 'hammer', Tool> = {
	grip: { shape: part(tube(0.012, 0.012, 0.02, 5), 'leather'), tip: 0.02 },
	hammer: { shape: whole([handle, part(box(0.034, 0.036, 0.05), 'steel', [0, 0.19, 0]), part(tube(0.02, 0.02, 0.05, 8), 'steel', [0, 0.19, -0.04], [Math.PI / 2, 0, 0]), part(ball(0.021), 'iron', [0, 0.19, -0.066])]), tip: 0.2 },
};
