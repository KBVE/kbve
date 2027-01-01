import { BufferAttribute, BufferGeometry, Vector3 } from 'three';
import { GREENS, LANES, PLACED } from './villages';
import { DOWNS, UPS, way } from './clock';
import { DEEP, HANGS, JAMB, LINTEL, jambs, OPEN } from './doorway';
import { PROPS, type Prop } from './props';
import { chance } from './masonry';
import { AWAY, range } from './ranges';
import { VALE, climb, crest, growing, mountains, roll, smooth, vale } from './relief';
import { BRANCHES, LOGS, rounds } from './logs';
import { whole, type Search } from './search';
import { KINDS, STAGES, aged, bole, rooting } from './tree';
import type { Footing } from './walker';
import PLANS from './houses.json';
import { TABLES } from './worktables';

/** How far from the centre the ground is at its finest, and how long a side of that is, in metres. */
export const FINE = 128;
export const CELL = 2;
/** Where the ground is finest, which follows the player in steps this long, in metres: all of it is drawn about here. */
export const centre = { x: 0, z: 0 };
export const STRIDE = 64;
/** Where the ground would be finest for someone at a place, or nothing if it is fine enough where it is. */
export function recentred(x: number, z: number): { x: number; z: number } | null {
	if (Math.max(Math.abs(x - centre.x), Math.abs(z - centre.z)) < STRIDE * 0.6) return null;
	return { x: Math.round(x / STRIDE) * STRIDE, z: Math.round(z / STRIDE) * STRIDE };
}
/** What lies about it, coarser the further off: how far out each ring goes, and how long its sides are. */
const RINGS = [[256, 4], [512, 8], [1024, 16], [2048, 32]] as const;
/** How many cells a piece of the ground is across, which is drawn or not as a whole. */
export const PIECE = 16;
/** Where a way down into a barrow is, and which way it looks out, along one of the axes. It stands on corners of the ground. */
export interface Barrow {
	x: number;
	z: number;
	dx: number;
	dz: number;
}
/** The first is the one the player comes out of. Each stands over the top of the stairs down into one of `MOUTHED`, all turned and moved alike but for the metre that keeps them on corners of the ground. */
export const BARROWS: readonly Barrow[] = [{ x: 24, z: 40, dx: -1, dz: 0 }, { x: 24, z: -36, dx: -1, dz: 0 }, { x: -14, z: -76, dx: -1, dz: 0 }];
/** How high one is, and the stone front of it: how wide, how high and how deep, in metres. */
const MOUND = 3.9;
export const FRONT = { w: 5.2, h: 3.1, d: 1.7, cap: { high: 0.28, ahead: 0.275, behind: 0.075 } };
/** How high a step up one takes in passing, in metres: a barrow's front stops only those whose feet are lower than its top by more. */
const STEP = 0.5;
/** How wide the old road is, and the ground that was levelled for it, from its middle, in metres. */
const ROAD = 1.9;
const VERGE = 8;

/** Where the valley's floor and the road along it run, at each distance along it. */
const BED = [17, 61, 0];
const STRAYS = [11, 33, 1.1];
const bend = ([much, long, from]: number[], z: number) => much * Math.sin(z / long + from);
/** How far it goes aside beyond either end of the first valley, so that mountains close both: from and to how far along, and by how much. */
const ASIDE = { back: [180, 480, -125], on: [250, 560, 130] } as const;
const sway = (z: number) => {
	const [from, to, by] = z < 0 ? ASIDE.back : ASIDE.on;
	return by * smooth(from, to, Math.abs(z));
};
const bed = (z: number) => bend(BED, z) + sway(z);
export const road = (z: number) => bed(z) + bend(STRAYS, z);
/** How far a place is from the middle of the road, square to it, for a shader. */
export const astray = /* glsl */ `
float astray(vec2 at) {
	vec2 much = vec2(${[BED, STRAYS].map(([m]) => m.toFixed(3)).join()}), size = vec2(${[BED, STRAYS].map(([, l]) => l.toFixed(3)).join()}), turn = at.y / size + vec2(${[BED, STRAYS].map(([, , f]) => f.toFixed(3)).join()});
	vec3 aside = at.y < 0.0 ? vec3(${ASIDE.back.map((v) => v.toFixed(1)).join()}) : vec3(${ASIDE.on.map((v) => v.toFixed(1)).join()});
	float t = clamp((abs(at.y) - aside.x) / (aside.y - aside.x), 0.0, 1.0);
	float lean = dot(much / size, cos(turn)) + sign(at.y) * aside.z * 6.0 * t * (1.0 - t) / (aside.y - aside.x);
	return (at.x - dot(much, sin(turn)) - aside.z * t * t * (3.0 - 2.0 * t)) / sqrt(1.0 + lean * lean);
}`;

/** Which way the road runs, as a body is turned. */
const runs = (z: number) => Math.atan2(road(z + 0.5) - road(z - 0.5), 1);

/** Something on the ground that nothing goes through, `w` across and `d` along the way it is turned, from its middle, and from how high up to how high it is. */
interface Block {
	x: number;
	z: number;
	yaw: number;
	w: number;
	d: number;
	low: number;
	high: number;
	gate?: Prop;
	/** The barrow whose front it is or stands under: those on the front's top go over it. */
	front?: Barrow;
	/** The house of the village it is the whole of, which stands in the way only until its walls are known. */
	stead?: number;
}

/** The tollhouse, over the road: `x` and `z` are in the middle of the road. */
export const TOLL = { x: road(2), z: 2, yaw: runs(2) };
/** The house beside the road and the pier across from it, by how far from the middle of the road they begin and end, and how long they are along it. */
export const HOUSE = { from: 2.5, to: 6.9, d: 5.2, high: 5.9 };
export const PIER = { from: -3.7, to: -2.5, d: 3, high: 3.3 };
/** How high the room over the road is, from the pier up. */
export const ROOM = 2.1;

/** What is `off` metres to the side of a place on the road. */
const beside = ({ x, z, yaw }: typeof TOLL, off: number) => ({ x: x + Math.cos(yaw) * off, z: z - Math.sin(yaw) * off, yaw });

/** How far apart along the road the lamps are, how far from its middle, and how near a barrow's path or the tollhouse none stands. */
const LAMP = { each: 18, off: 2.6, clear: 5 };
/** Lamps in pairs along the road, as below ground: the two that face each other say that this is the road. Four more stand about each green. */
export const LAMPS: readonly { x: number; z: number; yaw: number }[] = Array.from({ length: 13 }, (_, i) => (i - 6) * LAMP.each)
	.filter((z) => [TOLL, ...BARROWS].every((o) => Math.abs(o.z - z) > LAMP.clear))
	.flatMap((z) => [-1, 1].map((side) => beside({ x: road(z), z, yaw: runs(z) }, side * LAMP.off)))
	.concat(GREENS.flatMap((g) => [0.7, 2.4, 3.9, 5.2].map((yaw) => ({ x: g.x + Math.sin(yaw) * (g.r + 2), z: g.z + Math.cos(yaw) * (g.r + 2), yaw }))));

/** Each house the Moore kit has, as `bake/houses.mjs` finds its walls in its own: their middle, how wide and deep, and how high it all is. */
export type House = keyof typeof PLANS;
type Box = { x: number; z: number; yaw: number; w: number; d: number };
/** Where a house stands, as it is set down: `x`, `z` and `yaw` place the model, `block` is all it covers and `walls` what stands in the way. */
export interface Stead {
	house: House;
	x: number;
	z: number;
	yaw: number;
	block: Box;
	walls: Box[];
}
/** How far from the middle of the road a house's near wall stands, in metres. */
const STEAD = 4;
/** The village up the road, and what stands further off: which house, how far along, which side, and how much further back than the rest. */
const VILLAGE: readonly [House, number, -1 | 1, number?][] = [
	['viking_longhouse_a', 207, 1, 51],
	['inn', 98, -1, 0],
	['blacksmith_a', 84, -1, 0],
	['merchants_house_half_timber_a', 71, -1, 1],
	['house_full_timber_a', 47, -1, 12],
	['peasant_house_small_a', 92, 1, 1],
	['peasant_house_medium_a', 115, -1, 0],
	['peasants_house_medium_b', 79, 1, 0],
	['peasants_house_large_a', 117, 1, 0],
	['peasants_house_large_b', 63, 1, 0],
	['viking_small_house_a', 133, 1, 0],
	['viking_medium_house_a', 131, -1, 0],
	// A farm by itself in the second valley. Saves know a house by its place here, so more go last.
	['viking_medium_house_a', -496, 1, 3],
	['viking_small_house_a', -523, -1, 2],
	['peasant_house_small_a', -530, 1, 6],
];
/** A house set back from the road on one side of it: turned to put its widest door to the road, or its long side along it if it has none. */
export function stead(house: House, z: number, side: -1 | 1, back = 0): Stead {
	const plan = PLANS[house];
	const r = runs(z);
	const door = [...plan.doors].sort((a, b) => b[4] - a[4])[0];
	const to = { x: -side * Math.cos(r), z: side * Math.sin(r) };
	const turns = [0, 1, 2, 3].map((q) => r + (q * Math.PI) / 2);
	const yaw = door
		? turns.reduce((best, yaw) => {
				const faces = (t: number) => (door[2] * Math.cos(t) + door[3] * Math.sin(t)) * to.x + (-door[2] * Math.sin(t) + door[3] * Math.cos(t)) * to.z;
				return faces(yaw) > faces(best) ? yaw : best;
			})
		: r + (plan.d > plan.w ? 0 : -Math.PI / 2) + (side > 0 ? Math.PI : 0);
	const across = Math.abs(Math.cos(yaw - r)) > 0.5 ? plan.w : plan.d;
	return set(house, beside({ x: road(z), z, yaw: r }, side * (STEAD + back + across / 2)), yaw);
}
/** A house with the middle of all it covers at a place. */
function set(house: House, at: { x: number; z: number }, yaw: number): Stead {
	const plan = PLANS[house];
	const [w, d] = [plan.w, plan.d];
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	const [x, z0] = [at.x - (plan.x * c + plan.z * n), at.z - (-plan.x * n + plan.z * c)];
	const walls = plan.boxes.map(([u, v, w, d]) => ({ x: x + u * c + v * n, z: z0 - u * n + v * c, yaw, w, d }));
	return { house, x, z: z0, yaw, block: { x: at.x, z: at.z, yaw, w, d }, walls };
}
export const HAMLET: readonly Stead[] = [...VILLAGE.map(([house, z, side, back]) => stead(house, z, side, back)), ...PLACED.map(({ house, x, z, yaw }) => set(house, { x, z }, yaw))];
/** Houses up the valley's side, about which rivers wear nothing, or they would cut off the way up. */
const UP = HAMLET.filter((_, i) => (VILLAGE[i]?.[3] ?? 0) > 40);
/** Each house's name for what is kept and shared of what is within it, which stays the same when more are built. */
export const STEADS: readonly string[] = [...VILLAGE.map(([house, z]) => `${house}@${z}`), ...PLACED.map(({ house, z }) => `${house}@${z}`)];

/** Where the altar is, beside the way to the first barrow. */
export const ALTAR = { x: 21.6, z: 36.2, yaw: 0, w: 0.8, high: 0.95 };

/** The door of each barrow, which stands across the way along x. */
export const GATES: readonly Prop[] = BARROWS.map((b, i) => ({ id: `gate ${i}`, kind: 'door', gate: true, turned: true, x: b.x + b.dx * HANGS, z: b.z }));
/** Whether one is shut, which is known once there is a dungeon behind it. */
export const shut = { gate: (_: Prop): boolean => false };
/** Those that are in the way now. */
const doors = (() => {
	let [was, all]: [number, readonly Block[]] = [0, []];
	return (): readonly Block[] => {
		let now = 0;
		for (let i = 0; i < GATES.length; i++) if (shut.gate(GATES[i])) now |= 1 << i;
		if (now !== was) [was, all] = [now, GATES.flatMap((g, i) => (now & (1 << i) ? [{ x: g.x, z: g.z, yaw: Math.PI / 2, w: OPEN.w, d: PROPS.door.w, low: -1, high: OPEN.h, gate: g, front: BARROWS[i] }] : []))];
		return all;
	};
})();

