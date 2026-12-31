import { BoxGeometry, CylinderGeometry, DataTexture, Euler, LatheGeometry, Matrix4, PlaneGeometry, Quaternion, RGBAFormat, SphereGeometry, TorusGeometry, Vector2, Vector3, type BufferGeometry } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { apple } from './apples';
import { LONG, SNAPS, arrow, bow, snapped } from './bow';
import { dice } from './dungeon';
import { folded } from './kite';
import type { Ref } from './pack';
import { lobster } from './lobster';
import { FRAME, painting, scaled } from './painting';
import { SHIELDS, shield, type ShieldRef } from './shield';
import { bare, lain as staff } from './staff';
import { STAVES, type StaffRef } from './staves';
import { sword } from './sword';
import { torch } from './joinery';

/** What things are made of: a colour each, and how unevenly it is coloured. */
const INKS = {
	leather: [128, 82, 46, 0.3],
	hide: [66, 42, 26, 0.3],
	dark: [22, 16, 12, 0.2],
	iron: [122, 126, 134, 0.25],
	steel: [78, 82, 90, 0.2],
	mail: [124, 130, 140, 0.2],
	cloth: [58, 84, 50, 0.3],
	linen: [206, 194, 166, 0.16],
	red: [164, 34, 28, 0.15],
	crust: [168, 108, 56, 0.35],
	crumb: [222, 178, 116, 0.2],
	gold: [232, 176, 48, 0.15],
	cork: [130, 98, 64, 0.2],
	glass: [150, 170, 162, 0.1],
	potion: [196, 34, 50, 0.15],
	vitality: [232, 110, 46, 0.15],
	yew: [122, 70, 36, 0.35],
	horn: [58, 42, 32, 0.25],
	malachite: [62, 138, 92, 0.4],
	rust: [146, 72, 40, 0.35],
	emerald: [40, 170, 96, 0.2],
	sapphire: [44, 76, 190, 0.2],
	fur: [112, 102, 88, 0.5],
	chalk: [134, 126, 114, 0.5],
	// Mining, enchanting and engineering.
	cobalt: [30, 58, 156, 0.35],
	azure: [92, 154, 255, 0.15],
	adamant: [40, 26, 56, 0.35],
	violet: [138, 52, 204, 0.2],
	crystal: [150, 204, 226, 0.25],
	ruby: [190, 26, 46, 0.2],
	diamond: [226, 238, 244, 0.1],
	moss: [78, 108, 44, 0.5],
	slate: [92, 94, 92, 0.3],
	ash: [136, 132, 128, 0.35],
} as const;
export type Ink = keyof typeof INKS;
const NAMES = Object.keys(INKS) as Ink[];
/** How many colours the sheet has side by side, and which of them one is. */
export const INKED = NAMES.length;
export const inkAt = (ink: Ink): number => NAMES.indexOf(ink);
/** A colour's side on the sheet, in texels. */
const SIDE = 32;

/** One small sheet with every colour on it, so that all gear is drawn with one material. */
export function inks(): DataTexture {
	const wide = SIDE * NAMES.length;
	const data = new Uint8Array(wide * SIDE * 4);
	const roll = dice(3);
	NAMES.forEach((name, n) => {
		const [r, g, b, rough] = INKS[name];
		for (let i = 0; i < SIDE * SIDE; i++) {
			const [x, y] = [i % SIDE, Math.floor(i / SIDE)];
			// Rings, in rows that are half a ring apart.
			const dark = name === 'mail' && (y % 2 ? x % 2 : (x + 1) % 2) ? 0.5 : 1;
			const k = dark * (1 + (roll(100) / 100 - 0.5) * rough);
			data.set([...[r, g, b].map((v) => Math.min(255, v * k)), 255], (y * wide + n * SIDE + x) * 4);
		}
	});
	return new DataTexture(data, wide, SIDE, RGBAFormat);
}

type Three = [number, number, number];

/** Where on the sheet a point of a colour is, 0 to 1 over it each way. */
export const inked = (ink: Ink, u: number, v: number): [number, number] => [(NAMES.indexOf(ink) + 0.06 + 0.88 * Math.min(1, Math.max(0, u))) / NAMES.length, 0.06 + 0.88 * v];

/** Colours a shape and puts it in its place, each face flat. */
export function part(shape: BufferGeometry, ink: Ink, at: Three = [0, 0, 0], turn: Three = [0, 0, 0], size: Three = [1, 1, 1]): BufferGeometry {
	const g = shape.index ? shape.toNonIndexed() : shape;
	const uv = g.getAttribute('uv');
	for (let i = 0; i < uv.count; i++) uv.setXY(i, ...inked(ink, uv.getX(i), uv.getY(i)));
	g.applyMatrix4(new Matrix4().compose(new Vector3(...at), new Quaternion().setFromEuler(new Euler(...turn)), new Vector3(...size)));
	g.computeVertexNormals();
	return g;
}

export const box = (w: number, h: number, d: number) => new BoxGeometry(w, h, d);
export const tube = (top: number, foot: number, h: number, sides = 8) => new CylinderGeometry(top, foot, h, sides);
export const ball = (r: number) => new SphereGeometry(r, 8, 5);
/** The same on the left and on the right. */
const pair = (make: (side: number) => BufferGeometry[]) => [-1, 1].flatMap(make);

const boots = (body: Ink = 'leather', trim: Ink = 'hide') =>
	pair((s) => [
		part(tube(0.058, 0.046, 0.17), body, [s * 0.075, 0.06, -0.035]),
		part(tube(0.064, 0.064, 0.035), trim, [s * 0.075, 0.14, -0.035]),
		part(tube(0.04, 0.04, 0.006), 'dark', [s * 0.075, 0.158, -0.035]),
		part(box(0.085, 0.065, 0.13), body, [s * 0.075, -0.05, 0.02]),
		part(ball(0.043), body, [s * 0.075, -0.052, 0.085], [0, 0, 0], [1, 0.75, 1.3]),
		part(box(0.095, 0.02, 0.22), trim, [s * 0.075, -0.09, 0.03]),
		part(box(0.1, 0.018, 0.1), trim, [s * 0.075, -0.005, -0.03]),
	]);

const vest = (body: Ink, trim: Ink, sleeves: boolean) => [
	part(tube(0.15, 0.125, 0.2, 10), body, [0, 0.04, 0], [0, 0, 0], [1, 1, 0.62]),
	part(tube(0.125, 0.155, 0.14, 10), body, [0, -0.13, 0], [0, 0, 0], [1, 1, 0.66]),
	part(tube(0.131, 0.131, 0.034, 10), trim, [0, -0.06, 0], [0, 0, 0], [1, 1, 0.66]),
	part(box(0.04, 0.045, 0.02), 'iron', [0, -0.06, 0.088]),
	part(tube(0.085, 0.085, 0.006), 'dark', [0, 0.143, 0], [0, 0, 0], [1, 1, 0.6]),
	part(box(0.016, 0.17, 0.012), trim, [0, 0.045, 0.089]),
	...pair((s) => [part(box(0.07, 0.035, 0.15), trim, [s * 0.115, 0.145, 0], [0, 0, s * -0.3]), ...(sleeves ? [part(tube(0.052, 0.062, 0.14), body, [s * 0.19, 0.075, 0], [0, 0, s * 0.6])] : [])]),
];

const gloves = (body: Ink, trim: Ink, plated: boolean) =>
	pair((s) => [
		part(tube(0.04, plated ? 0.068 : 0.052, 0.1), body, [s * 0.085, -0.07, 0], [0, 0, 0], [1, 1, 0.75]),
		part(tube(plated ? 0.071 : 0.056, plated ? 0.071 : 0.056, 0.02), trim, [s * 0.085, -0.12, 0], [0, 0, 0], [1, 1, 0.75]),
		part(box(0.085, 0.085, 0.042), body, [s * 0.085, 0.015, 0]),
		...[-1.5, -0.5, 0.5, 1.5].map((i) => part(box(0.018, 0.07 - Math.abs(i - 0.5) * 0.01, 0.026), body, [s * 0.085 + i * 0.0215, 0.09, 0.006], [0.25, 0, 0])),
		part(box(0.022, 0.06, 0.028), body, [s * 0.034, 0.03, 0.008], [0, 0, s * 0.5]),
		...(plated ? [part(box(0.09, 0.028, 0.05), trim, [s * 0.085, 0.05, 0.004]), part(box(0.07, 0.05, 0.05), trim, [s * 0.085, 0.005, 0.004])] : []),
	]);

const hood = (body: Ink = 'cloth', trim: Ink = 'hide') => [
	part(new SphereGeometry(0.12, 10, 6, Math.PI * 0.8, Math.PI * 1.4), body, [0, 0.03, 0], [0, 0, 0], [0.9, 1.1, 1.05]),
	part(ball(0.105), 'dark', [0, 0.02, -0.006], [0, 0, 0], [0.9, 1.1, 1]),
	part(new CylinderGeometry(0.01, 0.075, 0.11, 7), body, [0, 0.12, -0.065], [-0.9, 0, 0]),
	part(tube(0.085, 0.165, 0.09, 10), body, [0, -0.115, 0]),
	part(tube(0.168, 0.168, 0.014, 10), trim, [0, -0.16, 0]),
	part(box(0.03, 0.035, 0.02), 'gold', [0, -0.09, 0.11], [-0.7, 0, 0]),
];

