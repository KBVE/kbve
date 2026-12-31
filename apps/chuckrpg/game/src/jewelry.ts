import { OctahedronGeometry, SphereGeometry, TorusGeometry, type BufferGeometry } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { ball, box, part, tube, type Ink } from './gear';
import type { Tool } from './systems/handwork';

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;

/** Where a jeweller's bench stands, beside the grindstone, and how high what is worked on lies on it, in metres. */
export const GEMS = { x: -7, z: 84.5, yaw: Math.PI / 2, high: 0.99 };

/** The bench, its foot at the origin: a pin of oak to work on, a tray of small things, and a lamp to see by. */
export const jewelBench = (): BufferGeometry =>
	whole([
		part(box(1, 0.05, 0.5), 'cork', [0, 0.88, -0.02]),
		part(box(0.92, 0.09, 0.03), 'hide', [0, 0.81, 0.2]),
		...[-1, 1].flatMap((s) => [-1, 1].map((t) => part(box(0.06, 0.86, 0.06), 'yew', [s * 0.44, 0.43, t * 0.19]))),
		part(box(0.3, 0.06, 0.26), 'yew', [0, 0.935, 0]),
		part(box(0.2, 0.016, 0.16), 'leather', [-0.36, 0.913, -0.04]),
		...(['gold', 'ruby', 'linen', 'emerald', 'gold'] as const).map((ink, k) => part(ball(0.008), ink, [-0.43 + 0.036 * k, 0.926, -0.07 + 0.05 * (k % 2)])),
		part(tube(0.045, 0.05, 0.012, 8), 'iron', [0.38, 0.911, -0.12]),
		part(tube(0.012, 0.012, 0.09, 6), 'crumb', [0.38, 0.96, -0.12]),
	]);

/** How large a band is that is worked, and how wide, in metres: larger than a finger wants it, to be seen. */
export const BAND = { r: 0.07, wide: 0.03 };
/** What a band turns on, across the bench. */
export const mandrel = (): BufferGeometry => whole([part(tube(0.054, 0.064, 0.3, 14), 'slate', [0, 0, 0], [0, 0, Math.PI / 2]), part(tube(0.012, 0.012, 0.44, 6), 'iron', [0, 0, 0], [0, 0, Math.PI / 2])]);
/** The band, turning about x. */
export const band = (ink: Ink): BufferGeometry => part(tube(BAND.r, BAND.r, BAND.wide, 28), ink, [0, 0, 0], [0, 0, Math.PI / 2]);
/** A spot on it that stands so high, about its own foot. */
export const spot = (high: number): BufferGeometry => whole(Array.from({ length: high }, (_, k) => part(box(BAND.wide * (0.95 - 0.2 * k), 0.007, 0.02 - 0.004 * k), k % 2 ? 'gold' : 'red', [0, 0.0035 + 0.007 * k, 0])));

/** How far the claws stand from the middle of a stone, in metres. */
export const CLAWS = 0.062;
/** What a stone is set in, flat about the origin. */
export const collet = (): BufferGeometry => whole([part(new TorusGeometry(CLAWS, 0.01, 6, 24), 'gold'), part(tube(CLAWS, CLAWS * 0.7, 0.008, 18), 'crust', [0, 0, -0.008], [Math.PI / 2, 0, 0])]);
/** One claw, its foot at the origin, to lean toward -x as it is closed. */
export const claw = (): BufferGeometry => whole([part(box(0.013, 0.015, 0.05), 'gold', [0, 0, 0.025]), part(ball(0.0095), 'gold', [-0.003, 0, 0.052])]);
/** The stone to be set in each. */
export const STONES: Record<string, BufferGeometry> = {
	'set-sapphire-ring': part(new OctahedronGeometry(0.047, 1), 'sapphire', [0, 0, 0], [0, 0, 0], [1, 1, 0.62]),
	'set-bone-ring': whole([part(new SphereGeometry(0.044, 10, 7), 'linen', [0, 0.006, 0]), part(box(0.05, 0.03, 0.05), 'linen', [0, -0.032, 0]), ...[-1, 1].map((x) => part(ball(0.012), 'dark', [x * 0.017, 0.004, 0.036])), ...[-1, 0, 1].map((x) => part(box(0.003, 0.016, 0.003), 'dark', [x * 0.012, -0.038, 0.025]))]),
	'set-amber-pendant': whole([part(new SphereGeometry(0.047, 10, 7), 'crust', [0, 0, 0], [0, 0, 0], [0.92, 1.05, 0.55]), part(box(0.02, 0.006, 0.004), 'dark', [0, 0, 0.026], [0, 0, 0.6]), part(box(0.005, 0.024, 0.003), 'crumb', [0, 0, 0.0265], [0, 0, 0.6])]),
};

/** The strands of a cord, and how far apart they hang, in metres. */
export const STRANDS: readonly Ink[] = ['red', 'crumb', 'cobalt'];
export const APART = 0.055;
/** One strand hanging loose, from the origin toward -y. */
export const strand = (ink: Ink): BufferGeometry => part(tube(0.0075, 0.0065, 0.13, 6), ink, [0, -0.065, 0]);
/** One turn of what is plaited, of the strand that lies over it. */
export const turned = (ink: Ink, left: boolean): BufferGeometry => part(box(0.036, 0.012, 0.012), ink, [0, 0, 0], [0, 0, left ? -0.6 : 0.6]);
export const tooth = (): BufferGeometry => whole([part(tube(0.009, 0.0015, 0.045, 6), 'linen', [0.03, 0, 0], [0, 0, Math.PI / 2]), part(tube(0.0095, 0.0095, 0.008, 6), 'leather', [0.007, 0, 0], [0, 0, Math.PI / 2])]);
/** Which strand is wanted next, a bead to be read above the work. */
export const bead = (ink: Ink): BufferGeometry => part(ball(0.0105), ink);

const handle = part(tube(0.01, 0.013, 0.13, 6), 'yew', [0, 0.02, 0]);
export const TOOLS: Record<'mallet' | 'pusher' | 'fingers', Tool> = {
	mallet: { shape: whole([handle, part(tube(0.006, 0.006, 0.05, 5), 'iron', [0, 0.1, 0]), part(tube(0.016, 0.016, 0.06, 8), 'steel', [0, 0.13, 0], [Math.PI / 2, 0, 0])]), tip: 0.145 },
	pusher: { shape: whole([part(ball(0.024), 'yew', [0, -0.01, 0]), part(tube(0.006, 0.009, 0.06, 6), 'yew', [0, 0.03, 0]), part(tube(0.0035, 0.005, 0.07, 6), 'steel', [0, 0.09, 0])]), tip: 0.125 },
	fingers: { shape: part(tube(0.004, 0.006, 0.09, 5), 'horn', [0, 0.05, 0]), tip: 0.095 },
};