/** What comes out of an outcrop, as the profession's rows name the work. */
export type Ore = 'gather-coal' | 'gather-copper-ore' | 'gather-tin-ore' | 'gather-iron-ore' | 'gather-cobalt-ore' | 'gather-adamantine-ore' | 'gather-crystal-ore';
/** An outcrop of ore: its middle, the way its face looks, how wide, deep and high it is, in metres, and what it holds. */
export interface Outcrop {
	x: number;
	z: number;
	yaw: number;
	w: number;
	d: number;
	high: number;
	ore: Ore;
	/** Whether it stands in a rock wall. */
	walled?: true;
	/** Whether it is a boulder that came down to the foot of a slope. */
	fallen?: true;
	/** Whether it is in the wall of a cave, of the dungeon's own stone. */
	cave?: true;
}
/** Rock walls that hold ore: the foot of each, and the way it looks. The ground rises behind each and is near level before it, which a test holds them to; tin lies further off than coal and copper, and iron up by the pass. */
const WALLS: readonly (readonly [x: number, z: number, yaw: number, ore: Ore])[] = [
	[-53, 95.5, 1.96, 'gather-coal'],
	[-50, 128.5, 2.92, 'gather-copper-ore'],
	[-78.5, 100, 2.29, 'gather-coal'],
	[-60.5, 14.5, 1.33, 'gather-copper-ore'],
	[106, 31, -1.39, 'gather-coal'],
	[52, -77, -1.02, 'gather-copper-ore'],
	[-84.5, -105.5, 1.01, 'gather-tin-ore'],
	[-65, 245.5, -2.14, 'gather-tin-ore'],
	[53.5, 313, -3.03, 'gather-tin-ore'],
	[-14, 329.5, 2.14, 'gather-tin-ore'],
	[22, 346, -0.94, 'gather-tin-ore'],
	[-17, -285.5, -1, 'gather-iron-ore'],
	[-44, -285.5, 2.08, 'gather-iron-ore'],
	[35.5, -278, 2.24, 'gather-iron-ore'],
];
/** Boulders that hold ore, each at the foot of a slope beside the road: where, and the way its worked side looks. */
const LUMPS: typeof WALLS = [
	[-36, 112, 2.4, 'gather-coal'],
	[26, 124, -1.3, 'gather-coal'],
	[16, 152, -1.5, 'gather-copper-ore'],
	[-6, 170, 1.6, 'gather-coal'],
	[-4, 198, 1.9, 'gather-copper-ore'],
	[-42, -114, 1.3, 'gather-tin-ore'],
	[12, 232, -1.6, 'gather-tin-ore'],
	[-24, 304, 1.6, 'gather-tin-ore'],
	[-30, -268, 2, 'gather-iron-ore'],
];
/** How far the face of one stands out of its wall, and how far the rocks at its sides stop whoever walks beside it, in metres. */
const JUTS = 0.3;
export const FLANK = 0.75;
/** The outcrops of ore: one either side of the first barrow, near the village, for whoever is new to it, and the rest in the rock walls and in boulders below them. */
export const OUTCROPS: readonly Outcrop[] = [
	...([-1, 1] as const).map((s): Outcrop => {
		const [b, ahead, side] = [BARROWS[0], 1.1, s * 7.6];
		return { x: b.x + b.dx * ahead + b.dz * side, z: b.z + b.dz * ahead - b.dx * side, yaw: Math.atan2(b.dx - 0.45 * s * b.dz, b.dz + 0.45 * s * b.dx), w: 1.4, d: 0.9, high: 1.1, ore: s < 0 ? 'gather-coal' : 'gather-copper-ore' };
	}),
	...WALLS.map(([x, z, yaw, ore], i): Outcrop => {
		const [w, d, high] = [2.3 + 0.6 * chance(i, 0, 650), 3.2, 1.55 + 0.35 * chance(i, 1, 650)];
		return { x: x - Math.sin(yaw) * (d / 2 - JUTS), z: z - Math.cos(yaw) * (d / 2 - JUTS), yaw, w, d, high, ore, walled: true };
	}),
	...LUMPS.map(([x, z, yaw, ore], i): Outcrop => ({ x, z, yaw, w: 1.9 + 0.5 * chance(i, 2, 650), d: 1.6 + 0.4 * chance(i, 3, 650), high: 1.45 + 0.3 * chance(i, 4, 650), ore, fallen: true })),
];

/** The boulders that hold ore, as what stops whoever walks: as round as any other boulder, or feet would catch on corners that none can see. */
export const ROUNDED: readonly { x: number; y: number; z: number; r: number; tall: number }[] = OUTCROPS.filter((o) => o.fallen).map(({ x, z, w, d, high }) => ({ x, y: 0, z, r: (w + d) / 4, tall: (4 * high) / (w + d) }));

const BLOCKS: readonly Block[] = [
	{ ...ALTAR, d: ALTAR.w, low: -1 },
	...BARROWS.map((b) => ({ x: b.x - (b.dx * FRONT.d) / 2, z: b.z - (b.dz * FRONT.d) / 2, yaw: Math.atan2(b.dx, b.dz), w: FRONT.w, d: FRONT.d, low: -1, high: FRONT.h, front: b })),
	...BARROWS.flatMap((b) => jambs(b, Math.atan2(b.dx, b.dz), DEEP).map((j) => ({ ...j, yaw: Math.atan2(b.dx, b.dz), low: -1, high: OPEN.h + 0.4, front: b }))),
	...[HOUSE, PIER].map(({ from, to, d, high }) => ({ ...beside(TOLL, (from + to) / 2), w: to - from, d, low: -1, high })),
	{ ...beside(TOLL, (PIER.from + HOUSE.from) / 2), w: HOUSE.from - PIER.from, d: PIER.d, low: PIER.high, high: PIER.high + ROOM },
	...LAMPS.map((l) => ({ ...l, w: 0.4, d: 0.4, low: -1, high: 1.94 })),
	...TABLES.map((t) => ({ ...t, low: -1 })),
	...HAMLET.flatMap(({ house, walls }, stead) => walls.map((w) => ({ ...w, low: -1, high: PLANS[house].high, stead }))),
	...OUTCROPS.filter((o) => !o.fallen).map(({ x, z, yaw, w, d, high, walled }) => ({ x, z, yaw, w: walled ? w + 2 * FLANK : w, d, high, low: -1 })),
];

/** The lie of the land without what is small, which the road follows. */
const lie = (x: number, z: number) => roll(x, z, 74, 1) * 3.4 + Math.abs(z) * 0.012 + climb(z);

/** How far before a barrow's front a place is, and how far to the side. */
const from = ({ x, z, dx, dz }: Barrow, px: number, pz: number) => ({ out: (px - x) * dx + (pz - z) * dz, side: Math.abs((px - x) * dz - (pz - z) * dx) });

/** How high the ground is, in metres. */
export function height(x: number, z: number): number {
	const own = wild(x, z);
	let high = z > PADS.from && z < PADS.to ? padded(own, x, z) : own;
	for (const b of BARROWS) {
		const { out, side } = from(b, x, z);
		if (Math.abs(out) > 18 || side > 14) continue;
		const level = (1 - smooth(4, 13, side)) * (1 - smooth(6, 17, Math.abs(out)));
		high += (lie(b.x, b.z) - high) * level + MOUND * smooth(0, CELL, -out) * (1 - smooth(2.6, 12, side)) * (1 - smooth(6, 17, -out));
	}
	const [x0, z0] = [x - TOLL.x, z - TOLL.z];
	const [across, along] = [x0 * Math.cos(TOLL.yaw) - z0 * Math.sin(TOLL.yaw), x0 * Math.sin(TOLL.yaw) + z0 * Math.cos(TOLL.yaw)];
	const level = (1 - smooth(8, 15, Math.abs(across))) * (1 - smooth(4, 13, Math.abs(along)));
	if (level) return high + (lie(TOLL.x, TOLL.z) - 0.12 - high) * level;
	const off = shore(x, z);
	return off < TARN.bank ? high + (tarn() + TARN.rim - (TARN.deep + TARN.rim) * smooth(0, TARN.shelves, -off) - high) * (1 - smooth(1.5, TARN.bank, off)) : high;
}

/** The water in the second valley: its middle, how far out it goes along x and z, how deep it is, over how much its bed goes down, how high its bank stands over it and how far that is levelled, in metres. Nowhere is it too deep to wade. */
export const TARN = { x: -66, z: -600, wide: 21, long: 29, deep: 0.95, shelves: 11, rim: 0.22, bank: 15 } as const;
/** How far outside its bank a place is, in metres, and less than none within. */
export function shore(x: number, z: number): number {
	const [dx, dz] = [x - TARN.x, z - TARN.z];
	if (Math.abs(dx) > 70 || Math.abs(dz) > 70) return Infinity;
	return (Math.hypot(dx / TARN.wide, dz / TARN.long) - 1) * TARN.wide + roll(x, z, 13, 71) * 2.6;
}
let still = NaN;
/** How high its water stands. */
export const tarn = (): number => (still === still ? still : (still = wild(TARN.x, TARN.z) - TARN.rim));
/** How deep the water is at a place, in metres. */
export const flooded = (x: number, z: number): number => (shore(x, z) < 0 ? Math.max(0, tarn() - height(x, z)) : 0);

/** How thick the beds of stone are that the mountains break along, in metres, and over how much of one the ground goes up to the next. */
const BEDS = { thick: 13, sheer: 0.56 } as const;
/** How far about a house the ground is levelled for it, and how far beyond that it comes back to its own lie, in metres. */
const PAD = 3;
const BANK = 8;
/** Where the hamlet's plot is, and how wide it is dug each way, in metres. */
export const TILTH = { x: 19, z: 102.6, w: 5.2, d: 3.7 };
/** The level each house's ground is brought to, and after them the plot's, and how far along the road any of it reaches. */
const PADS = (() => {
	const all = [...HAMLET.map((h) => h.block), { ...TILTH, yaw: 0 }].map((b) => {
		const [c, n] = [Math.cos(b.yaw), Math.sin(b.yaw)];
		const under: number[] = [];
		for (let u = -0.5; u <= 0.5; u += 0.125) for (let v = -0.5; v <= 0.5; v += 0.125) under.push(wild(b.x + u * b.w * c + v * b.d * n, b.z - u * b.w * n + v * b.d * c));
		return { ...b, c, n, level: under.reduce((a, h) => a + h, 0) / under.length, reach: Math.hypot(b.w, b.d) / 2 + PAD + BANK };
	});
	return { all, from: Math.min(...all.map((p) => p.z - p.reach)), to: Math.max(...all.map((p) => p.z + p.reach)) };
})();
/** The ground brought to the level of each house near, and between two from the one's to the other's. */
function padded(high: number, x: number, z: number): number {
	let [own, all, sum] = [1, 0, 0];
	for (const p of PADS.all) {
		const [dx, dz] = [x - p.x, z - p.z];
		if (Math.abs(dz) > p.reach || Math.abs(dx) > p.reach) continue;
		const [u, v] = [dx * p.c - dz * p.n, dx * p.n + dz * p.c];
		const far = Math.hypot(Math.max(0, Math.abs(u) - p.w / 2), Math.max(0, Math.abs(v) - p.d / 2));
		const k = 1 - smooth(PAD, PAD + BANK, far);
		if (k <= 0) continue;
		// Right at a house only its own level counts.
		const much = k / (far ** 4 + 1e-6);
		own *= 1 - k;
		all += much;
		sum += much * p.level;
	}
	return all ? high + (sum / all - high) * (1 - own) : high;
}
/** How high over its levelled ground a house's stone stands, in metres. */
const PLINTH = 0.3;
/** How high the floor of each house of the village is. */
export const floor = (i: number): number => PADS.all[i].level + PLINTH - PLANS[HAMLET[i].house].ground;

/** How far the valley's walls stand out at a place, in metres: round buttresses, with sharp gullies between that come down to the foot. */
function juts(x: number, z: number, by: number): number {
	// Finer or sharper than this and the ground's cells would break them into teeth.
	return (Math.hypot(roll(x, z, 38, 86), 0.07) * 27 + Math.hypot(roll(x, z, 19, 87), 0.1) * 7 - 10) * smooth(16, 40, by);
}

/** How much the valley's walls are broken there, 0 to 1: less where they close in, and least where the road goes aslant between them, which are steep as they are. */
function eased(z: number): number {
	return (1 - 0.6 * smooth(82, 190, Math.abs(z))) * (1 - smooth(0.25, 0.7, Math.abs(road(z + 4) - road(z - 4)) / 8));
}