/** Plate for the body, the thighs and shins, and the head, each in a metal. */
const cuirass = (ink: Ink) => [
	part(tube(0.15, 0.12, 0.22, 10), ink, [0, 0.03, 0], [0, 0, 0], [1, 1, 0.62]),
	part(tube(0.12, 0.145, 0.08, 10), ink, [0, -0.12, 0], [0, 0, 0], [1, 1, 0.66]),
	part(tube(0.124, 0.124, 0.02, 10), 'hide', [0, -0.08, 0], [0, 0, 0], [1, 1, 0.66]),
	part(tube(0.085, 0.085, 0.006), 'dark', [0, 0.143, 0], [0, 0, 0], [1, 1, 0.6]),
	...pair((s) => [part(ball(0.06), ink, [s * 0.15, 0.11, 0], [0, 0, s * -0.4], [1.2, 0.7, 1])]),
];
const greaves = (ink: Ink) => [
	part(box(0.24, 0.025, 0.1), 'hide', [0, 0.13, 0]),
	...pair((s) => [part(tube(0.065, 0.055, 0.14), ink, [s * 0.065, 0.05, 0]), part(tube(0.05, 0.042, 0.14), ink, [s * 0.065, -0.075, 0]), part(ball(0.042), ink, [s * 0.065, -0.01, 0.015], [0, 0, 0], [1, 0.9, 1.2])]),
];
const barbute = (ink: Ink) => [
	part(new SphereGeometry(0.11, 10, 5, 0, Math.PI * 2, 0, Math.PI / 2), ink, [0, 0.02, 0]),
	part(tube(0.11, 0.115, 0.12, 10), ink, [0, -0.04, 0]),
	part(box(0.022, 0.09, 0.01), 'dark', [0, -0.045, 0.112]),
	part(box(0.08, 0.02, 0.01), 'dark', [0, -0.005, 0.112]),
];
/** Cloth for the legs, the whole body and the back, in a dye. */
const trousers = (ink: Ink) => [part(tube(0.12, 0.12, 0.04, 10), ink, [0, 0.12, 0], [0, 0, 0], [1, 1, 0.6]), ...pair((s) => [part(tube(0.06, 0.045, 0.28), ink, [s * 0.06, -0.005, 0])])];
const dress = (ink: Ink) => [
	part(tube(0.1, 0.09, 0.12, 10), ink, [0, 0.08, 0], [0, 0, 0], [1, 1, 0.65]),
	part(tube(0.09, 0.18, 0.18, 10), ink, [0, -0.06, 0], [0, 0, 0], [1, 1, 0.7]),
	part(tube(0.094, 0.094, 0.016, 10), 'hide', [0, 0.025, 0], [0, 0, 0], [1, 1, 0.68]),
	...pair((s) => [part(tube(0.035, 0.045, 0.11), ink, [s * 0.12, 0.09, 0], [0, 0, s * 0.6]), part(tube(0.03, 0.03, 0.05), 'linen', [s * 0.165, 0.04, 0], [0, 0, s * 0.6])]),
];
const cloak = (ink: Ink, hooded: boolean, sign?: Ink) => [
	part(box(0.36, 0.04, 0.3), ink, [0, -0.02, 0]),
	part(box(0.3, 0.035, 0.24), ink, [0.02, 0.015, 0.01], [0, 0.15, 0]),
	part(box(0.03, 0.02, 0.03), 'gold', [0, 0.04, 0.1]),
	...(hooded ? [part(ball(0.08), ink, [0, 0.05, -0.08], [0, 0, 0], [1, 0.6, 1])] : []),
	...(sign ? [part(box(0.06, 0.01, 0.1), sign, [0.02, 0.035, 0])] : []),
];
const bycocket = () => [
	part(tube(0.07, 0.085, 0.07, 8), 'cloth', [0, 0.03, 0]),
	part(tube(0.13, 0.13, 0.02, 10), 'cloth', [0, -0.01, 0], [0, 0, 0], [1, 1, 0.8]),
	part(new CylinderGeometry(0.001, 0.04, 0.08, 4), 'cloth', [0, 0, 0.13], [Math.PI / 2, 0, 0]),
	part(box(0.01, 0.1, 0.02), 'red', [0.06, 0.04, -0.04], [0, 0, -0.4]),
];
const shoes = () => pair((s) => [part(box(0.08, 0.05, 0.2), 'leather', [s * 0.06, 0, 0.02]), part(box(0.09, 0.015, 0.22), 'hide', [s * 0.06, -0.03, 0.02]), part(box(0.07, 0.03, 0.02), 'hide', [s * 0.06, 0.03, -0.07])]);

const bottle = (drink: Ink) => {
	const turned = (points: number[][]) => new LatheGeometry(points.map(([x, y]) => new Vector2(x, y)), 8);
	return [part(turned([[0, -0.1], [0.06, -0.1], [0.078, -0.04], [0.062, 0.025], [0.024, 0.055]]), drink), part(turned([[0.024, 0.055], [0.022, 0.095], [0.032, 0.1], [0.032, 0.112], [0, 0.112]]), 'glass'), part(tube(0.02, 0.017, 0.035, 6), 'cork', [0, 0.12, 0])];
};

const blade = () => {
	const g = sword().rotateZ(Math.PI / 2);
	g.computeBoundingBox();
	return g.translate(-(g.boundingBox!.min.x + g.boundingBox!.max.x) / 2, 0, 0);
};

/** How long a pick's haft is, where its head sits on it, and how far up it the hand holds it, in metres. Its point is toward -z. */
export const PICK = { long: 0.7, head: 0.64, held: 0.2 };

/** A pick, its haft up +y from its foot at the origin. */
export function pickaxe(metal: Ink): BufferGeometry {
	const { long, head } = PICK;
	return whole([
		part(tube(0.017, 0.02, long, 6), 'yew', [0, long / 2, 0]),
		part(tube(0.022, 0.022, 0.12, 6), 'hide', [0, 0.1, 0]),
		part(box(0.044, 0.06, 0.07), metal, [0, head, 0]),
		part(new CylinderGeometry(0.004, 0.024, 0.2, 4), metal, [0, head + 0.015, -0.13], [-Math.PI / 2 - 0.25, 0, 0]),
		part(new CylinderGeometry(0.012, 0.022, 0.13, 4), metal, [0, head + 0.005, 0.095], [Math.PI / 2 + 0.2, 0, 0]),
	]);
}

/** A smith's hammer, as long as this and held this far up. */
export const HAMMER = { long: 0.4, head: 0.36, held: 0.08 };
export function hammer(): BufferGeometry {
	const { long, head } = HAMMER;
	return whole([part(tube(0.014, 0.017, long, 6), 'yew', [0, long / 2, 0]), part(box(0.045, 0.05, 0.11), 'steel', [0, head, 0]), part(box(0.052, 0.056, 0.03), 'iron', [0, head, -0.055])]);
}

/** A pick on its side on the floor. */
function laidPick(metal: Ink): BufferGeometry {
	const g = pickaxe(metal).translate(0, -PICK.long / 2, 0).rotateZ(Math.PI / 2);
	g.computeBoundingBox();
	return g.translate(0, -(g.boundingBox!.min.y + g.boundingBox!.max.y) / 2, 0);
}

/** A lump of rock, `ink`, flecked with `fleck`. */
const lump = (ink: Ink, fleck: Ink | null, size = 1) =>
	whole([
		part(new SphereGeometry(0.07 * size, 5, 4), ink, [0, 0, 0], [0.3, 0.7, 0.1], [1.25, 0.8, 1]),
		...(fleck ? [part(box(0.03, 0.02, 0.03), fleck, [0.03 * size, 0.04 * size, 0.02 * size], [0.4, 0.3, 0]), part(box(0.025, 0.02, 0.025), fleck, [-0.04 * size, 0.03 * size, -0.02 * size], [0, 0.8, 0.3])] : []),
	]);
/** A cast bar, narrower at its top. */
const ingot = (ink: Ink) => whole([part(new CylinderGeometry(0.045, 0.062, 0.05, 4), ink, [0, 0, 0], [0, Math.PI / 4, 0], [1.9, 1, 1])]);
/** Two bolts with their nuts on, crossed. */
const fastened = (ink: Ink, square: boolean) =>
	whole([-1, 1].flatMap((s) => [part(tube(0.011, 0.011, 0.15, 6), ink, [0, s * 0.012, s * 0.02], [0, s * 0.5, Math.PI / 2]), part(square ? box(0.024, 0.044, 0.044) : ball(0.024), ink, [-0.075 * Math.cos(0.5), s * 0.012, s * 0.02 + s * 0.075 * Math.sin(0.5)], [0, s * 0.5, 0]), part(tube(0.022, 0.022, 0.018, 6), 'dark', [0.045 * Math.cos(0.5), s * 0.012, s * 0.02 - s * 0.045 * Math.sin(0.5)], [0, s * 0.5, Math.PI / 2])]));
/** A cut stone. */
const gem = (ink: Ink) => whole([part(new CylinderGeometry(0.02, 0.035, 0.025, 6), ink, [0, 0.0125, 0]), part(new CylinderGeometry(0.035, 0.001, 0.035, 6), ink, [0, -0.0175, 0])]);

/** Crystals out of a lump of their rock. */
const spires = (rock: Ink, ink: Ink, bright: Ink) => whole([part(new SphereGeometry(0.05, 5, 4), rock, [0, -0.02, 0], [0.3, 0.7, 0.1], [1.35, 0.7, 1.1]), ...([[0, 0.05, 0, 0, 1.2, ink], [0.04, 0.03, 0.01, -0.6, 0.9, bright], [-0.04, 0.03, 0.015, 0.7, 0.85, ink], [0.01, 0.03, -0.04, 0.2, 0.7, bright]] as const).map(([x, y, z, lean, size, of]) => part(new CylinderGeometry(0.002, 0.016, 0.1, 5), of, [x, y, z], [z * 9, 0, lean], [size, size, size]))]);
/** A square of pressed ash with its chip, and a thin tome with a plate in its cover, leaning back to be seen from above. */
const pressed = (stone: Ink) => whole([part(box(0.13, 0.014, 0.13), 'ash'), part(box(0.1, 0.004, 0.1), 'dark', [0, 0.008, 0]), part(box(0.084, 0.005, 0.084), 'ash', [0, 0.009, 0]), part(new CylinderGeometry(0.008, 0.02, 0.014, 4), stone, [0, 0.016, 0])]).rotateX(0.7);
const tome = (boards: Ink, plate: Ink, cut: Ink) => whole([part(box(0.13, 0.03, 0.17), boards), part(box(0.122, 0.022, 0.168), 'linen', [0.006, 0, 0.002]), part(tube(0.045, 0.045, 0.012, 8), plate, [0, 0.018, 0]), part(tube(0.026, 0.026, 0.004, 8), cut, [0, 0.025, 0]), part(tube(0.018, 0.018, 0.005, 8), plate, [0, 0.0255, 0])]).rotateX(0.7);

