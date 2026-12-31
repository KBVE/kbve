import WALLS from './boards.json';
import GAPS from './gaps.json';
import LEAVES from './leaves.json';
import PLANS from './houses.json';
import { FOLK, INN, nameOf, place } from './folk';
import type { Sign } from './signs';
import { HAMLET, floor, height, road } from './valley';
import { words, type Word } from './words';

type Spot = { x: number; z: number };
/** One leaf of a door of the village: its house, its hinge, and which way it lies from there shut and open. */
export interface Leaf {
	at: number;
	x: number;
	y: number;
	z: number;
	shut: number;
	open: number;
	mirrored: boolean;
	wide: number;
	high: number;
	/** The middle of the doorway it shuts, how wide that is, and the way out of the house through it. */
	way: Spot;
	gap: number;
	nx: number;
	nz: number;
}
/** Where a house's sign hangs, and which way it looks. */
export interface Board extends Spot {
	at: number;
	y: number;
	yaw: number;
	sign: Sign;
	/** Whether it stands on a post, as by a shed. */
	post?: true;
}
type Hung = [string, number, number, number, number, number, number, number];
type Plan = { doors: number[][]; x: number; z: number; w: number; d: number };
const plan = (i: number) => PLANS[HAMLET[i].house] as unknown as Plan;

/** The model's own size, in metres, how far a leaf swings, and one of a pair, which may stand in a passage, and how far from a doorway's middle one that shuts it is hung. */
export const MODEL = { w: 1.02, h: 2.22 };
const SWING = { one: 1.75, pair: 1.45 };
const HUNG = 1.3;
/** From how wide a way has a leaf at either side, and how far into the wall one goes, in metres. */
const PAIR = 1.55;
const INTO = 0.02;
const turned = (dx: number, dz: number) => Math.atan2(-dz, dx);

/** The leaves that shut each way into a house of the village, as wide and high as `bake/gaps.mjs` found it, hung where the template hung its own. */
export const DOORS: readonly Leaf[] = HAMLET.flatMap((h, at) =>
	plan(at).doors.flatMap(([cx, cz, nx, nz, , sill], i): Leaf[] => {
		const [on, off] = [place(at, 0, 0), place(at, nx, nz)];
		const [from, to, head] = (GAPS as unknown as Record<string, number[][]>)[h.house][i];
		const own = ((LEAVES as unknown as Record<string, Hung[]>)[h.house] ?? []).filter(([, x, y, z]) => Math.hypot(cx - x, cz - z) < HUNG && Math.abs(y) < 1).sort((a, b) => Math.hypot(cx - a[1], cz - a[3]) - Math.hypot(cx - b[1], cz - b[3]))[0];
		const deep = own ? (own[1] - cx) * nx + (own[3] - cz) * nz : 0;
		const first = own && (own[1] - cx) * nz - (own[3] - cz) * nx > (from + to) / 2 ? -1 : 1;
		const inward = turned(-nx, -nz);
		return (to - from > PAIR ? [1, -1] : [first]).map((hung, _, all) => {
			// Along the wall, from its hinge towards the other side.
			const u = hung > 0 ? from - INTO : to + INTO;
			const shut = turned(nz * hung, -nx * hung);
			const turn = Math.atan2(Math.sin(inward - shut), Math.cos(inward - shut));
			const mirrored = own && all.length < 2 ? own[5] < 0 : hung < 0;
			return { at, ...place(at, cx + nz * u + nx * deep, cz - nx * u + nz * deep), y: floor(at) + sill, shut: h.yaw + shut, open: h.yaw + shut + Math.sign(turn) * (all.length > 1 ? SWING.pair : SWING.one), mirrored, wide: (to - from) / all.length + INTO * (3 - all.length), high: head + INTO, way: place(at, cx, cz), gap: to - from, nx: off.x - on.x, nz: off.z - on.z };
		});
	}),
);

/** What the houses are that are more than somebody's: by their places in `HAMLET`. */
const KNOWN: Record<number, { name: Word; sign: Sign }> = {
	0: { name: 'chart.longhouse', sign: 'longhouse' },
	[INN]: { name: 'homes.inn', sign: 'inn' },
	2: { name: 'chart.smithy', sign: 'smithy' },
	3: { name: 'homes.merchant', sign: 'village' },
	4: { name: 'homes.great', sign: 'village' },
	11: { name: 'homes.workshop', sign: 'village' },
	12: { name: 'homes.pasture', sign: 'farm' },
	14: { name: 'chart.farm', sign: 'farm' },
};
/** What a house is called: for what it is, or for whoever sleeps there. */
export function calledHouse(at: number): string {
	if (KNOWN[at]) return words(KNOWN[at].name);
	const who = FOLK.find((v) => v.home === at);
	return who ? words('homes.of', { who: nameOf(who) }) : words('homes.empty');
}