/** The land before rivers wear it: how high it lies without its mountains, how much of those rise there, how much of it is worn, and how much it is a valley's side, each of the last three 0 to 1. */
export function lies(x: number, z: number): { low: number; rises: number; wild: number; side: number } {
	const off = Math.abs(x - bed(z));
	const by = Math.abs(x - road(z));
	// The road goes out through a gap at either end.
	const open = vale(z);
	const shut = smooth(82, 190, Math.abs(z)) * (1 - open);
	const jut = juts(x, z, by) * eased(z);
	const side = Math.max(smooth(30 + VALE.wider[0] * open, 132 + VALE.wider[1] * open, off + roll(x, z, 46, 2) * 11 + jut), shut * smooth(9, 60, by + jut));
	const far = smooth(120, 420, Math.hypot(x, z));
	const crest = 1 - Math.abs(roll(x, z, 92, 3));
	// The hills about the valley give way to mountains behind them.
	const rises = Math.max(smooth(130 + VALE.wider[1] * open, 400 + VALE.wider[1] * open, off), smooth(190, 330, Math.abs(z)) * (1 - open) * smooth(30, 270, by));
	const free = Math.max(smooth(62 + 50 * open, 120 + 60 * open, off), smooth(150, 230, Math.abs(z)) * (1 - open) * smooth(24, 80, by));
	const wild = UP.reduce((least, h) => Math.min(least, free * smooth(55, 105, Math.hypot(x - h.x, z - h.z))), free);
	return { low: lie(x, z) + side * (25 + crest * 22 + far * crest * 46) * (1 - rises * 0.75), rises, wild, side };
}

/** A slope `high` up broken along its beds, `much` of the way: sheer steps with ledges between, which run out where gullies come down through them. */
function bedded(x: number, z: number, high: number, much: number): number {
	const firm = much * smooth(-0.3, 0.12, roll(x, z, 37, 81));
	if (firm <= 0) return high;
	// They dip and bend, and each is broken back unevenly along its edge.
	const lie = high + roll(x, z, 120, 82) * 16 + roll(x, z, 23, 83) * 5;
	const up = lie / BEDS.thick;
	const part = up - Math.floor(up);
	const own = 0.55 + 0.45 * chance(Math.floor(up), 0, 85);
	return high + (0.14 * part + 0.86 * smooth(0.5 - BEDS.sheer / 2, 0.5 + BEDS.sheer / 2, part) - part) * BEDS.thick * firm * own;
}

function wild(x: number, z: number): number {
	const { low, rises, wild: worn, side } = lies(x, z);
	const by = Math.abs(x - road(z));
	const crag = 1 - Math.abs(roll(x, z, 31, 4));
	// Past where rivers were worked out the mountains are only noise.
	const known = 1 - smooth(AWAY - 220, AWAY - 24, Math.max(Math.abs(x), Math.abs(z)));
	const own = known < 1 && rises ? low + rises * mountains(x, z) : low;
	const high = known && worn ? own + (range(x, z) - own) * known * smooth(0, 0.85, worn) : own;
	// Crags smaller than what rivers were worked out for.
	const broken = rises && smooth(0.05, 0.6, rises) * (crest(x, z, 27, 116, 3) * 6 + crest(x, z, 11, 119, 3) * 2.2);
	const slope = Math.max(smooth(0.06, 0.3, side) * (1 - 0.75 * smooth(0.85, 1, side)) * eased(z), 0.75 * smooth(0.05, 0.4, rises));
	const rough = (slope > 0 ? bedded(x, z, high + broken + side * crag * 7, slope) : high + broken) + roll(x, z, 17, 5) * (0.5 + side * 1.6) + roll(x, z, 6, 6) * 0.22;
	const level = 1 - smooth(ROAD * 0.8, VERGE, by);
	return rough + (lie(road(z), z) + side * 4 - 0.12 - rough) * level;
}

/** One tree: where it stands, how it is turned, which of `KINDS` it is and how large. */
export interface Tree {
	x: number;
	y: number;
	z: number;
	yaw: number;
	kind: number;
	size: number;
	/** How far its leaves have turned, 0 to 1, and a number of its own. */
	turned: number;
	own: number;
	/** Its `span` of the sun's path, once that is worked out. */
	from: number;
	to: number;
	/** How much lower the ground is drawn under it at its coarsest, which it goes down by far off so as never to float. */
	sunk: number;
}
/** How far from the road, a barrow, the tollhouse and the altar none grows, in metres: a road is walked down rather than under. */
const KEEPS = { road: 6.5, barrow: 13, toll: 13, altar: 7 };
/** The same for bushes, which are tried nearer to each other and not so far out. */
const LOW = { road: 4.4, barrow: 8.5, toll: 10, altar: 4, each: 3.6, out: 240, size: 0.58 };
/** How far apart they are tried, how far out, and how steep a slope they stand on, as the height of its normal. */
const PLOT = { each: 6, out: 498, steep: 0.76 };
/** How much larger a tree stands than it was grown: with its stages, from 7 m young to 23 m old. */
export const TALL = 1.15;
/** How far off trees and bushes are drawn, square about the player: short of where they are planted, however far the player is from the centre they were planted about. */
export const REACHES = { trees: PLOT.out - STRIDE, bushes: LOW.out - STRIDE, branches: 90 };
/** How much sooner an ash's leaves turn than other trees', which is how one is told from an elm. */
const GOLDEN = 0.34;
const DEAD = KINDS.findIndex((k) => k.dead);
const PINES = KINDS.findIndex((k) => k.build === 'pine');
const BUSHES = KINDS.flatMap((k, i) => (k.build === 'bush' ? [i] : []));

/** How high the ground is as it is drawn in cells `cell` metres long. */
function flat(x: number, z: number, cell: number): number {
	const [i, j] = [Math.floor(x / cell) * cell, Math.floor(z / cell) * cell];
	const [a, b] = [(x - i) / cell, (z - j) / cell];
	const [k, l] = [height(i + cell, j), height(i, j + cell)];
	if (a + b < 1) {
		const o = height(i, j);
		return o + (k - o) * a + (l - o) * b;
	}
	const o = height(i + cell, j + cell);
	return o + (l - o) * (1 - a) + (k - o) * (1 - b);
}

/** How much lower the ground is drawn at a place at its coarsest than at its finest, in metres. */
export const below = (x: number, z: number): number => flat(x, z, CELL) - Math.min(...[CELL, ...RINGS.map(([, cell]) => cell)].map((cell) => flat(x, z, cell)));

/** Every tree in the valley, made once: groves on its slopes, and here and there one alone. */
let grown: Tree[] | null = null;
export const woods = (): Tree[] => (grown ??= planted());
/** Has the trees be those planted about another centre, worked out elsewhere. */
export function replant(trees: Tree[]): void {
	grown = trees;
	trunks(trees);
}

/** Where groves are, about 0.1 at their edge, and how many of the spots trees are tried at in one have a tree. */
const groves = (x: number, z: number) => roll(x, z, 88, 43) * 0.65 + roll(x, z, 31, 44) * 0.35;
const dense = (x: number, z: number, grove: number) => smooth(0.08, 0.42, grove) * (1 - 0.45 * smooth(200, 420, Math.abs(x - road(z))));
/** How wooded the land looks from far off, 0 to 1. */
export const wooded = (x: number, z: number, y = height(x, z)): number => dense(x, z, groves(x, z)) * growing(x, z, y) * smooth(5, 14, Math.abs(x - road(z))) * smooth(0, 6, shore(x, z));

/** Whether a place is off the road and out of the way of what is built, and not too steep or trodden for what grows. */
const clear = (x: number, z: number, keeps: typeof KEEPS): boolean =>
	Math.abs(x - road(z)) > keeps.road && BARROWS.every((b) => Math.hypot(b.x - x, b.z - z) > keeps.barrow) && Math.hypot(TOLL.x - x, TOLL.z - z) > keeps.toll && Math.hypot(ALTAR.x - x, ALTAR.z - z) > keeps.altar && worn(x, z) > 4 && normal(x, z, 2).y > PLOT.steep && !crags({ x, z }, CRAG.most + 1).some((b) => Math.hypot(b.x - x, b.z - z) < b.r + 1);
/** The tree of one plot, if there is one. */
function sprung(i: number, j: number): { x: number; z: number; kind: number } | null {
	const [x, z] = [(i + (chance(i, j, 41) - 0.5) * 0.85) * PLOT.each, (j + (chance(i, j, 42) - 0.5) * 0.85) * PLOT.each];
	const grove = groves(x, z);
	const much = 0.012 + 0.5 * dense(x, z, grove);
	const pick = chance(i, j, 40);
	if (pick > much || pick > much * growing(x, z, height(x, z)) || !clear(x, z, KEEPS)) return null;
	const which = chance(i, j, 49);
	// Great ones stand alone or within a grove, and young ones about its edge.
	const heart = smooth(0.2, 0.55, grove);
	// Pines take over up the slopes, and have some groves below to themselves.
	const cold = Math.max(smooth(34, 74, height(x, z) + roll(x, z, 60, 53) * 22), 0.85 * smooth(0.18, 0.4, roll(x, z, 130, 54)));
	const kind = which < 0.04 ? DEAD : chance(i, j, 52) < cold ? PINES + (i + j & 1) : which < 0.2 + heart * 0.2 || grove < 0 ? Math.floor(chance(i, j, 50) * 2) : which < 0.75 ? 2 + (i & 1) : 4;
	// The oldest in the hearts of groves, and few of them out of one.
	const stage = Math.min(STAGES.length - 1, Math.max(0, Math.floor(heart * 1.5 + chance(i, j, 51) * 1.6 - 0.2)));
	return { x, z, kind: aged(kind, stage) };
}

export function planted(at = centre): Tree[] {
	const all: Tree[] = [];
	const add = (x: number, z: number, kind: number, i: number, j: number, large = TALL) => {
		const [own, size] = [chance(i, j, 45), large * (0.82 + chance(i, j, 46) * 0.42)];
		all.push({ x, y: flat(x, z, CELL), z, yaw: chance(i, j, 47) * 6.28, kind, size, turned: 0.16 + (KINDS[kind].ash ? GOLDEN : 0) + roll(x, z, 70, 48) * 0.3 + (own - 0.5) * 0.34, own, from: UPS, to: DOWNS, sunk: below(x, z) });
	};
	// A dead one stands by each barrow, on whichever side is clear.
	BARROWS.forEach((b, i) => {
		const clear = [8.5, -8.5].map((side) => ({ x: b.x + b.dx * 2.5 + b.dz * side, z: b.z + b.dz * 2.5 + b.dx * side })).find(({ x, z }) => Math.abs(x - road(z)) > KEEPS.road && Math.hypot(ALTAR.x - x, ALTAR.z - z) > KEEPS.altar / 2);
		if (clear && Math.max(Math.abs(clear.x - at.x), Math.abs(clear.z - at.z)) < PLOT.out) add(clear.x, clear.z, DEAD, i, 900);
	});
	const n = Math.floor(PLOT.out / PLOT.each);
	const [pi, pj] = [Math.round(at.x / PLOT.each), Math.round(at.z / PLOT.each)];
	for (let j = pj - n; j <= pj + n; j++)
		for (let i = pi - n; i <= pi + n; i++) {
			const t = sprung(i, j);
			if (t) add(t.x, t.z, t.kind, i, j);
		}
	// Bushes: in thickets on the valley's floor, and where groves end.
	const m = Math.floor(LOW.out / LOW.each);
	const [bi, bj] = [Math.round(at.x / LOW.each), Math.round(at.z / LOW.each)];
	for (let j = bj - m; j <= bj + m; j++)
		for (let i = bi - m; i <= bi + m; i++) {
			const [x, z] = [(i + (chance(i, j, 61) - 0.5) * 0.9) * LOW.each, (j + (chance(i, j, 62) - 0.5) * 0.9) * LOW.each];
			const grove = groves(x, z);
			const thicket = smooth(0.34, 0.6, roll(x, z, 15, 63) * 0.75 + roll(x, z, 47, 64) * 0.5);
			const much = 0.004 + 0.48 * thicket * (1 - 0.6 * smooth(40, 130, Math.abs(x - road(z)))) + 0.05 * smooth(-0.1, 0.1, grove) * (1 - smooth(0.2, 0.4, grove));
			if (chance(i, j, 60) > much * growing(x, z, height(x, z)) || !clear(x, z, LOW)) continue;
			add(x, z, BUSHES[Math.floor(chance(i, j, 65) * BUSHES.length)], i + 2000, j, LOW.size);
		}
	return all;
}