/** A felling axe: how long its haft is, where its head sits on it, how far up it is held and how far its edge is before the haft, in metres. Its edge is toward -z. */
export const AXE = { long: 0.82, head: 0.76, held: 0.24, edge: 0.13 };
export function axe(): BufferGeometry {
	const { long, head, edge } = AXE;
	// A wedge: thick at the haft, wide and thin at its edge.
	const bit = new CylinderGeometry(0.006, 0.026, edge - 0.02, 4, 1).rotateY(Math.PI / 4);
	const at = bit.getAttribute('position');
	for (let i = 0; i < at.count; i++) if (at.getY(i) > 0) at.setZ(i, at.getZ(i) * 13);
		else at.setZ(i, at.getZ(i) * 1.9);
	return whole([
		part(tube(0.015, 0.019, long, 6), 'yew', [0, long / 2, 0], [0, 0, 0], [1, 1, 1.35]),
		part(tube(0.021, 0.023, 0.05, 6), 'yew', [0, 0.02, 0], [0, 0, 0], [1, 1, 1.35]),
		part(box(0.046, 0.075, 0.062), 'steel', [0, head, 0.004]),
		part(bit.rotateX(-Math.PI / 2), 'iron', [0, head, -edge / 2 - 0.012]),
		part(box(0.008, 0.088, 0.012), 'linen', [0, head, -edge]),
	]);
}

/** A fishing rod: how long it is, how far up it is held, and how far back its cork goes, in metres. Its tip is up +y. */
export const ROD = { long: 1.9, held: 0.2, thick: 0.011 };
export function rod(): BufferGeometry {
	const { long, thick } = ROD;
	const joint = (from: number, to: number, a: number, b: number) => part(tube(b, a, to - from, 5), 'yew', [0, (from + to) / 2, 0]);
	return whole([
		joint(0, 0.7, thick, thick * 0.8),
		joint(0.7, 1.35, thick * 0.8, thick * 0.5),
		joint(1.35, long, thick * 0.5, thick * 0.22),
		part(tube(0.016, 0.017, 0.3, 7), 'cork', [0, 0.17, 0]),
		...[0.36, 0.7, 1.35].map((y) => part(tube(0.0125 - y * 0.004, 0.0135 - y * 0.004, 0.02, 6), 'crust', [0, y, 0])),
		part(tube(0.028, 0.028, 0.03, 8), 'crust', [0, 0.38, -0.034], [0, 0, Math.PI / 2]),
		part(box(0.006, 0.006, 0.05), 'steel', [0.026, 0.38, -0.05]),
	]);
}

/** The fish there are: how long each is, in metres, and the colours of its back, its belly and what marks its side. Its head is toward +x. */
export const FISH = { salmon: { long: 0.5, back: 'steel', belly: 'linen', marks: 'red' }, 'raw-trout': { long: 0.36, back: 'hide', belly: 'crumb', marks: 'rust' }, perch: { long: 0.26, back: 'moss', belly: 'gold', marks: 'dark' }, 'old-mossback': { long: 0.95, back: 'moss', belly: 'chalk', marks: 'hide' } } as const;
export function fish(ref: keyof typeof FISH): BufferGeometry {
	const { long, back, belly, marks } = FISH[ref];
	const [half, deep] = [long / 2, long * 0.115];
	const body = (ink: Ink, y: number, thick: number, high: number) => part(new SphereGeometry(1, 8, 7).rotateZ(Math.PI / 2), ink, [0, y, 0], [0, 0, 0], [half * 0.82, high, thick]);
	const fin = (ink: Ink, x: number, y: number, wide: number, high: number) => part(new CylinderGeometry(0.5, 0.5, 0.004, 3).rotateX(Math.PI / 2), ink, [x, y, 0], [0, 0, 0.45], [wide, high, 1]);
	return whole([
		body(back, 0, deep * 0.5, deep),
		body(belly, -deep * 0.2, deep * 0.52, deep * 0.84),
		part(new CylinderGeometry(0.002, deep * 0.45, long * 0.22, 5), back, [-half * 0.78, 0, 0], [0, 0, Math.PI / 2], [1, 1, 0.5]),
		...[-1, 1].map((s) => part(box(0.005, long * 0.12, long * 0.05), back, [-half * 0.99, s * long * 0.05, 0], [0, 0, s * 0.6])),
		fin(back, -0.02, deep * 1.05, long * 0.1, long * 0.08),
		fin(belly, -half * 0.35, -deep, long * 0.07, long * 0.06),
		...[-1, 1].flatMap((s) => [
			part(box(0.008, 0.008, 0.004), 'dark', [half * 0.62, deep * 0.22, s * deep * 0.36]),
			...[-0.4, -0.12, 0.16].map((x, i) => part(box(long * 0.026, long * 0.014, 0.004), marks, [half * x, deep * (0.12 + (i % 2) * 0.2), s * deep * 0.49])),
		]),
	]);
}

/** How large a torch that lies about is next to one on a wall, and how far over its middle its flame would be, in metres. */
export const MADE = { size: 0.78, flame: 0.2145 };

/** A painting off its wall, leaning back to be seen from above. */
export const leant = (which: number) => painting(which).translate(0, -(FRAME.h * scaled(which)) / 2, 0).scale(0.6, 0.6, 0.6).rotateX(-1);

/** Foraging and farming: a stem laid on its side, and what is on the end of it. */
const picked = (head: BufferGeometry[]): BufferGeometry =>
	whole([part(tube(0.005, 0.006, 0.2, 5), 'cloth', [-0.06, 0, 0], [0, 0, Math.PI / 2]), part(box(0.07, 0.004, 0.028), 'cloth', [-0.08, 0.004, 0.03], [0, 0.6, 0.1]), part(box(0.07, 0.004, 0.028), 'cloth', [-0.04, 0.004, -0.03], [0, -0.6, 0.1]), ...head]);
/** Petals about the end of that stem, facing up and away along it. */
const petals = (ink: Ink, heart: Ink, many: number, long: number, wide: number) => picked([
	...Array.from({ length: many }, (_, k) => part(box(long, 0.005, wide), ink, [0.05 + Math.cos((k / many) * 6.283) * long * 0.55, 0.006, -Math.sin((k / many) * 6.283) * long * 0.55], [0, (k / many) * 6.283, 0.14])),
	part(ball(0.4 * long), heart, [0.05, 0.008, 0], [0, 0, 0], [1, 0.6, 1]),
]);
const shroom = (cap: Ink, stalk: Ink, r: number, thick: number, spots = false) =>
	whole([part(tube(thick * 0.75, thick, r * 1.5, 7), stalk, [0, -r * 0.55, 0]), part(new SphereGeometry(r, 9, 4, 0, Math.PI * 2, 0, Math.PI / 2), cap, [0, 0.1 * r, 0], [0, 0, 0], [1, 0.8, 1]), part(tube(r, r * 0.6, 0.008, 9), 'crumb', [0, 0.1 * r, 0]), ...(spots ? Array.from({ length: 7 }, (_, k) => part(box(0.012, 0.006, 0.012), 'linen', [Math.cos(k * 2.4) * r * (0.2 + k * 0.08), r * (0.88 - (k * k) / 110), Math.sin(k * 2.4) * r * (0.2 + k * 0.08)])) : [])]).translate(0, r * 0.2, 0);
const heap = (ink: Ink, light: Ink, r: number) => whole(Array.from({ length: 11 }, (_, k) => part(new SphereGeometry(r, 5, 3), k % 3 ? ink : light, [Math.cos(k * 2.4) * r * 0.75 * Math.sqrt(k), (k < 4 ? r * 0.9 : 0), Math.sin(k * 2.4) * r * 0.75 * Math.sqrt(k)], [k, k, 0], [1.5, 0.8, 0.8])));

/** A cut of meat, a chop on its bone, and a fish on its side. */
const steak = (ink: Ink) => whole([part(ball(0.08), 'linen', [0, 0, 0], [0, 0, 0], [1.3, 0.3, 0.98]), part(ball(0.08), ink, [0, 0.004, 0], [0, 0, 0], [1.2, 0.32, 0.88])]);
const chop = (ink: Ink) => whole([part(ball(0.07), ink, [-0.02, 0, 0], [0, 0, 0], [1.2, 0.5, 0.95]), part(tube(0.012, 0.014, 0.12, 5), 'linen', [0.1, 0, 0.02], [0, 0.2, Math.PI / 2])]);
const haunch = (ink: Ink) => whole([part(ball(0.08), ink, [-0.03, 0, 0], [0, 0, 0], [1.3, 0.85, 0.9]), part(tube(0.014, 0.014, 0.1, 5), 'linen', [0.11, 0, 0], [0, 0, Math.PI / 2]), part(ball(0.022), 'linen', [0.165, 0, 0])]);
const fillet = (ink: Ink) => whole([part(ball(0.04), ink, [0, 0, 0], [0, 0, 0], [3, 0.7, 1.1]), part(new CylinderGeometry(0.001, 0.035, 0.05, 4), ink, [-0.13, 0, 0], [0, 0, -Math.PI / 2], [1, 1, 0.3]), ...[-0.04, 0, 0.04].map((x) => part(box(0.008, 0.006, 0.06), 'hide', [x, 0.026, 0], [0, 0.4, 0]))]);