/** How large a sign is, in metres, and how high its middle is on a post of its own. */
export const SIZE = { w: 0.62, h: 0.62, thick: 0.05 };
const POSTED = 1.7;
/** One for each house, but the inn, which the template hung its own on: on the wall by its widest door, where `bake/boards.mjs` found room, or on a post by the road where it has no door. */
export const BOARDS: readonly Board[] = HAMLET.flatMap((h, at): Board[] => {
	if (at === INN) return [];
	const sign = KNOWN[at]?.sign ?? 'village';
	const on = (WALLS as unknown as Record<string, number[]>)[h.house];
	if (on) {
		const [x, y, z, nx, nz] = on;
		return [{ at, ...place(at, x + nx * (SIZE.thick / 2 + 0.01), z + nz * (SIZE.thick / 2 + 0.01)), y: floor(at) + y, yaw: h.yaw + Math.atan2(nx, nz), sign }];
	}
	const { x, z, w, d } = plan(at);
	const off = (p: Spot) => Math.abs(p.x - road(p.z));
	const [[u, v, nx, nz]] = [[x, z - d / 2, 0, -1], [x, z + d / 2, 0, 1], [x - w / 2, z, -1, 0], [x + w / 2, z, 1, 0]].sort((a, b) => off(place(at, a[0], a[1])) - off(place(at, b[0], b[1])));
	const aside = (nz ? w : d) / 2 - 0.5;
	const spot = place(at, u + nx * 0.5 + nz * aside, v + nz * 0.5 - nx * aside);
	return [{ at, ...spot, y: height(spot.x, spot.z) + POSTED, yaw: h.yaw + Math.atan2(nx, nz), sign, post: true }];
});

/** How far off a door or a sign can be read, in metres. */
export const READ = 9;
/** Whether a look from `eye` along `way` meets an upright board `w` wide and `h` high about its middle, that faces `yaw`, and how far off. */
export function meets(eye: Spot & { y: number }, way: Spot & { y: number }, at: Spot & { y: number }, yaw: number, w: number, h: number): number {
	const [nx, nz] = [Math.sin(yaw), Math.cos(yaw)];
	const down = way.x * nx + way.z * nz;
	if (Math.abs(down) < 1e-4) return Infinity;
	const far = ((at.x - eye.x) * nx + (at.z - eye.z) * nz) / down;
	if (far < 0 || far > READ) return Infinity;
	const [dx, dy, dz] = [eye.x + way.x * far - at.x, eye.y + way.y * far - at.y, eye.z + way.z * far - at.z];
	return Math.abs(dx * nz - dz * nx) <= w / 2 && Math.abs(dy) <= h / 2 ? far : Infinity;
}
/** The doorways of the village's houses, as they are looked at from without. */
const WAYS = HAMLET.flatMap((h, at) => plan(at).doors.map(([x, z, nx, nz, wide, sill, head]) => ({ at, ...place(at, x, z), y: floor(at) + (sill + head) / 2, yaw: h.yaw + Math.atan2(nx, nz), w: Math.max(wide, 1.2), h: head - sill })));
/** The house whose door or sign is looked at from before it, the nearest if there are more, and how far off that is. */
export function readHouse(eye: Spot & { y: number }, way: Spot & { y: number }): { at: number; far: number } | null {
	let [best, least]: [number | null, number] = [null, Infinity];
	const see = (at: number, spot: Spot & { y: number }, yaw: number, w: number, h: number) => {
		if (Math.hypot(spot.x - eye.x, spot.z - eye.z) > READ || (eye.x - spot.x) * Math.sin(yaw) + (eye.z - spot.z) * Math.cos(yaw) < 0) return;
		const far = meets(eye, way, spot, yaw, w, h);
		if (far < least) [best, least] = [at, far];
	};
	for (const b of BOARDS) see(b.at, b, b.yaw, SIZE.w, SIZE.h);
	for (const d of WAYS) see(d.at, d, d.yaw, d.w, d.h);
	return best === null ? null : { at: best, far: least };
}