/** The land that is looked over for crowns from above: how far out, how many texels, and how high crowns are, in metres. */
export const CROWNS = { out: 256, n: 1024, high: 8 * TALL };
/** How much of the sky crowns hide from each place, row by row. */
export function crowns(wide: readonly number[], trees = woods(), at = centre): Uint8Array {
	const { out, n } = CROWNS;
	const all = new Uint8Array(n * n);
	const texel = (out * 2) / n;
	for (const t of trees) {
		if (KINDS[t.kind].build === 'bush') continue;
		const r = wide[t.kind] * t.size;
		const [cx, cz, reach] = [(t.x - at.x + out) / texel, (t.z - at.z + out) / texel, Math.ceil(r / texel)];
		for (let j = Math.max(0, Math.floor(cz - reach)); j <= Math.min(n - 1, cz + reach); j++)
			for (let i = Math.max(0, Math.floor(cx - reach)); i <= Math.min(n - 1, cx + reach); i++) {
				const far = Math.hypot(i + 0.5 - cx, j + 0.5 - cz) / (r / texel) + (chance((i + at.x / texel) >> 1, (j + at.z / texel) >> 1, 51) - 0.5) * 0.35;
				const k = j * n + i;
				all[k] = Math.max(all[k], 255 * (1 - smooth(0.55, 1.05, far)));
			}
	}
	// What is read past its rim is the rim: a crown there would shade a stripe over all the land beyond.
	for (let i = 0; i < n; i++) all[i] = all[(n - 1) * n + i] = all[i * n] = all[i * n + n - 1] = 0;
	return all;
}

/** A boulder on the mountains: where, how high its foot stands, how far out from its middle it stops whoever walks, in metres, how it is turned, and a number of its own. */
export interface Boulder {
	x: number;
	y: number;
	z: number;
	r: number;
	yaw: number;
	own: number;
	/** How much higher it is than a boulder as wide: 1, or more for a block of a crag. */
	tall: number;
	/** How the ground leans under it, along x and z. */
	nx: number;
	nz: number;
	/** Its `span` of the sun's path, how much lower the ground is drawn under it at its coarsest, once those are worked out. */
	from: number;
	to: number;
	sunk: number;
}
/** Boulders are tried for this far apart and out to this far about the centre, and how large the least and the largest is and how far each keeps from the road, in metres. */
const FALLEN = { each: 8, out: 500, least: 0.55, most: 2.5, road: 14 };
const fell = new Map<number, Boulder | null>();
/** How far a stone `r` wide is sunk, as the ground falls away beside it and it would hang over that. */
function overhung(x: number, z: number, r: number, leans: { x: number; y: number; z: number }): number {
	const y = flat(x, z, CELL);
	const falls = ([dx, dz]: number[]) => y - ((leans.x * dx + leans.z * dz) / leans.y) * r - flat(x + dx * r, z + dz * r, CELL);
	return Math.min(r * 0.6, Math.max(0, ...[[1, 0], [-1, 0], [0, 1], [0, -1]].map(falls)));
}
/** The boulder of one plot, if there is one. It comes of the plot alone, so that the game and its server have the same. */
function boulder(i: number, j: number): Boulder | null {
	const k = square(i, j);
	const had = fell.get(k);
	if (had !== undefined) return had;
	if (fell.size > 1 << 17) fell.clear();
	const [x, z] = [(i + 0.5 + (chance(i, j, 131) - 0.5) * 0.7) * FALLEN.each, (j + 0.5 + (chance(i, j, 132) - 0.5) * 0.7) * FALLEN.each];
	const pick = chance(i, j, 133);
	const made = (): Boulder | null => {
		if (pick > 0.62 || Math.abs(x - road(z)) < FALLEN.road) return null;
		const { wild } = lies(x, z);
		const much = 0.62 * smooth(0.35, 0.8, wild) * (0.12 + 0.88 * smooth(-0.15, 0.5, roll(x, z, 57, 134)));
		if (pick > much || shore(x, z) < 6) return null;
		const y = flat(x, z, CELL);
		// They come to rest where it is not too steep, most of them at the foot of what is.
		const leans = normal(x, z, 4);
		const foot = (height(x - 16, z) + height(x + 16, z) + height(x, z - 16) + height(x, z + 16)) / 4 - y;
		if (pick > much * smooth(0.62, 0.72, leans.y) * (0.25 + 0.75 * smooth(-1, 3.5, foot))) return null;
		const r = FALLEN.least + (FALLEN.most - FALLEN.least) * chance(i, j, 135) ** 2.6;
		const sinks = overhung(x, z, r, leans);
		return { x, y: y - sinks, z, r, yaw: chance(i, j, 136) * 6.28, own: chance(i, j, 137), tall: 1, nx: leans.x, nz: leans.z, from: UPS, to: DOWNS, sunk: 0 };
	};
	const found = made();
	fell.set(k, found);
	return found;
}
/** Crags are tried for this far apart, have so many blocks in a row, the least and the largest so wide, and reach no further than this from their middle, in metres. */
const CRAG = { each: 36, blocks: [4, 7], least: 1.5, most: 4.4, reach: 15, road: 26 };
const stuck = new Map<number, Boulder[]>();
/** The blocks of the crag of one plot, if there is one: a row of them that lean one way, as a bed of rock does that the slope was worn off. Each stops whoever walks by itself. */
function crag(i: number, j: number): Boulder[] {
	const k = square(i, j);
	const had = stuck.get(k);
	if (had) return had;
	if (stuck.size > 1 << 14) stuck.clear();
	const made = (): Boulder[] => {
		const [mx, mz] = [(i + 0.5 + (chance(i, j, 141) - 0.5) * 0.6) * CRAG.each, (j + 0.5 + (chance(i, j, 142) - 0.5) * 0.6) * CRAG.each];
		if (Math.abs(mx - road(mz)) < CRAG.road || shore(mx, mz) < CRAG.reach + 6) return [];
		const leans = normal(mx, mz, 6);
		// They stand out of shoulders and ridges, where what was softer is gone, and not out of hollows.
		const stands = height(mx, mz) - (height(mx - 14, mz) + height(mx + 14, mz) + height(mx, mz - 14) + height(mx, mz + 14)) / 4;
		if (chance(i, j, 143) > 0.75 * smooth(0.5, 0.9, lies(mx, mz).wild) * smooth(0.56, 0.66, leans.y) * smooth(-2, 1.5, stands)) return [];
		const n = CRAG.blocks[0] + Math.floor(chance(i, j, 144) * (CRAG.blocks[1] - CRAG.blocks[0] + 1));
		const way = Math.atan2(leans.x, -leans.z) + (chance(i, j, 145) - 0.5) * 1.2;
		const large = 0.6 + 0.4 * chance(i, j, 146);
		const all: Boulder[] = [];
		let on = 0;
		for (let b = 0; b < n; b++) {
			const own = (salt: number) => chance(i * 8 + b, j, salt);
			const middle = 1 - Math.abs((b + 0.5) / n - 0.5) * 2;
			const r = Math.max(CRAG.least, CRAG.most * large * (0.45 + 0.55 * middle) * (0.8 + 0.3 * own(147)));
			on += b ? r * 0.6 : 0;
			all.push({ x: on, y: 0, z: (own(148) - 0.5) * r * 0.7, r, yaw: way + (own(149) - 0.5) * 0.5, own: own(150), tall: 1.05 + 0.6 * middle * own(151) + 0.25 * own(152), nx: 0, nz: 0, from: UPS, to: DOWNS, sunk: 0 });
			on += r * 0.6;
		}
		const [c, d] = [Math.cos(way), Math.sin(way)];
		return all.map((b) => {
			const [u, v] = [b.x - (on - all[0].r * 0.6) / 2, b.z];
			const [x, z] = [mx + u * c - v * d, mz + u * d + v * c];
			const under = normal(x, z, 4);
			return { ...b, x, z, y: flat(x, z, CELL) - overhung(x, z, b.r, under), nx: under.x * 0.4, nz: under.z * 0.4 };
		});
	};
	const found = made();
	stuck.set(k, found);
	return found;
}
/** The blocks of crags no further than `out` from a place along x and z. */
function crags(at: { x: number; z: number }, out: number): Boulder[] {
	const plot = (v: number) => Math.floor(v / CRAG.each);
	const all: Boulder[] = [];
	for (let j = plot(at.z - out - CRAG.reach); j <= plot(at.z + out + CRAG.reach); j++)
		for (let i = plot(at.x - out - CRAG.reach); i <= plot(at.x + out + CRAG.reach); i++)
			for (const b of crag(i, j)) if (Math.max(Math.abs(b.x - at.x), Math.abs(b.z - at.z)) <= out) all.push(b);
	return all;
}
/** What lies in the woods is tried for this far apart, in metres, so many times in each plot until it fits between the trees. */
const DOWN = { each: 9, steep: 0.88, reach: 4.5, tries: 5 };
interface Downed {
	log: Tree;
	rounds: { x: number; z: number; r: number; y: number; tall: number }[];
}
const downed = new Map<number, Downed | null>();
/** The log or the stump of one plot, if there is one. It comes of the plot alone, as a boulder does, and lies clear of what stands. */
function down(i: number, j: number): Downed | null {
	const k = square(i, j);
	const had = downed.get(k);
	if (had !== undefined) return had;
	if (downed.size > 1 << 16) downed.clear();
	const made = (salt: number): Downed | null => {
		const [x, z] = [(i + 0.5 + (chance(i, j, 161 + salt) - 0.5) * 0.8) * DOWN.each, (j + 0.5 + (chance(i, j, 162 + salt) - 0.5) * 0.8) * DOWN.each];
		const much = 0.006 + 0.7 * dense(x, z, groves(x, z));
		const pick = chance(i, j, 160);
		if (pick > much || pick > much * growing(x, z, height(x, z)) || !clear(x, z, KEEPS)) return null;
		const leans = normal(x, z, 2);
		if (leans.y < DOWN.steep) return null;
		const [kind, own] = [Math.floor(chance(i, j, 164 + salt) * LOGS.length), chance(i, j, 165 + salt)];
		const size = 0.85 + chance(i, j, 166 + salt) * 0.4;
		// It has come to rest across the slope.
		const yaw = Math.hypot(leans.x, leans.z) > 0.04 ? Math.atan2(-leans.x, -leans.z) + (own - 0.5) * 0.7 + (own < 0.5 ? Math.PI : 0) : own * 6.28;
		const all = rounds(LOGS[kind]).map(({ off, r, top }) => ({ x: x + Math.cos(yaw) * off * size, z: z - Math.sin(yaw) * off * size, r: r * size, y: 0, tall: top / (r * TOP) }));
		const wide = (boleOf ??= KINDS.map(bole));
		const [pi, pj, n] = [Math.round(x / PLOT.each), Math.round(z / PLOT.each), Math.ceil((DOWN.reach + PLOT.each / 2) / PLOT.each)];
		for (let dj = -n; dj <= n; dj++)
			for (let di = -n; di <= n; di++) {
				const t = sprung(pi + di, pj + dj);
				if (t && all.some((r) => Math.hypot(r.x - t.x, r.z - t.z) < r.r + wide[t.kind] * TALL * 1.24 + 0.7)) return null;
			}
		if (all.some((r) => rocky(r.x, r.z) < r.r + 0.3 || !clear(r.x, r.z, KEEPS))) return null;
		return { log: { x, y: flat(x, z, CELL), z, yaw, kind: KINDS.length + kind, size, turned: 0, own, from: UPS, to: DOWNS, sunk: below(x, z) }, rounds: all };
	};
	let found: Downed | null = null;
	for (let n = 0; n < DOWN.tries && !found; n++) found = made(n * 10);
	downed.set(k, found);
	return found;
}
/** What lies in the plots within `out` of a place along x and z. */
function lying(at: { x: number; z: number }, out: number): Downed[] {
	const plot = (v: number) => Math.floor(v / DOWN.each);
	const all: Downed[] = [];
	for (let j = plot(at.z - out); j <= plot(at.z + out); j++)
		for (let i = plot(at.x - out); i <= plot(at.x + out); i++) {
			const d = down(i, j);
			if (d) all.push(d);
		}
	return all;
}
/** Every log and stump within `out` of a place along x and z, as trees whose kinds go on from `KINDS` with those of `LOGS`. */
export const logs = (at = centre, out: number = LOW.out): Tree[] => lying(at, out).map((d) => d.log);
/** Branches that came down under trees, whose kinds go on from those of `LOGS`. */
export function branches(at = centre): Tree[] {
	const [each, out, all]: [number, number, Tree[]] = [3.4, REACHES.branches + STRIDE, []];
	for (let j = Math.ceil((at.z - out) / each); j <= (at.z + out) / each; j++)
		for (let i = Math.ceil((at.x - out) / each); i <= (at.x + out) / each; i++) {
			const [x, z] = [(i + chance(i, j, 231) * 0.9) * each, (j + chance(i, j, 232) * 0.9) * each];
			if (chance(i, j, 233) > 0.34 * dense(x, z, groves(x, z)) * growing(x, z, height(x, z)) || !clear(x, z, LOW) || stony(x, z) < 0.6) continue;
			const own = chance(i, j, 234);
			all.push({ x, y: flat(x, z, CELL), z, yaw: chance(i, j, 235) * 6.28, kind: KINDS.length + LOGS.length + Math.floor(chance(i, j, 236) * BRANCHES.length), size: 0.8 + own * 0.5, turned: 0, own, from: UPS, to: DOWNS, sunk: below(x, z) });
		}
	return all;
}
/** The rounds by which they stop whoever walks. */
export const logged = (at: { x: number; z: number }, out: number): Downed['rounds'] => lying(at, out + DOWN.reach).flatMap((d) => d.rounds).filter((r) => Math.max(Math.abs(r.x - at.x), Math.abs(r.z - at.z)) <= out);