/** Every item as it lies on the floor, its middle at the origin. Swords are of the player's own sword's shape, and have its picture, and the torch is the one on the walls, with the page's. */
export const GEAR: Record<Ref, () => BufferGeometry> = {
	'wall-torch': () => torch().translate(0, MADE.flame / MADE.size, 0).scale(MADE.size, MADE.size, MADE.size),
	'old-polaroid': () => {
		const [w, h] = [0.166, 0.2];
		const back = new PlaneGeometry(w, h).rotateY(Math.PI);
		// Of the paper under its picture.
		const uv = back.getAttribute('uv');
		for (let i = 0; i < uv.count; i++) uv.setXY(i, 0.1 + uv.getX(i) * 0.8, 0.03 + uv.getY(i) * 0.15);
		// Leaning back, to be seen from above.
		return whole([new PlaneGeometry(w, h).translate(0, 0, 0.001), back.translate(0, 0, -0.001)]).rotateX(-0.85);
	},
	'old-portrait': () => leant(0),
	'riding-saddle': () => whole([part(box(0.34, 0.07, 0.5), 'leather', [0, 0.06, 0]), part(box(0.1, 0.1, 0.06), 'leather', [0, 0.12, -0.22]), part(tube(0.025, 0.03, 0.08), 'leather', [0, 0.13, 0.22]), part(box(0.44, 0.02, 0.36), 'hide', [0, 0.02, 0]), part(box(0.08, 0.02, 0.05), 'iron', [0.22, -0.12, 0]), part(box(0.08, 0.02, 0.05), 'iron', [-0.22, -0.12, 0])]),
	'horse-deed': () => whole([part(box(0.2, 0.008, 0.06), 'leather', [0, 0, 0], [0, 0.5, 0]), part(box(0.1, 0.01, 0.012), 'hide', [0.01, 0.003, 0.01], [0, 0.5, 0]), part(tube(0.025, 0.025, 0.006, 10), 'iron', [-0.1, 0, 0.05])]),
	...(Object.fromEntries(Object.keys(SHIELDS).map((ref) => [ref, () => lying(shield(ref as ShieldRef))])) as Record<ShieldRef, () => BufferGeometry>),
	coin: () => whole([part(tube(0.07, 0.07, 0.018), 'gold', [0, 0, 0], [Math.PI / 2, 0, 0])]),
	'red-kite': () => folded('red-kite'),
	'blue-kite': () => folded('blue-kite'),
	'yellow-kite': () => folded('yellow-kite'),
	// Cooking and alchemy.
	antidote: () => whole(bottle('malachite')),
	elixir: () => whole(bottle('linen')),
	'iron-skin-potion': () => whole(bottle('steel')),
	'mana-potion': () => whole(bottle('sapphire')),
	'rage-draught': () => whole(bottle('rust')),
	bread: () => whole([part(ball(0.09), 'crust', [0, 0, 0], [0, 0, 0], [1.3, 0.75, 1]), ...[-0.04, 0.04].map((x) => part(box(0.012, 0.01, 0.1), 'crumb', [x, 0.064, 0], [0, 0.4, 0]))]),
	cheese: () => whole([part(new CylinderGeometry(0.13, 0.13, 0.07, 6, 1, false, 0, 1), 'gold', [-0.03, 0, -0.06])]),
	'cooked-beef': () => steak('crust'),
	'raw-beef': () => steak('red'),
	'cooked-mutton': () => chop('crust'),
	'raw-mutton': () => chop('red'),
	'raw-chicken': () => whole([part(ball(0.08), 'crumb', [0, 0, 0], [0, 0, 0], [1.3, 0.8, 1]), ...[-1, 1].map((s) => part(tube(0.025, 0.012, 0.09, 6), 'crumb', [0.09, 0.01, s * 0.045], [0, 0, -Math.PI / 2 + 0.3]))]),
	meat: () => haunch('red'),
	'roast-meat': () => haunch('crust'),
	egg: () => whole([part(ball(0.035), 'linen', [0, 0, 0], [0, 0, 0], [1.3, 1, 1])]),
	'cooked-egg': () => whole([part(tube(0.085, 0.09, 0.012, 9), 'linen', [0, 0, 0], [0, 0, 0], [1, 1, 0.85]), part(ball(0.032), 'gold', [0.01, 0.008, 0], [0, 0, 0], [1, 0.6, 1])]),
	'cooked-shrimp': () => whole([0, 1, 2, 3].map((i) => part(ball(0.026 - i * 0.004), 'vitality', [Math.cos(i * 0.9) * 0.05, 0, Math.sin(i * 0.9) * 0.05], [0, -i * 0.9, 0], [1, 0.9, 1.4]))),
	flour: () => whole([part(tube(0.05, 0.08, 0.13), 'linen', [0, 0, 0]), part(tube(0.052, 0.052, 0.014), 'hide', [0, 0.06, 0]), part(tube(0.07, 0.045, 0.04), 'linen', [0, 0.085, 0])]),
	'fresh-milk': () => whole(bottle('linen')),
	'grilled-salmon': () => fillet('vitality'),
	'grilled-trout': () => fillet('crust'),
	'fried-perch': () => fillet('gold'),
	'ciphered-letter': () => whole([part(box(0.19, 0.012, 0.13), 'linen'), part(box(0.15, 0.004, 0.005), 'crumb', [0, 0.008, -0.03]), part(box(0.13, 0.004, 0.005), 'crumb', [-0.01, 0.008, -0.01]), part(tube(0.02, 0.022, 0.01, 8), 'red', [0.03, 0.01, 0.032])]),
	'honey-spirit': () => whole([part(tube(0.06, 0.06, 0.1, 9), 'gold', [0, -0.03, 0]), part(tube(0.022, 0.056, 0.05, 9), 'gold', [0, 0.045, 0]), part(tube(0.02, 0.02, 0.06, 8), 'crumb', [0, 0.1, 0]), part(tube(0.025, 0.025, 0.02, 8), 'cork', [0, 0.14, 0]), part(tube(0.0615, 0.0615, 0.045, 9), 'linen', [0, -0.03, 0])]),
	'forest-soup': () => whole([part(tube(0.09, 0.05, 0.07, 10), 'yew'), part(tube(0.08, 0.08, 0.01, 10), 'crust', [0, 0.034, 0]), ...[0, 1, 2].map((k) => part(tube(0.022, 0.016, 0.012, 7), k ? 'crumb' : 'vitality', [Math.cos(k * 2.1) * 0.04, 0.043, Math.sin(k * 2.1) * 0.04], [0.2, k, 0.1])), part(box(0.03, 0.006, 0.012), 'cloth', [0, 0.044, 0], [0, 0.7, 0])]),
	'truffled-eggs': () => whole([part(tube(0.1, 0.075, 0.018, 12), 'chalk', [0, -0.008, 0]), ...[-1, 1].flatMap((s) => [part(tube(0.043, 0.046, 0.008, 9), 'linen', [s * 0.036, 0.006, s * 0.01]), part(ball(0.017), 'gold', [s * 0.036, 0.013, s * 0.01], [0, 0, 0], [1, 0.7, 1])]), ...[0, 1, 2, 3, 4].map((k) => part(box(0.022, 0.003, 0.014), 'dark', [Math.cos(k * 1.3) * 0.045, 0.014, Math.sin(k * 1.3) * 0.036], [0.2, k, 0.1]))]),
	'berry-tart': () => whole([part(tube(0.085, 0.068, 0.036, 12), 'crust'), part(tube(0.07, 0.07, 0.006, 12), 'ruby', [0, 0.018, 0]), ...Array.from({ length: 6 }, (_, k) => part(new SphereGeometry(0.02, 6, 4), k % 2 ? 'ruby' : 'violet', [Math.cos(k * 1.047) * 0.042, 0.024, Math.sin(k * 1.047) * 0.042])), part(new SphereGeometry(0.02, 6, 4), 'violet', [0, 0.026, 0])]),
	truffle: () => whole([part(ball(0.055), 'dark', [0, 0, 0], [0, 0, 0], [1.1, 0.85, 1]), ...Array.from({ length: 7 }, (_, k) => part(ball(0.022), k % 3 ? 'dark' : 'hide', [Math.cos(k * 2.4) * 0.045, ((k % 3) - 1) * 0.022, Math.sin(k * 2.4) * 0.042]))]),
	'lavender-oil': () => whole([part(tube(0.032, 0.036, 0.09, 8), 'violet'), part(tube(0.014, 0.03, 0.03, 8), 'violet', [0, 0.06, 0]), part(tube(0.017, 0.017, 0.03, 8), 'cork', [0, 0.088, 0]), part(tube(0.0375, 0.0375, 0.012, 8), 'linen', [0, 0.01, 0])]),
	'honey-cake': () => whole([part(ball(0.075), 'crust', [0, 0, 0], [0, 0, 0], [1.15, 0.55, 1.15]), part(ball(0.066), 'gold', [0, 0.012, 0], [0, 0, 0], [1.1, 0.52, 1.1]), ...[0, 1, 2].map((k) => part(ball(0.012), 'linen', [Math.cos(k * 2.1) * 0.03, 0.044, Math.sin(k * 2.1) * 0.03], [0, k, 0], [1.3, 0.6, 0.8]))]),
	'jar-of-honey': () => whole([part(tube(0.062, 0.058, 0.12, 9), 'gold'), part(tube(0.05, 0.062, 0.02, 9), 'gold', [0, 0.07, 0]), part(tube(0.056, 0.056, 0.03, 9), 'red', [0, 0.094, 0]), part(tube(0.064, 0.06, 0.012, 9), 'linen', [0, -0.062, 0])]),
	'natural-beeswax': () => whole([part(box(0.19, 0.06, 0.12), 'gold'), part(box(0.15, 0.012, 0.085), 'crust', [0, 0.032, 0])]),
	'smoked-salmon': () => fillet('rust'),
	meal: () => whole([part(box(0.2, 0.08, 0.14), 'leather'), part(box(0.204, 0.084, 0.02), 'red'), part(box(0.02, 0.084, 0.144), 'red')]),
	stew: () => whole([part(tube(0.09, 0.05, 0.07, 10), 'yew'), part(tube(0.08, 0.08, 0.01, 10), 'rust', [0, 0.034, 0]), part(box(0.03, 0.02, 0.03), 'vitality', [0.03, 0.042, 0.01]), part(box(0.035, 0.02, 0.03), 'crust', [-0.03, 0.042, -0.02]), part(box(0.03, 0.01, 0.02), 'cloth', [0, 0.044, 0.04])]),
	grubs: () => whole([0, 1, 2].flatMap((k) => [0, 1, 2].map((i) => part(new SphereGeometry(0.017, 6, 4), 'crumb', [Math.cos(k * 2.1) * 0.035 + Math.cos(k + i * 0.8) * 0.024, 0, Math.sin(k * 2.1) * 0.035 + Math.sin(k + i * 0.8) * 0.024])))),
	potion: () => whole(bottle('potion')),
	'vitality-potion': () => whole(bottle('vitality')),
	bandage: () => whole([part(tube(0.06, 0.06, 0.1, 10), 'linen', [0, 0, 0], [0, 0, Math.PI / 2]), part(tube(0.022, 0.022, 0.104, 6), 'dark', [0, 0, 0], [0, 0, Math.PI / 2]), part(box(0.05, 0.012, 0.09), 'linen', [0, -0.056, 0.05]), part(box(0.016, 0.05, 0.008), 'red', [0, 0, 0.058]), part(box(0.05, 0.016, 0.008), 'red', [0, 0, 0.058])]),
	'spider-silk': () => whole([part(ball(0.05), 'linen', [0, 0, 0], [0, 0, 0], [1.3, 0.55, 0.9]), part(ball(0.032), 'linen', [0.045, 0.012, 0.02], [0, 0.6, 0], [1.2, 0.6, 0.8]), part(tube(0.004, 0.004, 0.12, 4), 'linen', [-0.07, 0, 0.01], [0, 0, Math.PI / 2 + 0.3])]),
	rations: () => whole([part(ball(0.085), 'crust', [0, 0, 0], [0, 0, 0], [1.45, 0.72, 0.9]), ...[-1, 0, 1].map((i) => part(box(0.014, 0.012, 0.1), 'crumb', [i * 0.05, 0.056 - Math.abs(i) * 0.006, 0], [0, 0.45, -i * 0.25]))]),
	apple: () => apple('apple'),
	'green-apple': () => apple('green-apple'),
	'golden-apple': () => apple('golden-apple'),
	'blue-apple': () => apple('blue-apple'),
	carrot: () => whole([part(new CylinderGeometry(0.02, 0.003, 0.16, 6), 'vitality', [0, 0, 0], [0, 0, Math.PI / 2]), ...[-1, 0, 1].map((i) => part(box(0.06, 0.004, 0.01), 'cloth', [0.11, 0, i * 0.008], [0, i * 0.3, 0]))]),
	'cooked-chicken': () => whole([part(ball(0.08), 'crust', [0, 0, 0], [0, 0, 0], [1.3, 0.8, 1]), ...[-1, 1].map((s) => part(tube(0.025, 0.012, 0.09, 6), 'crust', [0.09, 0.01, s * 0.045], [0, 0, -Math.PI / 2 + 0.3])), ...[-1, 1].map((s) => part(ball(0.012), 'crumb', [0.14, 0.03, s * 0.045]))]),
	berry: () => whole([[0, 0, 0], [0.02, 0.002, 0.008], [-0.012, 0.004, 0.018], [0.006, 0.016, 0.01]].map((at) => part(ball(0.0125), 'sapphire', at as Three))),
	strawberry: () => whole([part(new CylinderGeometry(0.018, 0.004, 0.032, 7), 'red'), part(ball(0.0185), 'red', [0, 0.015, 0], [0, 0, 0], [1, 0.5, 1]), ...[0, 1, 2].map((i) => part(box(0.036, 0.003, 0.008), 'malachite', [0, 0.025, 0], [0, i * 1.05, 0]))]),
	mushroom: () => whole([part(new SphereGeometry(0.04, 9, 4, 0, Math.PI * 2, 0, Math.PI / 2), 'linen', [0, 0.012, 0], [0, 0, 0], [1, 0.75, 1]), part(tube(0.04, 0.012, 0.008), 'crumb', [0, 0.008, 0]), part(tube(0.011, 0.014, 0.05, 7), 'linen', [0, -0.018, 0])]),
	pear: () => whole([part(ball(0.035), 'malachite', [0, -0.01, 0], [0, 0, 0], [1, 0.95, 1]), part(ball(0.022), 'malachite', [0, 0.035, 0]), part(tube(0.003, 0.003, 0.02, 4), 'hide', [0, 0.06, 0])]),
	cabbage: () => whole([part(ball(0.09), 'emerald', [0, 0, 0], [0, 0, 0], [1, 0.85, 1]), ...[0, 1, 2].map((i) => part(ball(0.06), 'cloth', [Math.cos(i * 2.1) * 0.05, -0.02, Math.sin(i * 2.1) * 0.05], [0, i, 0.5], [1.2, 0.5, 1]))]),
	lobster,
	herring: () => whole([part(ball(0.03), 'gold', [0, 0, 0], [0, 0, 0], [3.5, 0.8, 1]), part(new CylinderGeometry(0.001, 0.025, 0.04, 4), 'gold', [-0.12, 0, 0], [0, 0, -Math.PI / 2], [1, 1, 0.3])]),
	'iron-sword': blade,
	'bronze-sword': blade,
	'crystal-sword': blade,
	...(Object.fromEntries(STAVES.map((ref) => [ref, () => staff(ref)])) as Record<StaffRef, () => BufferGeometry>),
	'recurve-bow': () => {
		const g = bow().rotateZ(Math.PI / 2);
		g.computeBoundingBox();
		return g.translate(0, 0, -(g.boundingBox!.min.z + g.boundingBox!.max.z) / 2);
	},
	arrow: () => whole(arrow(1.6)).translate(0, -LONG / 2, 0).rotateZ(Math.PI / 2).scale(0.8, 0.8, 0.8),
	'broken-arrow': () => snapped(whole(arrow(1.6))).translate(0, -(LONG + SNAPS) / 2, 0).rotateZ(Math.PI / 2),
	'leather-vest': () => whole(vest('leather', 'hide', false)).scale(0.75, 0.75, 0.75),
	'chain-mail': () => whole(vest('mail', 'steel', true)).scale(0.75, 0.75, 0.75),
	'leather-boots': () => whole(boots()),
	'leather-gloves': () => whole(gloves('leather', 'hide', false)),
	'iron-gauntlets': () => whole(gloves('iron', 'steel', true)),
	'bronze-gauntlets': () => whole(gloves('crust', 'rust', true)),
	'crystal-armor': () => whole(vest('crystal', 'azure', false)).scale(0.75, 0.75, 0.75),
	'ranger-hood': () => whole(hood()).translate(0, 0.02, 0),
	'vanguard-breastplate': () => whole(cuirass('iron')).scale(0.75, 0.75, 0.75),
	'blackened-breastplate': () => whole(cuirass('dark')).scale(0.75, 0.75, 0.75),
	'verdant-breastplate': () => whole(cuirass('malachite')).scale(0.75, 0.75, 0.75),
	'vanguard-greaves': () => whole(greaves('iron')),
	'blackened-greaves': () => whole(greaves('dark')),
	'verdant-greaves': () => whole(greaves('malachite')),
	'vanguard-gauntlets': () => whole(gloves('iron', 'steel', true)),
	'blackened-gauntlets': () => whole(gloves('dark', 'steel', true)),
	'verdant-gauntlets': () => whole(gloves('malachite', 'steel', true)),
	'vanguard-sabatons': () => whole(boots('iron', 'steel')),
	'blackened-sabatons': () => whole(boots('dark', 'steel')),
	'verdant-sabatons': () => whole(boots('malachite', 'steel')),
	'vanguard-helm': () => whole(barbute('iron')),
	'blackened-barbute': () => whole(barbute('dark')),
	'verdant-barbute': () => whole(barbute('malachite')),
	'chain-coif': () => whole(hood('mail', 'steel')).translate(0, 0.02, 0),
	'chain-leggings': () => whole(trousers('mail')),
	'chain-gauntlets': () => whole(gloves('mail', 'hide', false)),
	'chain-boots': () => whole(boots('mail', 'hide')),
	'blue-jacket': () => whole(vest('sapphire', 'hide', true)).scale(0.75, 0.75, 0.75),
	'green-jacket': () => whole(vest('cloth', 'hide', true)).scale(0.75, 0.75, 0.75),
	'red-jacket': () => whole(vest('red', 'hide', true)).scale(0.75, 0.75, 0.75),
	'yellow-jacket': () => whole(vest('gold', 'hide', true)).scale(0.75, 0.75, 0.75),
	'blue-trousers': () => whole(trousers('sapphire')),
	'green-trousers': () => whole(trousers('cloth')),
	'red-trousers': () => whole(trousers('red')),
	'yellow-trousers': () => whole(trousers('gold')),
	'leather-shoes': () => whole(shoes()),
	bycocket: () => whole(bycocket()),
	'blue-dress': () => whole(dress('sapphire')),
	'green-dress': () => whole(dress('cloth')),
	'red-dress': () => whole(dress('red')),
	'yellow-dress': () => whole(dress('gold')),
	pack: () =>
		whole([
			part(box(0.3, 0.14, 0.4), 'cork'),
			part(box(0.31, 0.02, 0.15), 'hide', [0, 0.075, -0.13]),
			...pair((s) => [part(box(0.045, 0.015, 0.34), 'hide', [s * 0.075, -0.075, 0]), part(box(0.03, 0.01, 0.025), 'gold', [s * 0.075, 0.087, -0.06])]),
		]),
	'long-cloak': () => whole(cloak('steel', false)),
	'hooded-cloak': () => whole(cloak('steel', true)),
	'knights-cape': () => whole(cloak('linen', false, 'emerald')),
	pickaxe: () => laidPick('rust'),
	'bronze-pickaxe': () => laidPick('crust'),
	'iron-pickaxe': () => laidPick('steel'),
	'crystal-pickaxe': () => laidPick('crystal'),
	'diamond-pickaxe': () => laidPick('diamond'),
	'felling-axe': () => lain([part(tube(0.014, 0.018, 0.48, 6), 'yew', [0, 0, 0]), part(box(0.03, 0.07, 0.05), 'iron', [0, 0.2, 0]), part(box(0.012, 0.11, 0.07), 'steel', [0, 0.2, 0.055])]),
	hoe: () => lain([part(tube(0.013, 0.016, 0.5, 6), 'yew', [0, 0, 0]), part(box(0.03, 0.04, 0.04), 'iron', [0, 0.23, 0]), part(box(0.13, 0.012, 0.1), 'iron', [0, 0.225, 0.065])]),
	'fishing-rod': () => lain([part(tube(0.004, 0.012, 0.5, 5), 'yew', [0, 0, 0]), part(tube(0.017, 0.017, 0.11, 6), 'cork', [0, -0.18, 0]), part(tube(0.0015, 0.0015, 0.34, 3), 'linen', [0, 0.08, 0.02], [0.08, 0, 0])]),
	'crude-lockpick': () => whole([part(box(0.13, 0.006, 0.006), 'rust', [0, 0, 0]), part(box(0.006, 0.006, 0.022), 'rust', [0.065, 0, 0.008]), part(tube(0.01, 0.01, 0.05, 6), 'linen', [-0.045, 0, 0], [0, 0, Math.PI / 2])]),
	'iron-lockpick': () => whole([part(box(0.14, 0.006, 0.006), 'iron', [0, 0, 0]), part(box(0.014, 0.006, 0.014), 'steel', [0.07, 0, 0], [0, Math.PI / 4, 0]), part(box(0.05, 0.006, 0.018), 'steel', [-0.055, 0, 0])]),
	stone: () => lump('iron', null),
	'copper-ore': () => lump('hide', 'malachite'),
	'tin-ore': () => lump('dark', 'iron'),
	coal: () => lump('dark', null, 0.9),
	'iron-ore': () => lump('rust', 'hide'),
	'copper-bar': () => ingot('rust'),
	'bronze-bar': () => ingot('crust'),
	'iron-bar': () => ingot('iron'),
	'crystal-bar': () => ingot('crystal'),
	'gold-bar': () => ingot('gold'),
	quiver: () => whole([part(tube(0.05, 0.042, 0.34, 8), 'leather', [0, 0, 0], [0, 0, Math.PI / 2]), part(tube(0.054, 0.054, 0.022, 8), 'hide', [-0.16, 0, 0], [0, 0, Math.PI / 2]), ...Array.from({ length: 6 }, (_, k) => part(box(0.07, 0.014, 0.014), k % 2 ? 'linen' : 'red', [-0.2, Math.cos(k * 1.05) * 0.028, Math.sin(k * 1.05) * 0.028]))]),
	'fire-flask': () => whole(bottle('vitality')),
	bark: () => whole([0, 1, 2].map((k) => part(new CylinderGeometry(0.07, 0.066, 0.3, 7, 1, true, 0, 2.1), k % 2 ? 'hide' : 'yew', [0, k * 0.014 - 0.05, (k - 1) * 0.03], [0.4 * (k - 1), 0, Math.PI / 2]))),
	// Thievery.
	'steel-lockpick': () => whole([part(box(0.15, 0.005, 0.005), 'sapphire', [0.01, 0, 0]), part(box(0.005, 0.005, 0.016), 'sapphire', [0.083, 0, 0.006]), part(tube(0.01, 0.012, 0.06, 6), 'cloth', [-0.055, 0, 0], [0, 0, Math.PI / 2]), part(tube(0.012, 0.012, 0.007, 6), 'gold', [-0.024, 0, 0], [0, 0, Math.PI / 2])]),
	'unknown-key': () => whole([part(new TorusGeometry(0.028, 0.008, 4, 8), 'gold', [-0.06, 0, 0], [Math.PI / 2, 0, 0]), part(tube(0.006, 0.006, 0.1, 5), 'gold', [0.012, 0, 0], [0, 0, Math.PI / 2]), part(box(0.01, 0.006, 0.03), 'gold', [0.054, 0, 0.014]), part(box(0.01, 0.006, 0.02), 'gold', [0.036, 0, 0.01])]),
	// Mercenary.
	'outlaws-ring': () => whole([part(new TorusGeometry(0.05, 0.012, 5, 10), 'dark', [0, 0, 0], [Math.PI / 2, 0, 0]), part(box(0.05, 0.03, 0.04), 'iron', [0, 0.004, 0.055]), ...[-1, 0, 1].map((x) => part(box(0.005, 0.012, 0.042), 'dark', [x * 0.013, 0.016, 0.055]))]),
	// Jewellery.
	'silver-ring': () => whole([part(new TorusGeometry(0.045, 0.009, 5, 12), 'iron', [0, 0, 0], [Math.PI / 2, 0, 0]), part(new TorusGeometry(0.013, 0.006, 4, 7), 'linen', [0, 0.006, 0.047], [Math.PI / 2, 0, 0])]),
	'sapphire-ring': () => whole([part(new TorusGeometry(0.045, 0.01, 5, 12), 'gold', [0, 0, 0], [Math.PI / 2, 0, 0]), part(box(0.03, 0.022, 0.026), 'gold', [0, 0, 0.052]), part(new SphereGeometry(0.02, 6, 4), 'sapphire', [0, 0, 0.072])]),
	'bone-ring': () => whole([part(new TorusGeometry(0.045, 0.012, 5, 12), 'linen', [0, 0, 0], [Math.PI / 2, 0, 0]), part(ball(0.022), 'linen', [0, 0.004, 0.06]), part(box(0.022, 0.014, 0.022), 'linen', [0, -0.012, 0.066]), ...[-1, 1].map((x) => part(ball(0.006), 'dark', [x * 0.009, 0.006, 0.079]))]),
	'knucklebone-necklace': () => whole([part(new TorusGeometry(0.08, 0.006, 4, 14), 'dark', [0, 0, 0], [Math.PI / 2, 0, 0]), ...[-3, -2, -1, 0, 1, 2, 3].map((k) => part(tube(0.007, 0.009, 0.045 - Math.abs(k) * 0.005, 5), 'linen', [Math.sin(k * 0.36) * 0.1, 0, Math.cos(k * 0.36) * 0.1], [-Math.PI / 2, 0, -k * 0.36]))]),
	'iron-band': () => whole([part(new CylinderGeometry(0.05, 0.05, 0.034, 12, 1, true), 'dark', [0, 0, 0]), part(new TorusGeometry(0.05, 0.007, 4, 12), 'iron', [0, 0.016, 0], [Math.PI / 2, 0, 0]), part(new TorusGeometry(0.05, 0.007, 4, 12), 'iron', [0, -0.016, 0], [Math.PI / 2, 0, 0])]),
	'wolf-tooth-necklace': () => whole([part(new TorusGeometry(0.08, 0.006, 4, 14), 'leather', [0, 0, 0], [Math.PI / 2, 0, 0]), ...[-2, -1, 0, 1, 2].map((k) => part(tube(0.009, 0.001, 0.045 - Math.abs(k) * 0.006, 5), 'linen', [Math.sin(k * 0.42) * 0.1, 0, Math.cos(k * 0.42) * 0.1], [-Math.PI / 2, 0, -k * 0.42]))]),
	'amber-pendant': () => whole([part(new TorusGeometry(0.075, 0.005, 4, 14), 'gold', [0, 0, 0], [Math.PI / 2, 0, 0]), part(new SphereGeometry(0.026, 8, 5), 'crust', [0, 0, 0.1], [0, 0, 0], [0.8, 0.5, 1.1]), part(new TorusGeometry(0.026, 0.005, 4, 10), 'gold', [0, 0, 0.1], [Math.PI / 2, 0, 0])]),
	// Leatherworking.
	hide: () => whole([part(tube(0.05, 0.05, 0.34, 8), 'crumb', [0, 0, 0], [0, 0, Math.PI / 2]), part(tube(0.03, 0.03, 0.346, 6), 'hide', [0, 0, 0], [0, 0, Math.PI / 2]), part(box(0.3, 0.012, 0.12), 'crumb', [0, -0.046, 0.05]), part(box(0.012, 0.104, 0.104), 'linen', [0.08, 0, 0]), part(box(0.012, 0.104, 0.104), 'linen', [-0.08, 0, 0])]),
	leather: () => whole([part(box(0.3, 0.022, 0.22), 'leather', [0, -0.02, 0]), part(box(0.29, 0.02, 0.21), 'hide', [0.004, 0, 0.003], [0, 0.05, 0]), part(box(0.29, 0.02, 0.2), 'leather', [-0.004, 0.02, 0], [0, -0.04, 0])]),
	wool: () => whole([part(ball(0.07), 'linen', [0, 0, 0], [0, 0, 0], [1.3, 0.85, 1]), part(ball(0.05), 'chalk', [0.07, 0.015, 0.02], [0, 0.4, 0], [1.1, 0.8, 1]), part(ball(0.05), 'chalk', [-0.065, 0.01, 0.025], [0, -0.3, 0], [1.2, 0.8, 0.9]), part(ball(0.04), 'linen', [0.01, 0.045, 0.01])]),
	cloth: () => whole([...[-1, 0, 1].map((k) => part(box(0.27, 0.026, 0.19), 'linen', [k * 0.003, k * 0.028, 0], [0, k * 0.05, 0])), part(box(0.12, 0.012, 0.2), 'chalk', [-0.06, 0.047, 0.004]), part(box(0.018, 0.094, 0.2), 'red', [0.075, 0, 0])]),
	'leather-pauldron': () => whole([part(new SphereGeometry(0.12, 9, 4, 0, Math.PI * 2, 0, Math.PI / 2), 'leather', [0, -0.03, 0], [0, 0, 0], [1, 0.75, 1.1]), part(tube(0.124, 0.13, 0.025, 9), 'hide', [0, -0.035, 0], [0, 0, 0], [1, 1, 1.1]), part(box(0.24, 0.012, 0.03), 'hide', [0.14, -0.05, 0], [0, 0.4, -0.2]), part(box(0.03, 0.016, 0.036), 'iron', [0.2, -0.055, -0.03], [0, 0.4, -0.2])]),
	// Carpentry.
	plank: () => whole([-1, 1].map((s) => part(box(0.44, 0.022, 0.1), s > 0 ? 'crumb' : 'crust', [0, s * 0.012, s * 0.012], [0, s * 0.16, 0]))),
	'silver-nugget': () => lump('slate', 'steel', 0.8),
	amber: () => whole([part(ball(0.05), 'crust', [0, 0, 0], [0.3, 0.4, 0], [1.15, 0.85, 0.9]), part(ball(0.03), 'gold', [-0.02, 0.02, 0.024]), part(box(0.018, 0.005, 0.005), 'dark', [0.012, 0.006, 0.047], [0, 0, 0.6])]),
	'ash-log': () => whole([part(tube(0.05, 0.055, 0.36, 8), 'chalk', [0, 0, 0], [0, 0, Math.PI / 2]), part(tube(0.044, 0.046, 0.364, 8), 'linen', [0, 0, 0], [0, 0, Math.PI / 2])]),
	'staff-shaft': () => bare(),
	'staff-fittings': () => whole([part(tube(0.03, 0.02, 0.05, 7), 'crust', [-0.05, 0, 0]), part(new TorusGeometry(0.03, 0.006, 4, 9), 'gold', [-0.05, 0.026, 0], [Math.PI / 2, 0, 0]), ...[0, 1].map((k) => part(new TorusGeometry(0.024, 0.007, 4, 9), 'gold', [0.02 + k * 0.022, k * 0.009 - 0.018, 0.03 - k * 0.02], [Math.PI / 2 - 0.2 * k, 0, 0])), part(tube(0.022, 0.012, 0.05, 7), 'crust', [0.03, -0.012, -0.05], [0, 0.5, Math.PI / 2])]),
	rope: () => whole([...[0, 1, 2].map((k) => part(new TorusGeometry(0.085 - (k % 2) * 0.006, 0.02, 5, 14), k % 2 ? 'cork' : 'crust', [0, k * 0.032 - 0.03, 0], [Math.PI / 2, 0, k * 0.4])), part(tube(0.018, 0.018, 0.12, 6), 'crust', [0.09, -0.03, 0.08], [Math.PI / 2, 0, 0.3]), part(box(0.03, 0.11, 0.05), 'hide', [0, 0.002, 0.085])]),
	'iron-bolts': () => fastened('iron', true),
	'bronze-bolts': () => fastened('gold', false),
	// Engineering.
	'palisade-section': () => whole([...[-2, -1, 0, 1, 2].flatMap((k) => [part(box(0.074, 0.3 + (k % 2) * 0.03, 0.024), k % 2 ? 'crust' : 'yew', [k * 0.077, 0, 0]), part(box(0.052, 0.052, 0.024), k % 2 ? 'crust' : 'yew', [k * 0.077, 0.15 + (k % 2) * 0.015, 0], [0, 0, Math.PI / 4])]), ...[-0.08, 0.08].map((y) => part(box(0.39, 0.036, 0.02), 'crumb', [0, y, 0.022]))]).scale(0.88, 0.88, 0.88),
	'palisade-gate': () => whole([...[-1, 1].flatMap((s) => [part(tube(0.028, 0.03, 0.34, 7), 'hide', [s * 0.2, 0, 0]), part(tube(0.002, 0.028, 0.06, 7), 'crumb', [s * 0.2, 0.2, 0]), part(box(0.155, 0.26, 0.022), 'yew', [s * 0.082, -0.02, 0]), ...[-0.1, 0.06].map((y) => part(box(0.15, 0.018, 0.012), 'steel', [s * 0.082, y, 0.016]))]), part(box(0.24, 0.03, 0.024), 'crumb', [0, -0.02, 0.026])]).scale(0.88, 0.88, 0.88),
	'watch-platform': () => whole([part(box(0.28, 0.022, 0.28), 'crumb', [0, 0.05, 0]), ...[-1, 1].flatMap((s) => [...[-1, 1].map((t) => part(box(0.024, 0.32, 0.024), 'hide', [s * 0.125, -0.01, t * 0.125])), part(box(0.014, 0.016, 0.26), 'crust', [s * 0.125, 0.145, 0])]), part(box(0.26, 0.016, 0.014), 'crust', [0, 0.145, -0.125]), ...[-0.03, 0.03].map((x) => part(box(0.01, 0.24, 0.01), 'linen', [x, -0.05, 0.16], [-0.16, 0, 0])), ...[-0.1, -0.05, 0].map((y) => part(box(0.06, 0.008, 0.008), 'linen', [0, y, 0.166 - (y + 0.05) * 0.16]))]).scale(0.88, 0.88, 0.88),
	'spiked-barricade': () => whole([part(tube(0.022, 0.022, 0.42, 7), 'hide', [0, 0, 0], [0, 0, Math.PI / 2]), ...[-2, -1, 0, 1, 2].flatMap((k) => { const s = k % 2 ? 0.75 : -0.75; return [part(tube(0.016, 0.018, 0.26, 6), 'crust', [k * 0.08, 0, 0], [s, 0, 0]), part(tube(0.001, 0.016, 0.06, 6), 'crumb', [k * 0.08, Math.cos(s) * 0.16, Math.sin(s) * 0.16], [s, 0, 0])]; })]).scale(0.88, 0.88, 0.88),
	stool: () => whole([part(tube(0.13, 0.13, 0.03, 10), 'crumb', [0, 0.09, 0]), ...[0, 1, 2].map((k) => part(tube(0.014, 0.012, 0.2, 5), 'crust', [Math.sin(k * 2.1) * 0.085, -0.02, Math.cos(k * 2.1) * 0.085], [Math.cos(k * 2.1) * -0.15, 0, Math.sin(k * 2.1) * 0.15]))]),
	crate: () => whole([part(box(0.27, 0.21, 0.27), 'crust'), ...[-1, 1].flatMap((s) => [...[-1, 1].map((t) => part(box(0.034, 0.23, 0.034), 'crumb', [s * 0.13, 0, t * 0.13])), ...[-1, 1].flatMap((t) => [part(box(0.25, 0.03, 0.02), 'crumb', [0, s * 0.095, t * 0.137]), part(box(0.02, 0.03, 0.25), 'crumb', [t * 0.137, s * 0.095, 0])])])]),
	barrel: () => whole([part(tube(0.125, 0.105, 0.14, 10), 'crust', [0, -0.07, 0]), part(tube(0.105, 0.125, 0.14, 10), 'crust', [0, 0.07, 0]), part(tube(0.09, 0.09, 0.006, 10), 'crumb', [0, 0.14, 0]), ...[-0.1, 0, 0.1].map((y) => part(tube(0.127 - Math.abs(y) * 0.12, 0.127 - Math.abs(y) * 0.12, 0.018, 10), 'steel', [0, y, 0]))]),
	chest: () => whole([part(box(0.32, 0.14, 0.2), 'crust', [0, -0.05, 0]), part(tube(0.1, 0.1, 0.32, 10), 'crust', [0, 0.02, 0], [0, 0, Math.PI / 2]), ...[-0.11, 0.11].flatMap((x) => [part(tube(0.104, 0.104, 0.024, 10), 'steel', [x, 0.02, 0], [0, 0, Math.PI / 2]), part(box(0.024, 0.145, 0.206), 'steel', [x, -0.05, 0])]), part(box(0.04, 0.05, 0.012), 'gold', [0, 0, 0.104])]),
	table: () => whole([part(box(0.42, 0.024, 0.26), 'crumb', [0, 0.1, 0]), part(box(0.36, 0.03, 0.2), 'crust', [0, 0.075, 0]), ...[-1, 1].flatMap((s) => [-1, 1].map((t) => part(box(0.026, 0.2, 0.026), 'crust', [s * 0.17, -0.02, t * 0.09])))]),
	log: () => whole([part(tube(0.055, 0.06, 0.34, 7), 'hide', [0, 0, 0], [0, 0, Math.PI / 2]), part(tube(0.046, 0.046, 0.344, 7), 'crumb', [0, 0, 0], [0, 0, Math.PI / 2])]),
	// Woodcutting and fishing.
	branches: () => whole([...[-0.35, 0.05, 0.4].map((turn, i) => part(tube(0.007, 0.015, 0.4, 5), 'hide', [0, 0.012 * i, (i - 1) * 0.03], [0, turn, Math.PI / 2])), ...[-0.5, 0.3, 0.7].map((turn, i) => part(tube(0.002, 0.008, 0.16, 4), 'yew', [-0.12, 0.02 + i * 0.012, (i - 1) * 0.07], [0, turn, Math.PI / 2 - 0.3])), ...[-1, 0, 1].map((i) => part(box(0.06, 0.004, 0.03), 'cloth', [-0.2, 0.03, i * 0.06], [0.3, i, 0.2]))]).scale(0.85, 0.85, 0.85),
	leaves: () => whole(Array.from({ length: 9 }, (_, i) => part(box(0.09, 0.004, 0.05), (['crust', 'rust', 'cloth'] as const)[i % 3], [Math.cos(i * 2.4) * 0.018 * i ** 0.7, 0.012 * (i % 4) - 0.015, Math.sin(i * 2.4) * 0.018 * i ** 0.7], [0.3 * Math.sin(i * 3), i * 1.7, 0.3 * Math.cos(i * 5)]))),
	timber: () => whole([...[0, 1, 2].flatMap((i) => [-1, 0, 1].map((k) => part(box(0.46, 0.024, 0.056), (i + k) % 2 ? 'crumb' : 'crust', [(i - 1) * 0.008, (i - 1) * 0.026, k * 0.059]))), ...[-0.14, 0.14].map((x) => part(box(0.022, 0.084, 0.184), 'steel', [x, 0, 0]))]),
	salmon: () => fish('salmon').scale(0.9, 0.9, 0.9),
	'raw-trout': () => fish('raw-trout'),
	perch: () => fish('perch'),
	'old-mossback': () => fish('old-mossback').scale(0.51, 0.51, 0.51),
	'raw-shrimp': () => whole([0, 1, 2].flatMap((n) => [0, 1, 2, 3].map((k) => part(tube(0.017 - k * 0.0035, 0.02 - k * 0.0035, 0.032, 5), k % 2 ? 'linen' : 'chalk', [Math.cos(n * 2.1 + k * 0.6) * 0.045, (n - 1) * 0.008, Math.sin(n * 2.1 + k * 0.6) * 0.045], [Math.PI / 2, 0, n * 2.1 + k * 0.6])))),
	emerald: () => gem('emerald'),
	sapphire: () => gem('sapphire'),
	'wolf-pelt': () => whole([part(box(0.5, 0.03, 0.34), 'fur', [0, 0, 0]), part(box(0.34, 0.035, 0.22), 'fur', [0.04, 0.012, 0.02], [0, 0.2, 0]), part(box(0.12, 0.02, 0.07), 'fur', [0.3, 0, 0.04], [0, -0.3, 0]), part(box(0.2, 0.02, 0.05), 'fur', [-0.32, 0, -0.06], [0, 0.4, 0])]).scale(0.6, 1, 0.6),
	bone: () => whole([part(tube(0.012, 0.012, 0.15, 6), 'linen', [0, 0, 0], [0, 0, Math.PI / 2]), ...[-1, 1].flatMap((x) => [-1, 1].map((z) => part(ball(0.018), 'linen', [x * 0.08, 0, z * 0.013])))]),
	'wolf-fang': () => whole([part(tube(0.012, 0.002, 0.07, 5), 'linen', [0, 0, 0], [0.3, 0, Math.PI / 2]), part(tube(0.014, 0.012, 0.02, 5), 'crumb', [-0.04, 0, 0], [0, 0, Math.PI / 2])]),
	// Mining, enchanting and engineering.
	'cobalt-ore': () => spires('dark', 'cobalt', 'azure'),
	'adamantine-ore': () => spires('dark', 'adamant', 'violet'),
	'crystal-ore': () => spires('slate', 'crystal', 'diamond'),
	'mossy-stone': () => whole([part(new SphereGeometry(0.07, 5, 4), 'slate', [0, 0, 0], [0.3, 0.7, 0.1], [1.25, 0.8, 1]), part(new SphereGeometry(0.066, 5, 3, 0, Math.PI * 2, 0, Math.PI / 2), 'moss', [0, 0.01, 0], [0.1, 0.4, 0.1], [1.25, 0.86, 1.05])]),
	'stone-block': () => whole([part(box(0.2, 0.12, 0.13), 'slate')]),
	ruby: () => gem('ruby'),
	diamond: () => gem('diamond'),
	'rune-ash': () => whole([part(new CylinderGeometry(0.01, 0.075, 0.04, 7), 'ash', [0, -0.01, 0]), part(new CylinderGeometry(0.004, 0.03, 0.02, 5), 'steel', [0.05, -0.02, 0.03])]),
	'scrap-metal': () => whole([part(box(0.13, 0.008, 0.07), 'steel', [0, 0, 0], [0.2, 0.3, 0.15]), part(box(0.09, 0.008, 0.06), 'rust', [0.03, 0.02, 0.02], [-0.3, 1, 0.2]), part(tube(0.012, 0.012, 0.07, 6), 'iron', [-0.04, 0.02, 0.02], [0.4, 0, 1.1]), part(tube(0.02, 0.02, 0.012, 6), 'iron', [-0.06, 0.03, 0.03], [0.4, 0, 1.1])]),
	'spare-battery': () => whole([part(box(0.09, 0.1, 0.07), 'steel'), part(box(0.092, 0.035, 0.072), 'red', [0, 0.01, 0]), part(tube(0.01, 0.01, 0.018, 6), 'crust', [-0.025, 0.058, 0]), part(tube(0.01, 0.01, 0.018, 6), 'malachite', [0.025, 0.058, 0])]),
	'sigil-of-the-edge': () => pressed('ruby'),
	'sigil-of-the-ward': () => pressed('emerald'),
	'sigil-of-the-well': () => pressed('sapphire'),
	'sigil-of-the-spider': () => pressed('ruby'),
	'sigil-of-the-shade': () => pressed('emerald'),
	'sigil-of-the-tide': () => pressed('sapphire'),
	'sigil-of-crossed-blades': () => pressed('diamond'),
	'sigil-of-the-bulwark': () => pressed('diamond'),
	'sigil-of-the-magus': () => pressed('diamond'),
	'heal-rune': () => tome('leather', 'steel', 'gold'),
	'holy-shield-rune': () => tome('yew', 'linen', 'gold'),
	'venom-bolt-rune': () => tome('hide', 'malachite', 'moss'),
	'summon-minion-rune': () => tome('crust', 'rust', 'dark'),
	// Foraging and farming.
	allium: () => picked([part(ball(0.045), 'sapphire', [0.06, 0, 0]), ...Array.from({ length: 10 }, (_, k) => part(box(0.014, 0.014, 0.014), 'potion', [0.06 + Math.cos(k * 2.4) * 0.04, (k / 10 - 0.45) * 0.07, Math.sin(k * 2.4) * 0.04]))]),
	bellflower: () => picked([0, 1, 2].map((k) => part(tube(0.012, 0.028, 0.045, 6), 'sapphire', [0.045 - k * 0.045, 0, k % 2 ? 0.035 : -0.035], [k % 2 ? -1.4 : 1.4, 0, 0]))),
	'blue-orchid': () => petals('sapphire', 'gold', 5, 0.045, 0.032),
	buttercup: () => petals('gold', 'vitality', 5, 0.036, 0.034),
	cornflower: () => petals('sapphire', 'potion', 9, 0.045, 0.014),
	daisy: () => petals('linen', 'gold', 10, 0.045, 0.014),
	'field-poppy': () => petals('red', 'dark', 4, 0.05, 0.055),
	lavender: () => whole([-1, 0, 1].flatMap((i) => [part(tube(0.003, 0.004, 0.2, 4), 'cloth', [-0.05, 0, i * 0.02], [0, i * 0.12, Math.PI / 2]), part(tube(0.004, 0.012, 0.09, 5), 'sapphire', [0.09, 0, i * 0.034], [0, i * 0.12, -Math.PI / 2])])),
	'red-clover': () => picked([part(ball(0.032), 'potion', [0.055, 0.004, 0]), ...[0, 1, 2].map((k) => part(box(0.04, 0.004, 0.03), 'malachite', [-0.02 + Math.cos(k * 2.1) * 0.03, 0.01, Math.sin(k * 2.1) * 0.03], [0, -k * 2.1, 0]))]),
	rose: () => picked([part(ball(0.036), 'red', [0.06, 0.002, 0]), ...[0, 1, 2, 3, 4].map((k) => part(box(0.042, 0.007, 0.036), 'red', [0.055 + Math.cos(k * 1.257) * 0.026, 0.008, Math.sin(k * 1.257) * 0.026], [0, -k * 1.257, 0.5]))]),
	sunflower: () => petals('gold', 'hide', 13, 0.07, 0.022),
	tulip: () => picked([part(tube(0.032, 0.014, 0.06, 6), 'red', [0.07, 0, 0], [0, 0, -Math.PI / 2]), part(tube(0.026, 0.026, 0.004, 6), 'dark', [0.099, 0, 0], [0, 0, -Math.PI / 2])]),
	wildflower: () => whole([petals('gold', 'crust', 5, 0.028, 0.024).translate(0, 0, 0.04), petals('linen', 'gold', 6, 0.028, 0.018).translate(-0.02, 0.004, -0.04), petals('sapphire', 'potion', 5, 0.028, 0.02).translate(0.03, 0.008, 0)]).center(),
	herb: () => whole([part(tube(0.012, 0.016, 0.1, 5), 'cloth', [-0.06, 0, 0], [0, 0, Math.PI / 2]), part(tube(0.019, 0.019, 0.016, 6), 'crumb', [-0.06, 0, 0], [0, 0, Math.PI / 2]), ...Array.from({ length: 11 }, (_, k) => part(box(0.06, 0.004, 0.026), k % 2 ? 'malachite' : 'cloth', [0.02 + (k % 4) * 0.022, 0.006 * (k % 3), (k - 5) * 0.011], [0.2 * (k % 3), (5 - k) * 0.16, 0.1]))]).center(),
	porcini: () => shroom('leather', 'crumb', 0.07, 0.034),
	chanterelle: () => whole([part(tube(0.055, 0.012, 0.09, 9), 'gold', [0, 0, 0]), part(tube(0.05, 0.02, 0.012, 9), 'vitality', [0, 0.041, 0])]),
	'fly-agaric': () => shroom('red', 'linen', 0.065, 0.017, true),
	'prickly-pear': () => whole([part(tube(0.034, 0.024, 0.09, 7), 'potion', [0, 0, 0], [0, 0, Math.PI / 2]), part(ball(0.024), 'potion', [0.042, 0, 0]), part(tube(0.026, 0.026, 0.006, 7), 'malachite', [-0.046, 0, 0], [0, 0, Math.PI / 2])]),
	dragonfruit: () => whole([part(ball(0.055), 'potion', [0, 0, 0], [0, 0, 0], [1.3, 1, 1]), ...Array.from({ length: 10 }, (_, k) => part(new CylinderGeometry(0.001, 0.014, 0.05, 3), k % 2 ? 'malachite' : 'potion', [-0.03 + (k % 4) * 0.026, Math.sin(k * 2.4) * 0.048, Math.cos(k * 2.4) * 0.048], [Math.PI / 2 - k * 2.4, 0, -0.6]))]),
	'raw-cacti': () => whole([part(box(0.13, 0.035, 0.08), 'cloth', [0, 0, 0]), part(box(0.115, 0.012, 0.066), 'malachite', [0, 0.017, 0]), part(box(0.115, 0.012, 0.066), 'crumb', [0, -0.017, 0])]),
	'cacti-needle': () => whole([-2, -1, 0, 1, 2].map((i) => part(new CylinderGeometry(0.0008, 0.005, 0.2, 4), i % 2 ? 'linen' : 'crumb', [0, i * 0.001, i * 0.014], [0, i * 0.14, Math.PI / 2]))),
	'cacti-seeds': () => heap('hide', 'dark', 0.014),
	compost: () => whole([part(ball(0.09), 'hide', [0, 0, 0], [0, 0, 0], [1.2, 0.5, 1]), ...Array.from({ length: 8 }, (_, k) => part(box(0.03, 0.012, 0.012), k % 2 ? 'crust' : 'cloth', [Math.cos(k * 2.4) * 0.05, 0.034, Math.sin(k * 2.4) * 0.045], [0.3, k, 0.2]))]),
	grain: () => heap('gold', 'crumb', 0.014),
	greens: () => whole([part(ball(0.035), 'crumb', [-0.05, 0, 0]), ...Array.from({ length: 8 }, (_, k) => part(box(0.12, 0.006, 0.05), k % 2 ? 'malachite' : 'emerald', [0.03, (k % 3) * 0.012, (k - 3.5) * 0.018], [0.25 * (k - 3.5), (3.5 - k) * 0.17, 0.12]))]).center(),
	wheat: () => whole([...[-2, -1, 0, 1, 2].flatMap((i) => [part(tube(0.003, 0.004, 0.3, 4), 'crumb', [-0.03, 0, i * 0.012], [0, i * 0.08, Math.PI / 2]), part(ball(0.013), 'gold', [0.15, 0, i * 0.03], [0, i * 0.12, 0], [3, 0.9, 0.9])]), part(tube(0.032, 0.032, 0.02, 7), 'hide', [-0.05, 0, 0], [0, 0, Math.PI / 2], [0.5, 1, 1])]).center(),
};

/** What has a long handle up +y, on its side on the floor. */
function lain(parts: BufferGeometry[]): BufferGeometry {
	return whole(parts).rotateZ(Math.PI / 2).center();
}

/** Small enough to lie about, and about its own middle. */
function lying(g: BufferGeometry): BufferGeometry {
	g.center().computeBoundingBox();
	const { x, y } = g.boundingBox!.max;
	const k = 0.15 / Math.max(x, y);
	return g.scale(k, k, k);
}

export function whole(parts: BufferGeometry[]): BufferGeometry {
	return mergeGeometries(parts)!;
}
