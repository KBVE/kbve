import { IcosahedronGeometry, type BufferGeometry } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { dice } from './dungeon';
import { ball, box, part, tube } from './gear';

const whole = (parts: BufferGeometry[]): BufferGeometry => mergeGeometries(parts)!;

/** The fire's bed in the smithy's forge: how far down from its rim its embers lie, and how far out from its middle, in metres. */
export const BED = { down: 0.15, r: 0.5 };
/** Embers over the coals, about the middle of the bed, or the same gone out. */
export function embers(out = false): BufferGeometry {
	const roll = dice(77);
	const any = () => roll(1000) / 1000;
	return whole(
		Array.from({ length: 120 }, (_, k) => {
			const [far, way, size] = [BED.r * Math.sqrt((k + any()) / 120), k * 2.4, 0.05 + 0.045 * any()];
			// Hottest in the middle, where the bellows blow.
			const ink = any() > 1.15 - 0.8 * (far / BED.r) || out ? 'dark' : any() < 0.4 - 0.5 * (far / BED.r) ? 'gold' : any() < 0.45 ? 'red' : 'vitality';
			return part(new IcosahedronGeometry(size * 0.6, 0), ink, [Math.cos(way) * far, 0.07 * (1 - far / BED.r) + 0.02 * any(), Math.sin(way) * far], [any() * 3, any() * 3, any() * 3], [1.2, 0.7, 0.9]);
		}),
	);
}

/** How far from the bed's middle metal is laid, toward whoever melts it, in metres: the flame's body stands behind it there. */
export const LAID = 0.36;
let tops: readonly { x: number; y: number; z: number }[] | null = null;
/** How high over the middle of the bed the coals reach within `r` of a place on it, in metres. */
export function coals(x: number, z: number, r: number): number {
	if (!tops) {
		const at = embers().getAttribute('position');
		tops = Array.from({ length: at.count }, (_, i) => ({ x: at.getX(i), y: at.getY(i), z: at.getZ(i) }));
	}
	return tops.reduce((most, t) => (Math.hypot(t.x - x, t.z - z) < r ? Math.max(most, t.y) : most), 0);
}

/** Tongs, from the hand on them at the origin to the jaws up +y, and how long they are, in metres. */
export const TONGS = 0.44;
export const tongs = (): BufferGeometry =>
	whole([-1, 1].flatMap((s) => [part(box(0.012, 0.36, 0.014), 'iron', [s * 0.012, 0.13, 0], [0, 0, s * 0.07]), part(box(0.014, 0.1, 0.018), 'iron', [s * 0.018, 0.36, 0], [0, 0, s * -0.12]), part(box(0.014, 0.05, 0.02), 'iron', [s * 0.012, 0.42, 0])]));

/** The bellows: how long they are, how wide, how high over the ground their nose is, and how far they stand open and shut, in metres and radians. They blow toward +x, their nose at the origin. */
export const BELLOWS = { long: 0.98, wide: 0.5, high: 0.86, open: 0.5, shut: 0.1, ribs: 3 };
const { long, wide, high } = BELLOWS;
const leaf = (ink: 'yew' | 'leather', thick: number, more = 1) => part(ball(0.5), ink, [-long / 2 - 0.04, 0, 0], [0, 0, 0], [long * more, thick, wide * more]);
/** What of them stays still: the lower board on its trestle, and the pipe down into the coals. */
export const stand = (): BufferGeometry =>
	whole([
		leaf('yew', 0.05),
		part(tube(0.03, 0.055, 0.62, 8), 'iron', [0.26, -0.09, 0], [0, 0, Math.PI / 2 + 0.36]),
		part(box(0.1, 0.12, 0.12), 'yew', [-0.05, 0, 0]),
		part(box(0.9, 0.05, 0.07), 'hide', [-0.5, -0.05, 0]),
		...[-0.16, -0.86].flatMap((x) => [part(box(0.07, 0.06, 0.52), 'hide', [x, -0.1, 0]), ...[-1, 1].map((s) => part(box(0.06, high - 0.1, 0.06), 'hide', [x, (0.1 - high) / 2 - 0.1, s * 0.21], [s * -0.08, 0, 0]))]),
	]);
/** The upper board, which goes about the nose, and the bar it is worked by. */
export const lid = (): BufferGeometry => whole([leaf('yew', 0.05), part(box(0.07, 0.05, 0.2), 'iron', [-0.12, 0.02, 0]), part(box(0.34, 0.045, 0.06), 'hide', [-long - 0.08, 0.02, 0]), part(tube(0.02, 0.02, 0.34, 6), 'yew', [-long - 0.22, 0.03, 0], [Math.PI / 2, 0, 0])]);
/** Where on that board a hand has the bar. */
export const BAR = { x: -long - 0.22, y: 0.03 };
/** A fold of the leather between the boards. */
export const rib = (): BufferGeometry => leaf('leather', 0.13, 0.93);