/** How far a place is from the nearest boulder, block of a crag or log, less than none inside one, in metres: none further off than a square is told. */
export function stony(x: number, z: number): number {
	return logged({ x, z }, FALLEN.each).reduce((near, r) => Math.min(near, Math.hypot(r.x - x, r.z - z) - r.r), rocky(x, z));
}
/** The same of boulders and crags alone. */
function rocky(x: number, z: number): number {
	const [i, j] = [Math.floor(x / FALLEN.each), Math.floor(z / FALLEN.each)];
	let near = Infinity;
	for (let dj = -1; dj <= 1; dj++)
		for (let di = -1; di <= 1; di++) {
			const b = boulder(i + di, j + dj);
			if (b) near = Math.min(near, Math.hypot(b.x - x, b.z - z) - b.r);
		}
	for (const b of [...crags({ x, z }, FALLEN.each), ...ROUNDED]) near = Math.min(near, Math.hypot(b.x - x, b.z - z) - b.r);
	return near;
}
/** Every boulder and block of a crag within `out` of a place along x and z. */
export function boulders(at = centre, out: number = FALLEN.out): Boulder[] {
	const all = crags(at, out);
	const plot = (v: number) => Math.floor(v / FALLEN.each);
	for (let j = plot(at.z - out); j <= plot(at.z + out); j++)
		for (let i = plot(at.x - out); i <= plot(at.x + out); i++) {
			const b = boulder(i, j);
			if (b && Math.max(Math.abs(b.x - at.x), Math.abs(b.z - at.z)) <= out) all.push(b);
		}
	return all;
}

/** The trees and boulders near a place, by squares this wide, in metres. */
const SQUARE = 8;
const boles = new Map<number, { x: number; z: number; r: number }[]>();
const stood = new Set<string>();
const square = (i: number, j: number) => (j + 50000) * 100000 + i;
/** How wide each kind's trunk is, once that is worked out. */
let boleOf: number[] | null = null;
/** Has the trunks of these trees stand in the way, with all that already do. */
function trunks(trees: readonly Tree[]): void {
	const wide = (boleOf ??= KINDS.map(bole));
	for (const t of trees) {
		// Bushes are gone through.
		if (KINDS[t.kind].build === 'bush' || stood.has(`${t.x},${t.z}`)) continue;
		stood.add(`${t.x},${t.z}`);
		touching.clear();
		const k = square(Math.floor(t.x / SQUARE), Math.floor(t.z / SQUARE));
		boles.set(k, [...(boles.get(k) ?? []), { x: t.x, z: t.z, r: wide[t.kind] * t.size }]);
	}
}
const boled = (x: number, z: number): { x: number; z: number; r: number; y?: number; tall?: number }[] => {
	if (!stood.size) trunks(woods());
	const [i, j] = [Math.floor(x / SQUARE), Math.floor(z / SQUARE)];
	const all: ReturnType<typeof boled> = [];
	for (const dj of [-1, 0, 1])
		for (const di of [-1, 0, 1]) {
			all.push(...(boles.get(square(i + di, j + dj)) ?? []));
			// Plots of boulders are as wide as these squares.
			const b = boulder(i + di, j + dj);
			if (b) all.push(b);
		}
	for (const b of ROUNDED) if (Math.max(Math.abs(b.x - x), Math.abs(b.z - z)) <= SQUARE * 1.5) all.push(b);
	return all.concat(crags({ x, z }, SQUARE * 1.5), logged({ x, z }, SQUARE * 1.5));
};

/** What of that one no wider than `WALKER` may come up against from anywhere in a square `NIGH` wide, though blocks of a crag that lie over each other push it `THROWN` on the way, by those squares. */
const touching = new Map<number, ReturnType<typeof boled>>();
const [NIGH, WALKER, THROWN] = [2, 1, 9];
function nigh(x: number, z: number, r: number): ReturnType<typeof boled> {
	if (r > WALKER) return boled(x, z);
	const [i, j] = [Math.floor(x / NIGH), Math.floor(z / NIGH)];
	const k = square(i, j);
	let all = touching.get(k);
	if (!all) {
		if (!stood.size) trunks(woods());
		const [cx, cz] = [(i + 0.5) * NIGH, (j + 0.5) * NIGH];
		all = boled(cx, cz).filter((t) => Math.max(Math.abs(t.x - cx), Math.abs(t.z - cz)) < NIGH / 2 + t.r + WALKER + THROWN);
		if (touching.size > 1 << 14) touching.clear();
		touching.set(k, all);
	}
	return all;
}

/** How far about a place the walls and steps within a house are told, in metres: as far as anyone finds a way round. */
const INDOORS = 16;
/** What stands in the way about a place, as lines with a width, as it stops whoever walks there: the trunks of trees, the sides of what is built, and about a house its own walls and where what is stood on rises or falls more than a step. `y` is how high the feet are, for the barrows' fronts. */
export const standing = (at: { x: number; z: number }, y?: number): Bar[] => whole(seekStanding(at, y));
type Bar = { a: { x: number; z: number }; b: { x: number; z: number }; r: number };
/** The same, a step at a time. */
export function* seekStanding({ x, z }: { x: number; z: number }, y?: number): Search<Bar[]> {
	const all: Bar[] = boled(x, z).map((t) => ({ a: t, b: t, r: t.r }));
	const box = (bx: number, bz: number, yaw: number, w: number, d: number) => {
		const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
		const corners = [[-w / 2, -d / 2], [w / 2, -d / 2], [w / 2, d / 2], [-w / 2, d / 2]].map(([u, v]) => ({ x: bx + u * c + v * n, z: bz - u * n + v * c }));
		corners.forEach((a, i) => all.push({ a, b: corners[(i + 1) % 4], r: 0 }));
	};
	// As `built` has it: a house whose walls are known is kept to those, and not to the box it stands in.
	for (const b of [...BLOCKS, ...doors()]) {
		if (b.low > 0 || Math.hypot(b.x - x, b.z - z) > 40 || (b.stead !== undefined && stands.has(b.stead))) continue;
		if (b.front && y !== undefined && y > base(b.front) + b.high - STEP) continue;
		box(b.x, b.z, b.yaw, b.w, b.d);
	}
	for (const [i, { plan }] of stands) {
		const { x: hx, z: hz, yaw } = HAMLET[i];
		if (Math.hypot(hx - x, hz - z) > PADS.all[i].reach + INDOORS) continue;
		const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
		const [u0, v0] = [(x - hx) * c - (z - hz) * n, (x - hx) * n + (z - hz) * c];
		const at = (u: number, v: number) => ({ x: hx + u * c + v * n, z: hz - u * n + v * c });
		// Its ground storey's: whoever goes upstairs is near enough to find their own way.
		for (const [u, v, w, d, low] of plan.walls) {
			if (Math.abs(u - u0) > INDOORS + w / 2 || Math.abs(v - v0) > INDOORS + d / 2 || low > CLIMB) continue;
			const { x: bx, z: bz } = at(u, v);
			box(bx, bz, yaw, w, d);
		}
		for (const [ua, va, ub, vb] of yield* steps(i)) if (Math.abs(ua - u0) < INDOORS && Math.abs(va - v0) < INDOORS) all.push({ a: at(ua, va), b: at(ub, vb), r: 0 });
	}
	return all;
}

/** How many squares of a plan are looked at in one step of a search. */
const SQUARES = 512;
/** Where within each house what is stood on steps up or down more than a step, as edges between squares of its plan, from and to, on its plan: found once. */
const sheers = new Map<number, [number, number, number, number][]>();
function* steps(i: number): Search<[number, number, number, number][]> {
	const known = sheers.get(i);
	if (known) return known;
	const { plan, tops } = stands.get(i)!;
	const { cell, nx, nz, deep, low, high } = plan;
	const { x: hx, z: hz, yaw } = HAMLET[i];
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	const [base, layer, floor0] = [floor(i) + low, nx * nz, floor(i)];
	// What is stood on in each square of the ground storey: the highest top with room over it, or else the ground.
	const on = new Float32Array(layer);
	for (let q = 0; q < nz; q++)
		for (let p = 0; p < nx; p++) {
			if ((q * nx + p) % SQUARES === 0) yield;
			const all: number[] = [];
			for (let l = 0; l < deep; l++) {
				const t = tops[l * layer + q * nx + p];
				if (t !== 255) all.push(base + (t / 254) * (high - low));
			}
			all.sort((a, b) => a - b);
			const [u, v] = [plan.x + (p + 0.5) * cell, plan.z + (q + 0.5) * cell];
			let best = ground({ x: hx + u * c + v * n, z: hz - u * n + v * c });
			for (let k = 0; k < all.length; k++) if (all[k] < floor0 + BODY && (k + 1 === all.length || all[k + 1] >= all[k] + BODY)) best = Math.max(best, all[k]);
			on[q * nx + p] = best;
		}
	const edges: [number, number, number, number][] = [];
	for (let q = 0; q < nz; q++)
		for (let p = 0; p < nx; p++) {
			const h = on[q * nx + p];
			const [u, v] = [plan.x + (p + 1) * cell, plan.z + (q + 1) * cell];
			if (p + 1 < nx && Math.abs(on[q * nx + p + 1] - h) > CLIMB) edges.push([u, v - cell, u, v]);
			if (q + 1 < nz && Math.abs(on[(q + 1) * nx + p] - h) > CLIMB) edges.push([u - cell, v, u, v]);
		}
	sheers.set(i, edges);
	return edges;
}

/** A stone by a tree's foot: where, how wide and high, in metres, and how it is turned. */
export interface Stone {
	x: number;
	z: number;
	wide: number;
	high: number;
	yaw: number;
}
/** How many stones lie about a tree at most, and how wide the largest is, in metres. */
const STONES = { most: 4, wide: 0.34 };
/** A piece of root over the ground: from where to where, how high its middle is over the ground and how thick it is, at each end. */
interface Root {
	ax: number;
	az: number;
	ay: number;
	ar: number;
	bx: number;
	bz: number;
	by: number;
	br: number;
}
/** What is stood on about the trees' feet, by squares of the same size as the trees'. */
const lumps = (() => {
	let made: { stones: Stone[]; near: Map<number, { roots: Root[]; stones: Stone[] }> } | null = null;
	return () => {
		if (made) return made;
		const near = new Map<number, { roots: Root[]; stones: Stone[] }>();
		const at = (x: number, z: number) => {
			const k = (Math.floor(z / SQUARE) + 500) * 1000 + Math.floor(x / SQUARE);
			const here = near.get(k) ?? { roots: [], stones: [] };
			near.set(k, here);
			return here;
		};
		const shapes = KINDS.map((k) => (k.build === 'bush' ? [] : rooting(k)));
		const wide = KINDS.map(bole);
		const stones: Stone[] = [];
		woods().forEach((t, n) => {
			if (KINDS[t.kind].build === 'bush' || Math.max(Math.abs(t.x), Math.abs(t.z)) > FINE - 4) return;
			const [c, s] = [Math.cos(t.yaw), Math.sin(t.yaw)];
			const put = (p: Vector3) => [t.x + (p.x * c + p.z * s) * t.size, t.z + (-p.x * s + p.z * c) * t.size, p.y * t.size];
			for (const { from, to, thick } of shapes[t.kind]) {
				const [[ax, az, ay], [bx, bz, by]] = [put(from), put(to)];
				const root = { ax, az, ay, ar: thick[0] * t.size, bx, bz, by, br: thick[1] * t.size };
				at(ax, az).roots.push(root);
				if (Math.floor(ax / SQUARE) !== Math.floor(bx / SQUARE) || Math.floor(az / SQUARE) !== Math.floor(bz / SQUARE)) at(bx, bz).roots.push(root);
			}
			const many = Math.floor(chance(n, 1, 70) * (STONES.most + 1));
			for (let i = 0; i < many; i++) {
				const turn = chance(n, i, 71) * Math.PI * 2;
				const far = wide[t.kind] * t.size + 0.25 + chance(n, i, 72) ** 1.5 * 1.6 * t.size;
				const big = STONES.wide * (0.3 + 0.7 * chance(n, i, 73) ** 2);
				const stone = { x: t.x + Math.cos(turn) * far, z: t.z + Math.sin(turn) * far, wide: big, high: big * (0.4 + chance(n, i, 74) * 0.35), yaw: chance(n, i, 75) * 6.28 };
				if (Math.abs(stone.x - road(stone.z)) < 2 || boled(stone.x, stone.z).some((b) => Math.hypot(b.x - stone.x, b.z - stone.z) < b.r)) continue;
				stones.push(stone);
				at(stone.x, stone.z).stones.push(stone);
			}
		});
		return (made = { stones, near });
	};
})();

/** The stones that lie about the trees' feet. */
export const stones = (): readonly Stone[] => lumps().stones;

/** The most a root is stood on over the ground; higher up it is the trunk. */
const ROOTS = 0.45;
/** How far out from a root or a stone one starts up onto it, in metres, and how steeply one goes up. */
const SKIRT = 0.25;
const SLOPE = 0.6;

/** How far over the ground what is stood on at a place is: a tree's root or a stone, in metres. */
export function over(x: number, z: number): number {
	const { near } = lumps();
	const [i, j] = [Math.floor(x / SQUARE), Math.floor(z / SQUARE)];
	let most = 0;
	for (let dj = -1; dj <= 1; dj++)
		for (let di = -1; di <= 1; di++) {
			const here = near.get((j + dj + 500) * 1000 + i + di);
			if (!here) continue;
			for (const r of here.roots) {
				const [ux, uz] = [r.bx - r.ax, r.bz - r.az];
				const long = ux * ux + uz * uz || 1e-9;
				const u = Math.min(1, Math.max(0, ((x - r.ax) * ux + (z - r.az) * uz) / long));
				const thick = r.ar + (r.br - r.ar) * u;
				const d = Math.hypot(x - r.ax - ux * u, z - r.az - uz * u);
				most = Math.max(most, Math.min(r.ay + (r.by - r.ay) * u + thick, (thick + SKIRT - d) * SLOPE));
			}
			for (const s of here.stones) most = Math.max(most, Math.min(s.high, (s.wide + SKIRT - Math.hypot(x - s.x, z - s.z)) * SLOPE));
		}
	return Math.min(most, ROOTS);
}

/** How high a boulder stands over its foot, as a share of how far out it goes. */
export const TOP = 1.05;
/** How high a trunk stops what flies, in metres. */
const STEM = 4.5;
/** The trees that are down to a stump, by where they stand, and how high one is, in metres. */
export const STUMPS = new Set<string>();
const STUMP = 0.85;

export const COUNT = (FINE * 2) / CELL + 1;
/** The heights at the corners of the finest cells, as they are asked for. */
const corners = new Map<number, number>();
const corner = (i: number, j: number) => {
	const k = (j + 1e5) * 2e5 + i;
	let high = corners.get(k);
	if (high === undefined) {
		if (corners.size > 1 << 18) corners.clear();
		corners.set(k, (high = height(i * CELL, j * CELL)));
	}
	return high;
};

/** How high the ground is as it is drawn where it is finest, which is flat between its corners. */
export function ground({ x, z }: { x: number; z: number }): number {
	const [u, v] = [x / CELL, z / CELL];
	const [i, j] = [Math.floor(u), Math.floor(v)];
	const [a, b] = [u - i, v - j];
	const at = (di: number, dj: number) => corner(i + di, j + dj);
	return a + b < 1 ? at(0, 0) + (at(1, 0) - at(0, 0)) * a + (at(0, 1) - at(0, 0)) * b : at(1, 1) + (at(0, 1) - at(1, 1)) * (1 - a) + (at(1, 0) - at(1, 1)) * (1 - b);
}

/** How steep the ground is where feet begin to labour up it and where they get no further up, in metres to the metre (31 and 56 degrees: any lower and there is a gorge nobody gets out of), and how far under them it may be and still hold them back. As `sim/src/ground.rs` has them. */
export const STEEP = [0.6, 1.5] as const;
const HOPS = 1.2;

/** What is left of a wish to go `dx`, `dz`: the steeper the ground there, the less of what goes up it. */
export function uphill({ x, y, z }: { x: number; y: number; z: number }, dx: number, dz: number): [dx: number, dz: number] {
	const long = Math.hypot(dx, dz);
	if (long < 1e-6 || y > ground({ x, z }) + HOPS) return [dx, dz];
	const [u, v] = [x + (dx / long) * 0.3, z + (dz / long) * 0.3];
	const gx = ground({ x: u + 0.5, z: v }) - ground({ x: u - 0.5, z: v });
	const gz = ground({ x: u, z: v + 0.5 }) - ground({ x: u, z: v - 0.5 });
	const steep = Math.hypot(gx, gz);
	const up = dx * gx + dz * gz;
	if (steep <= STEEP[0] || up <= 0) return [dx, dz];
	const by = (up * Math.min(1, (steep - STEEP[0]) / (STEEP[1] - STEEP[0]))) / steep ** 2;
	return [dx - gx * by, dz - gz * by];
}

/** Where a line first goes into what stands on the ground, or null. Houses in `but` are left out, and what is round is told. */
export function stopped(from: Vector3, to: Vector3, but?: ReadonlySet<number>): { at: Vector3; normal: Vector3; of?: Prop; round?: ReturnType<typeof boled>[number] } | null {
	let [best, least]: [ReturnType<typeof stopped>, number] = [null, 1];
	// What is far off cannot be in the way of something short.
	const near = from.distanceToSquared(to) < CLEAR ** 2 ? squared(from.x, from.z) : BLOCKS;
	for (const b of [...near, ...doors()]) {
		if (b.stead !== undefined && but?.has(b.stead)) continue;
		const foot = ground(b);
		const [c, s] = [Math.cos(b.yaw), Math.sin(b.yaw)];
		const own = ({ x, y, z }: Vector3) => [(x - b.x) * c - (z - b.z) * s, y - foot - (b.low + b.high) / 2, (x - b.x) * s + (z - b.z) * c];
		const [p, q] = [own(from), own(to)];
		const half = [b.w / 2, (b.high - b.low) / 2, b.d / 2];
		let [enter, leave, axis] = [-Infinity, Infinity, 0];
		for (let i = 0; i < 3; i++) {
			const way = q[i] - p[i] || 1e-9;
			const [near, far] = [(-Math.sign(way) * half[i] - p[i]) / way, (Math.sign(way) * half[i] - p[i]) / way];
			if (near > enter) [enter, axis] = [near, i];
			leave = Math.min(leave, far);
		}
		if (enter < 0 || enter > leave || enter > least) continue;
		least = enter;
		const side = -Math.sign(q[axis] - p[axis]);
		best = { ...(b.gate && { of: b.gate }), at: from.clone().lerp(to, enter), normal: axis === 1 ? new Vector3(0, side, 0) : axis ? new Vector3(s * side, 0, c * side) : new Vector3(c * side, 0, -s * side) };
	}
	const [dx, dz] = [to.x - from.x, to.z - from.z];
	const long = dx * dx + dz * dz;
	const seen = new Set<object>();
	for (let t = 0; long && t <= 1; t += Math.min(1, SQUARE / Math.sqrt(long)))
		for (const trunk of boled(from.x + dx * t, from.z + dz * t)) {
			if (seen.has(trunk)) continue;
			seen.add(trunk);
			const [x, z] = [from.x - trunk.x, from.z - trunk.z];
			const half = x * dx + z * dz;
			const under = half * half - long * (x * x + z * z - trunk.r ** 2);
			const enter = under < 0 ? -1 : (-half - Math.sqrt(under)) / long;
			if (enter < 0 || enter > least) continue;
			const at = from.clone().lerp(to, enter);
			if (at.y > ground(trunk) + (trunk.y === undefined ? (STUMPS.size && STUMPS.has(`${trunk.x},${trunk.z}`) ? STUMP : STEM) : trunk.r * TOP * (trunk.tall ?? 1))) continue;
			least = enter;
			best = { at, normal: new Vector3(at.x - trunk.x, 0, at.z - trunk.z).normalize(), round: trunk };
		}
	return best;
}

/** Where a line first goes into the ground or what stands on it, or null. */
function struck(from: Vector3, to: Vector3): { at: Vector3; normal: Vector3 } | null {
	const stands = stopped(from, to);
	return sunk(from, stands?.at ?? to) ?? stands;
}

/** Where a line first goes into the ground, or null. */
export function sunk(from: Vector3, to: Vector3): { at: Vector3; normal: Vector3 } | null {
	const steps = Math.max(1, Math.ceil(from.distanceTo(to) / 0.5));
	const at = new Vector3();
	const under = (t: number) => at.lerpVectors(from, to, t).y < ground(at);
	for (let k = 1; k <= steps; k++) {
		if (!under(k / steps)) continue;
		let [low, high] = [(k - 1) / steps, k / steps];
		for (let i = 0; i < 8; i++) {
			const t = (low + high) / 2;
			if (under(t)) high = t;
			else low = t;
		}
		under(high);
		return { at: at.clone(), normal: normal(at.x, at.z) };
	}
	return null;
}

const normal = (x: number, z: number, by = 1) => new Vector3(height(x - by, z) - height(x + by, z), by * 2, height(x, z - by) - height(x, z + by)).normalize();

/** How high the ground a barrow's front stands on is. */
const bases = new Map<Barrow, number>();
export function base(b: Barrow): number {
	let had = bases.get(b);
	if (had === undefined) bases.set(b, (had = height(b.x + b.dx, b.z + b.dz)));
	return had;
}
/** The top of a barrow's front, with the slabs along it, or of the lintel over its door, whichever is under a place and no higher than feet at `y`; or nothing. */
/** What is stood on in a house of the village, in squares `cell` wide from its corner `x`, `z`: each between `low` and `high` over its floor, or 255 where there is nothing. */
export type Stand = { x: number; z: number; cell: number; nx: number; nz: number; deep: number; low: number; high: number; data: string; walls: number[][]; indoors?: string };
const stands = new Map<number, { plan: Stand; tops: Uint8Array; shut: Uint8Array | null }>();
/** How many houses' walls are known: what stands in the way is other than it was once there are more. */
export const known = (): number => stands.size;
/** Whether that is known of whatever house is at a place. */
export const settled = ({ x, z }: { x: number; z: number }): boolean => HAMLET.every((_, i) => stands.has(i) || !local(i, x, z));
/** Has what is stood on in a house count, once it is fetched. */
export function founded(i: number, plan: Stand): void {
	const bytes = (of: string) => Uint8Array.from(atob(of), (c) => c.charCodeAt(0));
	stands.set(i, { plan, tops: bytes(plan.data), shut: plan.indoors ? bytes(plan.indoors) : null });
}
/** The houses somebody waits in for the floors to be known, who are not to be put out of them. */
const waited = new Set<number>();
export function waits(at: { x: number; z: number } | null): void {
	waited.clear();
	if (at) HAMLET.forEach((_, i) => local(i, at.x, at.z) && waited.add(i));
}
/** How far up a step whoever walks goes onto one, and how much room over their feet they want, in metres. */
const CLIMB = 0.45;
const BODY = 1.6;
/** How near the middle of whoever walks has to come to what is too high to step onto, in metres. */
const SHIN = 0.12;
/** Where the place last asked of is on the plan of that house. */
const spot = new Float64Array(2);
/** Whether a place is near enough to a house to be on its plan, and then puts where in `spot`. */
function local(i: number, x: number, z: number): boolean {
	const { x: hx, z: hz, yaw } = HAMLET[i];
	const dx = x - hx;
	const dz = z - hz;
	const { reach } = PADS.all[i];
	if (Math.abs(dx) > reach || Math.abs(dz) > reach) return false;
	const c = Math.cos(yaw);
	const n = Math.sin(yaw);
	spot[0] = dx * c - dz * n;
	spot[1] = dx * n + dz * c;
	return true;
}
/** The houses whose plans reach into a square, by their places in `HAMLET`. */
const plots = (() => {
	let made: Map<number, number[]> | null = null;
	return (x: number, z: number): readonly number[] => {
		if (!made) {
			made = new Map();
			for (const [n, { x: hx, z: hz }] of HAMLET.entries()) {
				const { reach } = PADS.all[n];
				for (let j = Math.floor((hz - reach) / SQUARE); j <= Math.floor((hz + reach) / SQUARE); j++)
					for (let i = Math.floor((hx - reach) / SQUARE); i <= Math.floor((hx + reach) / SQUARE); i++) {
						const k = square(i, j);
						made.get(k)?.push(n) ?? made.set(k, [n]);
					}
			}
		}
		return made.get(square(Math.floor(x / SQUARE), Math.floor(z / SQUARE))) ?? NONE;
	};
})();
/** Whether a place is within the walls of house `i`, or nothing if its plan is not fetched. */
export function indoors(i: number, x: number, z: number): boolean | null {
	const { plan, shut } = stands.get(i) ?? {};
	const near = local(i, x, z);
	if (!plan || !shut) return null;
	if (!near) return false;
	const [p, q] = [Math.floor((spot[0] - plan.x) / plan.cell), Math.floor((spot[1] - plan.z) / plan.cell)];
	return p >= 0 && q >= 0 && p < plan.nx && q < plan.nz && shut[q * plan.nx + p] === 1;
}
/** How high the ground floor is of the house whose outline a place is in, or nothing. */
export function storey({ x, z }: { x: number; z: number }): number | null {
	const i = HAMLET.findIndex(({ block: b }) => {
		const [c, n] = [Math.cos(b.yaw), Math.sin(b.yaw)];
		const [dx, dz] = [x - b.x, z - b.z];
		return Math.abs(dx * c - dz * n) <= b.w / 2 && Math.abs(dx * n + dz * c) <= b.d / 2;
	});
	return i < 0 ? null : floor(i);
}
/** Whether feet are under the ground floor of a house, by more than they step up. */
export const buried = (feet: { x: number; y: number; z: number }): boolean => feet.y < (storey(feet) ?? -Infinity) - CLIMB;
const layers = new WeakMap<Uint8Array, (readonly number[])[]>();
/** Each surface in one square of a house's plan, in the valley's heights. */
function surfaces(i: number, u: number, v: number): readonly number[] {
	const { plan, tops } = stands.get(i)!;
	const [p, q] = [Math.floor((u - plan.x) / plan.cell), Math.floor((v - plan.z) / plan.cell)];
	if (p < 0 || q < 0 || p >= plan.nx || q >= plan.nz) return NONE;
	let known = layers.get(tops);
	if (!known) layers.set(tops, (known = []));
	const k = q * plan.nx + p;
	const had = known[k];
	if (had) return had;
	const all: number[] = [];
	for (let l = 0; l < plan.deep; l++) {
		const t = tops[l * plan.nx * plan.nz + k];
		if (t !== 255) all.push(floor(i) + plan.low + (t / 254) * (plan.high - plan.low));
	}
	return (known[k] = all);
}
const NONE: readonly number[] = [];
/** Where a foot is felt for about its middle, in metres. */
const SHINS = [[0, 0], [SHIN, 0], [-SHIN, 0], [0, SHIN], [0, -SHIN]] as const;
/** Keeps whoever walks out of the walls of each house whose walls are known, and with feet at `y`, off what is too high to step onto. */
function walled(at: { x: number; z: number }, r: number, y?: number, tall = BODY): void {
	for (const i of plots(at.x, at.z)) {
		const stand = stands.get(i);
		if (!stand || !local(i, at.x, at.z)) continue;
		const { plan } = stand;
		let u = spot[0];
		let v = spot[1];
		const up = y === undefined ? undefined : y - floor(i);
		for (const wall of plan.walls) {
			const x = wall[0];
			const px = wall[2] / 2 + r - Math.abs(u - x);
			if (px <= 0) continue;
			const z = wall[1];
			const pz = wall[3] / 2 + r - Math.abs(v - z);
			if (pz <= 0 || (up !== undefined && (up < wall[4] || up > wall[5]))) continue;
			if (px < pz) u += Math.sign(u - x || 1) * px;
			else v += Math.sign(v - z || 1) * pz;
		}
		if (y !== undefined)
			for (const shin of SHINS) {
				const du = shin[0];
				const dv = shin[1];
				const tops = surfaces(i, u + du, v + dv);
				// What rises more than a step over what would be stood on there is in the way.
				let on = -Infinity;
				let over = Infinity;
				for (const top of tops) if (top <= y + CLIMB) on = Math.max(on, top);
				// Nor is there room on a step that something else is close above.
				for (const top of tops) if (top > Math.max(y, on) + CLIMB) over = Math.min(over, top);
				if (over >= Math.max(y, on) + tall) continue;
				const [cu, cv] = [Math.floor((u + du - plan.x) / plan.cell), Math.floor((v + dv - plan.z) / plan.cell)];
				const [x, z, half] = [plan.x + (cu + 0.5) * plan.cell, plan.z + (cv + 0.5) * plan.cell, plan.cell / 2 + SHIN];
				const [px, pz] = [half - Math.abs(u - x), half - Math.abs(v - z)];
				if (px <= 0 || pz <= 0) continue;
				if (px < pz) u += Math.sign(u - x || 1) * px;
				else v += Math.sign(v - z || 1) * pz;
			}
		const { x: hx, z: hz, yaw } = HAMLET[i];
		const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
		[at.x, at.z] = [hx + u * c + v * n, hz - u * n + v * c];
	}
}

function atop(x: number, z: number, y: number): number {
	let best = -Infinity;
	for (const i of plots(x, z)) {
		if (!stands.has(i) || !local(i, x, z)) continue;
		for (const top of surfaces(i, spot[0], spot[1])) if (top <= y + CLIMB) best = Math.max(best, top);
	}
	for (const b of BARROWS) {
		const { out, side } = from(b, x, z);
		const top = side <= FRONT.w / 2 && out <= FRONT.cap.ahead && out >= -FRONT.d - FRONT.cap.behind ? FRONT.h + FRONT.cap.high : side <= OPEN.w / 2 + JAMB && out >= 0 && out <= DEEP ? OPEN.h + LINTEL : null;
		if (top !== null && base(b) + top <= y + 1e-3) return Math.max(best, base(b) + top);
	}
	return best;
}

/** How thick a floor is, in metres. */
const SLAB = 0.25;
/** The underside of the floor over one with feet at `y`, in a house. */
function ceiling({ x, z, y }: { x: number; z: number; y?: number }, tall = BODY): number {
	let least = Infinity;
	if (y === undefined) return least;
	for (const i of plots(x, z)) {
		if (!stands.has(i) || !local(i, x, z)) continue;
		for (const top of surfaces(i, spot[0], spot[1])) if (top > y + tall) least = Math.min(least, top);
	}
	return least - SLAB;
}

/** The most anything is pushed clear of what is built, in metres. */
const CLEAR = 2;
/** BLOCKS by the squares they reach into, CLEAR out from them. */
const squared = (() => {
	let made: Map<number, Block[]> | null = null;
	return (x: number, z: number): readonly Block[] => {
		if (!made) {
			made = new Map();
			for (const b of BLOCKS) {
				const reach = Math.hypot(b.w, b.d) / 2 + CLEAR;
				for (let j = Math.floor((b.z - reach) / SQUARE); j <= Math.floor((b.z + reach) / SQUARE); j++)
					for (let i = Math.floor((b.x - reach) / SQUARE); i <= Math.floor((b.x + reach) / SQUARE); i++) {
						const k = square(i, j);
						made.get(k)?.push(b) ?? made.set(k, [b]);
					}
			}
		}
		return made.get(square(Math.floor(x / SQUARE), Math.floor(z / SQUARE))) ?? [];
	};
})();

/** Between which heights of feet one stands in the way. */
const stops = (b: Block): [low: number, high: number] => [ground(b) + b.low - 2, b.front ? base(b.front) + b.high - STEP : ground(b) + 40];
/** What is built but the village's houses, as `built` has it: each stops feet from `low` up to `high`. */
export const solids = (): { x: number; z: number; yaw: number; w: number; d: number; low: number; high: number }[] =>
	BLOCKS.filter((b) => b.low <= 0 && b.stead === undefined).map((b) => {
		const [low, high] = stops(b);
		return { x: b.x, z: b.z, yaw: b.yaw, w: b.w, d: b.d, low, high };
	});

/** Pushes `at` `r` clear of a box. */
function aside(b: Block, at: { x: number; z: number }, r: number): void {
	const [x, z] = [at.x - b.x, at.z - b.z];
	const [c, n] = [Math.cos(b.yaw), Math.sin(b.yaw)];
	let [dx, dz] = [x * c - z * n, x * n + z * c];
	const [px, pz] = [b.w / 2 + r - Math.abs(dx), b.d / 2 + r - Math.abs(dz)];
	if (px <= 0 || pz <= 0) return;
	if (px < pz) dx += Math.sign(dx || 1) * px;
	else dz += Math.sign(dz || 1) * pz;
	[at.x, at.z] = [b.x + dx * c + dz * n, b.z - dx * n + dz * c];
}

/** Whether a line from `p` to `q` goes through a box about its middle, given by half its sides. */
function pierces(p: readonly number[], q: readonly number[], half: readonly number[]): boolean {
	let [enter, leave] = [0, 1];
	for (let i = 0; i < 3; i++) {
		const way = q[i] - p[i] || 1e-9;
		enter = Math.max(enter, (-Math.sign(way) * half[i] - p[i]) / way);
		leave = Math.min(leave, (Math.sign(way) * half[i] - p[i]) / way);
	}
	return enter <= leave;
}
/** Whether a wall is between two within reach of each other, by the heights of feet it stops. What is round is no wall, nor is what one stands on. */
export function walls(a: { x: number; y?: number; z: number }, b: { x: number; y?: number; z: number }): boolean {
	const [ya, yb] = [a.y ?? ground(a), b.y ?? ground(b)];
	const bars = (x: number, z: number, yaw: number, w: number, d: number, low: number, high: number) => {
		const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
		const own = (p: { x: number; z: number }, y: number) => [(p.x - x) * c - (p.z - z) * n, y - (low + high) / 2, (p.x - x) * n + (p.z - z) * c];
		return pierces(own(a, ya), own(b, yb), [w / 2, (high - low) / 2, d / 2]);
	};
	for (const all of [squared(a.x, a.z), squared(b.x, b.z), doors()])
		for (const s of all) if (s.low <= 0 && !(s.stead !== undefined && (stands.has(s.stead) || waited.has(s.stead))) && bars(s.x, s.z, s.yaw, s.w, s.d, ...stops(s))) return true;
	for (const i of plots(a.x, a.z)) {
		const { x, z, yaw } = HAMLET[i];
		const [c, n, foot] = [Math.cos(yaw), Math.sin(yaw), floor(i)];
		for (const [u, v, w, d, low, high] of stands.get(i)?.plan.walls ?? []) if (bars(x + u * c + v * n, z - u * n + v * c, yaw, w, d, foot + low, foot + high)) return true;
	}
	return false;
}

/** Pushes `at` `r` clear of the gates that are shut. */
export const gated = (at: { x: number; z: number }, r: number): void => doors().forEach((b) => aside(b, at, r));

/** Pushes `at` `r` clear of what is built or stands up out of the ground, but trees; `r` no more than CLEAR. */
export function built(at: { x: number; z: number }, r: number, y?: number, tall?: number): void {
	for (const all of [squared(at.x, at.z), doors()])
		for (const b of all) {
			if (b.low > 0 || (b.front && y !== undefined && y > base(b.front) + b.high - STEP) || (b.stead !== undefined && (stands.has(b.stead) || waited.has(b.stead)))) continue;
			aside(b, at, r);
		}
	walled(at, r, y, tall);
}

export const footing: Footing = {
	climb: uphill,
	collide(at, r, y, tall) {
		built(at, r, y, tall);
		for (const t of nigh(at.x, at.z, r)) {
			const [x, z] = [at.x - t.x, at.z - t.z];
			const far = Math.hypot(x, z) || 1e-6;
			if (far < t.r + r) [at.x, at.z] = [t.x + (x / far) * (t.r + r), t.z + (z / far) * (t.r + r)];
		}
	},
	ground: (at, _, y) => Math.max(ground(at) + over(at.x, at.z), atop(at.x, at.z, y)),
	struck: struck as Footing['struck'],
	roof: ceiling,
};

/** Heights further apart than those that are drawn, worked out as they are asked for and kept by squares of `SIDE` of them. */
const BITS = 6;
const SIDE = 1 << BITS;
const spaced = (cell: number) => {
	const kept = new Map<number, Float32Array>();
	let [last, part]: [number, Float32Array] = [NaN, new Float32Array(0)];
	const square = (p: number, q: number) => {
		const key = (q + 5000) * 10000 + p;
		if (key === last) return part;
		let found = kept.get(key);
		if (!found) {
			if (kept.size > 1024) kept.clear();
			kept.set(key, (found = new Float32Array(SIDE * SIDE).fill(NaN)));
		}
		last = key;
		return (part = found);
	};
	const at = (i: number, j: number) => {
		const of = square(i >> BITS, j >> BITS);
		const k = ((j & (SIDE - 1)) << BITS) | (i & (SIDE - 1));
		const high = of[k];
		return high === high ? high : (of[k] = height(i * cell, j * cell));
	};
	return (x: number, z: number) => {
		const [u, v] = [x / cell, z / cell];
		const [i, j] = [Math.floor(u), Math.floor(v)];
		const [a, b, c, d] = [at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1)];
		const [t, r] = [u - i, a + (b - a) * (u - i)];
		return r + (c + (d - c) * t - r) * (v - j);
	};
};
const [coarse, coarser] = [spaced(4), spaced(24)];

/** How far off what may hide the sun is looked for, and from how far on no more than its shape is, in metres. */
const HIDES = { most: 1300, rough: 260 };
/** How far the way to something in the sky goes over the hills, as a share of how far off they are; less than nothing if they hide it. They are looked at from `from` metres off. */
function clears(x: number, y: number, z: number, { x: dx, y: dy, z: dz }: Vector3, from = 3): number {
	const rough = from > 3 ? 0 : HIDES.rough;
	let least = 1;
	for (let far = from; far < HIDES.most; far *= 1.2) least = Math.min(least, (y + 0.3 + dy * far - (far < rough ? coarse : coarser)(x + dx * far, z + dz * far)) / far);
	return least;
}

const to = new Vector3();
/** Where on its path the sun comes up over the hills about a place, and where it goes behind them. The moon goes the same way. */
export function span(x: number, y: number, z: number, near?: number): [from: number, to: number] {
	const edge = (dark: number, lit: number) => {
		if (clears(x, y, z, way(lit, to), near) < 0) return lit;
		for (let i = 0; i < 7; i++) {
			const mid = (dark + lit) / 2;
			if (clears(x, y, z, way(mid, to), near) < 0) dark = mid;
			else lit = mid;
		}
		return (dark + lit) / 2;
	};
	return [edge(UPS, Math.PI / 2), edge(DOWNS, Math.PI / 2)];
}

/** How much of what is toward `key` comes over the hills to a place, 0 to 1. */
export const sunlit = (x: number, y: number, z: number, key: Vector3): number => smooth(-0.03, 0.03, clears(x, y, z, key));

/** How far a fire by the road lights the ground, and how high it is over its own, in metres. */
const REACH = 9.5;
export const FIRE = 2.02;
/** The fires that stand in the valley. */
export const fires = (() => {
	let made: Vector3[] | null = null;
	return () => (made ??= [...LAMPS.map((l) => new Vector3(l.x, ground(l) + FIRE + 0.2, l.z)), new Vector3(ALTAR.x, ground(ALTAR) + ALTAR.high + 0.4, ALTAR.z)]);
})();
/** How much of their light falls on the ground. */
function glows(x: number, y: number, z: number, n: Vector3): number {
	let all = 0;
	for (const f of fires()) {
		to.set(f.x - x, f.y - y, f.z - z);
		const near = 1 - to.length() / REACH;
		if (near > 0) all += near * near * (0.25 + 0.75 * Math.max(0, to.normalize().dot(n)));
	}
	return all;
}

/** The legs of the lanes about each green, and the box beyond which there is nothing to ask of them. */
const LANE = 14;
const NETS = GREENS.map((g) => {
	const own = LANES.filter((lane) => GREENS.every((o) => Math.hypot(lane[0][0] - g.x, lane[0][1] - g.z) <= Math.hypot(lane[0][0] - o.x, lane[0][1] - o.z)));
	const legs = own.flatMap((lane) => lane.slice(1).map(([x, z], i) => ({ x: lane[i][0], z: lane[i][1], dx: x - lane[i][0], dz: z - lane[i][1] })));
	const [xs, zs] = [0, 1].map((k) => [...own.flat().map((p) => p[k]), (k ? g.z : g.x) - g.r, (k ? g.z : g.x) + g.r]);
	return { g, legs, west: Math.min(...xs) - LANE, east: Math.max(...xs) + LANE, south: Math.min(...zs) - LANE, north: Math.max(...zs) + LANE };
});
/** How far a place is from the nearest lane, or from the path round a green. */
export function laned(x: number, z: number): number {
	let least = Infinity;
	for (const { g, legs, west, east, south, north } of NETS) {
		if (x < west || x > east || z < south || z > north) continue;
		least = Math.min(least, Math.abs(Math.hypot(x - g.x, z - g.z) - g.r));
		for (const l of legs) {
			const t = Math.max(0, Math.min(1, ((x - l.x) * l.dx + (z - l.z) * l.dz) / (l.dx * l.dx + l.dz * l.dz)));
			least = Math.min(least, Math.hypot(x - l.x - l.dx * t, z - l.z - l.dz * t));
		}
	}
	return least;
}
const YARDS = HAMLET.map(({ block: b }) => ({ x: b.x, z: b.z, w: b.w, d: b.d, r: Math.hypot(b.w, b.d) / 2, c: Math.cos(b.yaw), n: Math.sin(b.yaw) }));
/** How far from the middle of the road a place is, or as far as if it were beside it where a path leads from there to a barrow or about the green. */
export function trodden(x: number, z: number): number {
	let least = Math.min(Math.abs(x - road(z)), 1.6 + Math.max(0, laned(x, z) - 0.6));
	for (const b of BARROWS) {
		if (Math.max(Math.abs(b.x - x), Math.abs(b.z - z)) - 40 > least) continue;
		const { out, side } = from(b, x, z);
		const long = b.dx ? Math.abs(b.x - road(b.z)) : 12;
		least = Math.min(least, 1.6 + Math.max(0, side - 0.6) + Math.max(0, -out, out - long));
	}
	for (const y of YARDS) {
		const [dx, dz] = [x - y.x, z - y.z];
		if (Math.max(Math.abs(dx), Math.abs(dz)) - y.r > least) continue;
		const [u, v] = [dx * y.c - dz * y.n, dx * y.n + dz * y.c];
		least = Math.min(least, Math.hypot(Math.max(0, Math.abs(u) - y.w / 2), Math.max(0, Math.abs(v) - y.d / 2)) + YARD);
	}
	return least;
}
/** The same about the plot and the outcrops of ore, where whoever works them has stood: only what lies on the ground goes by it. */
function worked(x: number, z: number): number {
	let least = Infinity;
	for (const b of BALD) least = Math.min(least, DUG + Math.hypot(Math.max(0, Math.abs(x - b.x) - b.w / 2), Math.max(0, Math.abs(z - b.z) - b.d / 2)));
	for (const o of OUTCROPS) {
		if (Math.abs(x - o.x) + Math.abs(z - o.z) > 8) continue;
		const [c, n] = [Math.cos(o.yaw), Math.sin(o.yaw)];
		const [u, v] = [(x - o.x) * c - (z - o.z) * n, (x - o.x) * n + (z - o.z) * c];
		least = Math.min(least, DUG + Math.hypot(Math.max(0, Math.abs(u) - o.w / 2), Math.max(0, Math.abs(v - 0.4) - o.d / 2 - 0.4)));
	}
	return least;
}
/** Where no grass grows: the plot, under the pump's trough, and where cacti do. */
const BALD = [TILTH, { x: 12.97, z: 99.81, w: 0.5, d: 0.6 }, { x: 23.6, z: 125.8, w: 1.3, d: 1.9 }];
/** The same, with the mud by the water worn too. */
export const worn = (x: number, z: number): number => Math.min(trodden(x, z), MUD + Math.max(-0.2, shore(x, z) * 2.5));
/** How worn the ground is right at a house's walls: trodden, but not so much as a road. */
const YARD = 0.8;
/** The same right at an outcrop. */
const DUG = 2.15;
/** The same at the water's edge. */
const MUD = 2.4;

/** A square of ground, `n` cells to a side. `kind` has four numbers to a corner. */
export interface Piece {
	n: number;
	position: Float32Array;
	normal: Float32Array;
	kind: Float32Array;
	/** How wooded it is at each corner, 0 to 1, for where trees are too far off to be drawn. */
	wood: Float32Array;
}

/** One square of ground. With each corner goes how far it is from the road, its `span` of the sun's path, and how much of the fires' light falls there. `next` is the side of the coarser cells round all of it, which its edge follows. */
function piece(x0: number, z0: number, cell: number, n: number, edge: number, next: number, at: { x: number; z: number }): Piece {
	const side = n + 1;
	const [position, normals, kind, wood] = [new Float32Array(side * side * 3), new Float32Array(side * side * 3), new Float32Array(side * side * 4), new Float32Array(side * side)];
	const high = (x: number, z: number) => {
		const along = Math.abs(x - at.x) === edge ? z : Math.abs(z - at.z) === edge ? x : null;
		if (along === null || !next || along % next === 0) return height(x, z);
		const from = Math.floor(along / next) * next;
		const t = (along - from) / next;
		const of = (a: number) => (along === z && Math.abs(x - at.x) === edge ? height(x, a) : height(a, z));
		return of(from) * (1 - t) + of(from + next) * t;
	};
	for (let j = 0, i = 0; j < side; j++)
		for (let k = 0; k < side; k++, i++) {
			const [x, z] = [x0 + k * cell, z0 + j * cell];
			const y = high(x, z);
			position.set([x, y, z], i * 3);
			const n = normal(x, z, cell / 2);
			normals.set(n.toArray(), i * 3);
			kind.set([Math.min(worn(x, z), worked(x, z)), ...span(x, y, z, cell < 16 ? 3 : cell * 2), glows(x, y, z, n)], i * 4);
			wood[i] = wooded(x, z, y);
		}
	return { n, position, normal: normals, kind, wood };
}

/** A piece of ground as it is drawn. */
export function shape({ n, position, normal, kind, wood }: Piece): BufferGeometry {
	const side = n + 1;
	const index: number[] = [];
	for (let j = 0; j < n; j++)
		for (let k = 0; k < n; k++) {
			const a = j * side + k;
			index.push(a, a + side, a + 1, a + 1, a + side, a + side + 1);
		}
	const geometry = new BufferGeometry();
	geometry.setAttribute('position', new BufferAttribute(position, 3));
	geometry.setAttribute('normal', new BufferAttribute(normal, 3));
	geometry.setAttribute('aKind', new BufferAttribute(kind, 4));
	geometry.setAttribute('aWood', new BufferAttribute(wood, 1));
	geometry.setIndex(index);
	geometry.computeBoundingSphere();
	return geometry;
}

/** How many pieces `land` comes in. */
export const PIECES = (() => {
	let [all, within] = [0, 0];
	for (const [out, cell] of [[FINE, CELL], ...RINGS]) {
		const wide = Math.min(PIECE * cell, out / 2);
		all += ((out * 2) / wide) ** 2 - ((within * 2) / wide) ** 2;
		within = out;
	}
	return all;
})();
/** All the ground there is to see, in pieces, the finest first. */
export function* land(at = centre): Generator<Piece> {
	let within = 0;
	const rings = [[FINE, CELL], ...RINGS];
	for (const [k, [out, cell]] of rings.entries()) {
		const wide = Math.min(PIECE * cell, out / 2);
		for (let z = -out; z < out; z += wide)
			for (let x = -out; x < out; x += wide) if (Math.max(Math.abs(x + wide / 2), Math.abs(z + wide / 2)) > within) yield piece(at.x + x, at.z + z, cell, wide / cell, out, rings[k + 1]?.[1] ?? 0, at);
		within = out;
	}
}
