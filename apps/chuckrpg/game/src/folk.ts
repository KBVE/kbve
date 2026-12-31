/** Who lives in the valley, where the hour has them, and the way there: on foot, or by road on a horse of their own. */
import type { Spot } from './dungeon';
import { GIRTH } from './foe';
import { gloss } from './words';
import { clear, clearance, seekPath, type Horse } from './horse';
import { STEEPEST } from './slope';
import PLANS from './houses.json';
import { ROOM, laid, goods, type Good } from './household';
import type { Look } from './looks';
import type { Ref } from './pack';
import type { Reins, Ride } from './ride';
import { npcdb } from './rows';
import { Seek, whole, type Search, type Turns } from './search';
import { HAMLET, LAMPS, floor, flooded, footing, road, seekStanding } from './valley';
import { GREENS } from './villages';
import { Ways, type Solid } from './ways';

export interface Villager {
	id: string;
	/** Their row in npcdb: their name, their day and what they say. */
	row: 'innkeeper' | 'smith' | 'woodcutter' | 'farmer' | 'herder' | 'valley-dweller' | 'lakeside-dweller' | 'passfoot-dweller' | 'passfoot-woodcutter' | 'post-rider' | 'hamlet-outfitter';
	/** The houses they sleep and work in, by their places in `HAMLET`. */
	home: number;
	/** Which of the beds there is theirs, if not the first. */
	bed?: number;
	work?: number;
	/** Whether they work out in the yard of it. */
	yard?: boolean;
	wears: Ref[];
	look: Look;
	/** The coat of the horse they keep, of `COATS`, if they do. */
	horse?: number;
	/** Whether they keep a shop, which talk of trade opens. */
	sells?: boolean;
	/** What they are at from each hour on, where that is not as their row has it. */
	day?: readonly { hour: number; task: string }[];
	/** Whether they wear a sword, and draw it rather than run. */
	fights?: boolean;
}

export const INN = 1;
const [LONGHOUSE, SMITHY, MERCHANT] = [0, 2, 3];
/** The inn is never shut: it has two keepers, twelve hours each, and one comes before the other goes. */
const DAYS = [
	[{ hour: 0, task: 'sleep' }, { hour: 5.5, task: 'work' }, { hour: 18, task: 'square' }, { hour: 20, task: 'home' }, { hour: 21.5, task: 'sleep' }],
	[{ hour: 0, task: 'work' }, { hour: 6, task: 'square' }, { hour: 8, task: 'sleep' }, { hour: 16, task: 'square' }, { hour: 17.5, task: 'work' }],
];
export const FOLK: readonly Villager[] = [
	{ id: 'innkeeper', row: 'innkeeper', home: 5, work: INN, day: DAYS[0], wears: ['yellow-dress', 'leather-shoes'], look: { hair: 'fair', cut: 'bun', skin: 'ruddy', lips: 0.6, face: { cheeks: 1.2, chin: -0.6, nose: 0.3, nostrils: 0.6 }, tall: 0.97, broad: 1.07 }, sells: true },
	{ id: 'smith', row: 'smith', home: 9, work: SMITHY, yard: true, wears: ['red-trousers', 'leather-vest', 'leather-boots'], look: { hair: 'black', cut: 'swept', skin: 'brown', beard: 0.6, grows: 'curly', face: { jaw: 1.4, chin: 1, brow: 1, nose: 0.6, nostrils: 1 }, tall: 1.05, broad: 1.08 }, sells: true, fights: true },
	{ id: 'woodcutter', row: 'woodcutter', home: 7, work: 11, yard: true, wears: ['green-jacket', 'green-trousers', 'leather-boots', 'bycocket'], look: { hair: 'red', cut: 'shaggy', skin: 'fair', beard: 0.6, grows: 'full', face: { jaw: 1, chin: 0.8, brow: 0.8, nose: 1, cheeks: -0.4 }, tall: 1.07, broad: 1.03 }, fights: true },
	{ id: 'dweller 0', row: 'valley-dweller', home: 6, wears: ['blue-dress', 'leather-shoes'], look: { hair: 'chestnut', cut: 'braids', skin: 'olive', lips: 0.7, face: { jaw: -0.6, chin: -0.3, nose: 0.5, cheeks: 0.3 }, tall: 0.99, broad: 0.97 } },
	{ id: 'dweller 1', row: 'valley-dweller', home: 8, wears: ['red-jacket', 'blue-trousers', 'leather-shoes'], look: { hair: 'brown', cut: 'cropped', skin: 'fair', beard: 0.35, face: { jaw: 0.6, chin: 0.4, nose: -0.5, mouth: 0.8, brow: 0.5 }, tall: 1.03, broad: 0.98 } },
	{ id: 'dweller 2', row: 'valley-dweller', home: 10, wears: ['green-dress', 'leather-shoes', 'hooded-cloak'], look: { hair: 'grey', cut: 'updo', skin: 'pale', lips: 0.2, face: { cheeks: -1, chin: 0.6, nose: 1.2, jaw: -0.3, mouth: -0.6 }, tall: 0.93, broad: 0.98 } },
	{ id: 'herder', row: 'herder', home: 13, bed: 1, work: 12, yard: true, wears: ['blue-jacket', 'yellow-trousers', 'leather-boots', 'hooded-cloak'], look: { hair: 'black', cut: 'long', skin: 'dark', lips: 0.4, face: { cheeks: 0.8, nostrils: 1.2, mouth: 1, jaw: 0.2 }, tall: 1.01, broad: 1.02 } },
	{ id: 'farmer', row: 'farmer', home: 14, work: 14, yard: true, wears: ['yellow-jacket', 'red-trousers', 'leather-boots', 'bycocket'], look: { hair: 'grey', cut: 'cropped', skin: 'ruddy', beard: 0.5, grows: 'moustache', face: { jaw: 0.8, cheeks: 0.8, nose: 1, nostrils: 1, brow: 1 }, tall: 1.0, broad: 1.07 } },
	{ id: 'post-rider', row: 'post-rider', home: 13, work: INN, yard: true, wears: ['green-jacket', 'yellow-trousers', 'leather-boots', 'bycocket', 'long-cloak'], look: { hair: 'fair', cut: 'swept', skin: 'pale', beard: 0.2, face: { jaw: 0.3, chin: 1, nose: 0.8, cheeks: -0.8 } }, horse: 2 },
	{ id: 'outfitter', row: 'hamlet-outfitter', home: 10, bed: 1, work: SMITHY, wears: ['ranger-hood', 'leather-vest', 'green-trousers', 'leather-boots', 'leather-gloves'], look: { hair: 'red', cut: 'bob', skin: 'pale', lips: 0.6, face: { jaw: -0.4, nose: -0.6, mouth: 0.8, cheeks: 0.5 }, tall: 0.96, broad: 0.98 }, sells: true },
	{ id: 'night innkeeper', row: 'innkeeper', home: 0, work: INN, day: DAYS[1], wears: ['green-dress', 'leather-shoes'], look: { hair: 'black', cut: 'braids', skin: 'brown', lips: 0.5, face: { cheeks: 0.4, chin: 0.5, nose: -0.6, jaw: 0.4, brow: -0.4 }, tall: 1.02, broad: 1.04 }, sells: true },
	{ id: 'dweller 3', row: 'valley-dweller', home: 15, wears: ['blue-jacket', 'green-trousers', 'leather-boots'], look: { hair: 'black', cut: 'shaggy', skin: 'brown', beard: 0.5, grows: 'full', face: { jaw: 0.9, brow: 0.4, nose: 0.2, cheeks: -0.4 }, tall: 1.02, broad: 1.05 } },
	{ id: 'dweller 4', row: 'valley-dweller', home: 16, wears: ['yellow-dress', 'leather-shoes', 'hooded-cloak'], look: { hair: 'red', cut: 'long', skin: 'fair', lips: 0.5, face: { cheeks: 0.9, chin: -0.4, nose: -0.3, mouth: 0.4 }, tall: 0.98, broad: 0.95 } },
	{ id: 'dweller 5', row: 'valley-dweller', home: 17, wears: ['green-jacket', 'red-trousers', 'leather-shoes', 'bycocket'], look: { hair: 'grey', cut: 'swept', skin: 'ruddy', beard: 0.4, grows: 'moustache', face: { jaw: -0.4, chin: 0.7, nose: 1.1, brow: 0.6 }, tall: 0.97, broad: 1.08 } },
	{ id: 'dweller 6', row: 'valley-dweller', home: 18, wears: ['red-dress', 'leather-shoes'], look: { hair: 'fair', cut: 'bob', skin: 'olive', lips: 0.6, face: { cheeks: -0.5, chin: 0.2, nose: 0.4, jaw: 0.3 }, tall: 1.01, broad: 0.99 } },
	{ id: 'dweller 7', row: 'lakeside-dweller', home: 22, wears: ['blue-trousers', 'leather-vest', 'leather-boots', 'hooded-cloak'], look: { hair: 'grey', cut: 'shaggy', skin: 'ruddy', beard: 0.7, grows: 'full', face: { nose: 0.8, cheeks: 0.6, brow: 0.7 }, tall: 1, broad: 1.06 } },
	{ id: 'dweller 8', row: 'lakeside-dweller', home: 21, wears: ['green-dress', 'leather-shoes'], look: { hair: 'brown', cut: 'bun', skin: 'fair', lips: 0.4, face: { cheeks: 0.7, chin: -0.2, mouth: 0.5 }, tall: 0.96, broad: 1.03 } },
	{ id: 'dweller 9', row: 'lakeside-dweller', home: 24, wears: ['red-jacket', 'green-trousers', 'leather-boots'], look: { hair: 'fair', cut: 'cropped', skin: 'pale', beard: 0.25, face: { jaw: 0.7, chin: 0.5, nose: -0.2 }, tall: 1.04, broad: 0.97 } },
	{ id: 'dweller 10', row: 'lakeside-dweller', home: 23, wears: ['blue-dress', 'leather-shoes', 'hooded-cloak'], look: { hair: 'black', cut: 'updo', skin: 'dark', lips: 0.6, face: { cheeks: 0.3, nose: 0.5, jaw: -0.3 }, tall: 1, broad: 0.96 } },
	{ id: 'woodcutter 1', row: 'passfoot-woodcutter', home: 27, work: 27, yard: true, wears: ['green-jacket', 'red-trousers', 'leather-boots', 'bycocket'], look: { hair: 'brown', cut: 'shaggy', skin: 'ruddy', beard: 0.8, grows: 'full', face: { jaw: 0.6, brow: 0.9, nose: 0.4, cheeks: 0.5 }, tall: 1.05, broad: 1.08 } },
	{ id: 'woodcutter 2', row: 'passfoot-woodcutter', home: 28, work: 27, yard: true, wears: ['leather-vest', 'yellow-trousers', 'leather-boots'], look: { hair: 'red', cut: 'braids', skin: 'pale', lips: 0.3, face: { jaw: 0.4, cheeks: -0.3, nose: 0.7, brow: 0.2 }, tall: 1.03, broad: 1.02 } },
	{ id: 'dweller 11', row: 'passfoot-dweller', home: 29, wears: ['yellow-jacket', 'blue-trousers', 'leather-shoes'], look: { hair: 'black', cut: 'swept', skin: 'olive', beard: 0.3, grows: 'moustache', face: { chin: 0.6, nose: 0.9, cheeks: -0.6 }, tall: 1.02, broad: 0.96 } },
	{ id: 'dweller 12', row: 'passfoot-dweller', home: 30, wears: ['green-dress', 'leather-boots', 'hooded-cloak'], look: { hair: 'chestnut', cut: 'long', skin: 'fair', lips: 0.5, face: { cheeks: 0.6, chin: 0.3, nose: -0.4, mouth: 0.3 }, tall: 0.97, broad: 1 } },
	{ id: 'dweller 13', row: 'passfoot-dweller', home: 31, wears: ['red-dress', 'leather-shoes', 'hooded-cloak'], look: { hair: 'grey', cut: 'bun', skin: 'brown', lips: 0.3, face: { cheeks: -0.7, chin: 0.5, nose: 0.6, jaw: -0.2 }, tall: 0.94, broad: 1.01 } },
];

/** Somewhere to be, and how: `house` is the one it is within, and `on` where their hips or their heels are while they sit or lie. */
export interface Post extends Spot {
	yaw: number;
	house?: number;
	pose: 'stand' | 'sit' | 'lie';
	on?: { x: number; y: number; z: number; yaw: number };
	/** What of the smithy they are at. */
	works?: 'anvil' | 'bellows';
}

/** How far within a door one stands who has just come through, and how far before all of the house, porch and all, one does who has come out, in metres. */
const WITHIN = 2;
const BEFORE = 1;
/** How far off an errand is still worth the walk, in metres. */
const WORTH = 200;
/** From how far off one who has a horse rides it, in metres. */
export const RIDES = 80;
/** How far over a seat the hips are, and how far over a bed the middle of a body on its back, in metres. */
const HIPS = 0.1;
const BACK = 0.13;
/** How far up someone's middle is from their heels, in metres. */
const MIDDLE = 0.87;
/** How many places in a yard one goes between, and how often, in hours. */
const YARD = 3;
const POTTERS = 0.75;

type Plan = { doors: number[][]; goods?: unknown; w: number; d: number; x: number; z: number };
const plan = (i: number): Plan => PLANS[HAMLET[i].house] as unknown as Plan;
/** Where a point of a house's plan is in the valley. */
export const place = (i: number, u: number, v: number): Spot => {
	const { x, z, yaw } = HAMLET[i];
	const [c, n] = [Math.cos(yaw), Math.sin(yaw)];
	return { x: x + u * c + v * n, z: z - u * n + v * c };
};
/** The smithy's shed on its plan: how high the ground, the face of the anvil and the rim of the forge are over its floor, where the bellows' nose is, and where the smith stands at each. */
export const WORKS = {
	house: SMITHY,
	ground: 0.15,
	anvil: { u: 0.88, y: 1.02, v: 0.05, stands: { u: 0.88, v: -0.68 } },
	hearth: { u: -1.5, y: 0.82, v: 0.14 },
	bellows: { u: -2.3, v: 0.14, stands: { u: -3.86, v: 0.34 } },
};
const toward = (from: Spot, to: Spot) => Math.atan2(to.x - from.x, to.z - from.z);
export const apart = (a: Spot, b: Spot): number => Math.hypot(a.x - b.x, a.z - b.z);

/** A house's widest door: a place within it, and one before it. One without a door has both before the side toward the road. */
export function door(i: number): { inside: Spot; outside: Spot } {
	const { block: b } = HAMLET[i];
	const [widest] = [...plan(i).doors].sort((p, q) => q[4] - p[4]);
	if (widest) {
		const [u, v, du, dv] = widest;
		const { x, z, w, d } = plan(i);
		const out = Math.max(0, du ? w / 2 - (u - x) * du : d / 2 - (v - z) * dv) + BEFORE;
		return { inside: place(i, u - du * WITHIN, v - dv * WITHIN), outside: place(i, u + du * out, v + dv * out) };
	}
	const side = Math.sign(road(b.z) - b.x);
	const [c, n] = [Math.abs(Math.cos(b.yaw)), Math.abs(Math.sin(b.yaw))];
	const outside = { x: b.x + side * ((b.w * c + b.d * n) / 2 + 1), z: b.z };
	return { inside: outside, outside };
}

const kinds = (i: number, ...of: Good[0][]): Good[] => laid(goods(plan(i))).filter(([kind, , y]) => of.includes(kind) && y < 1);

/** Beside a seat or a bed, on the side furthest from `off`, or nearest the door. */
function by(i: number, [kind, u, , v, yaw]: Good, off?: Good): Spot {
	const { inside } = door(i);
	const out = ROOM[kind]!.w / 2 + 0.4;
	const far = off && place(i, off[1], off[3]);
	const worth = (p: Spot) => (far ? -apart(p, far) : apart(p, inside));
	const turns = kind === 'stool' ? [0, 1, 2, 3] : [0, 2];
	return turns
		.map((q) => yaw + (q * Math.PI) / 2)
		.map((a) => place(i, u + Math.sin(a) * out, v + Math.cos(a) * out))
		.sort((a, b) => worth(a) - worth(b))[0];
}

function seated(i: number, n: number): Post | null {
	const seats = kinds(i, 'stool', 'bench');
	if (!seats.length) return null;
	const seat = seats[n % seats.length];
	const [kind, u, y, v] = seat;
	const [table] = kinds(i, 'table').filter((t) => Math.hypot(t[1] - u, t[3] - v) < 2).sort((p, q) => Math.hypot(p[1] - u, p[3] - v) - Math.hypot(q[1] - u, q[3] - v));
	const at = by(i, seat, table);
	const on = place(i, u, v);
	const yaw = table ? toward(on, place(i, table[1], table[3])) : toward(on, at);
	return { ...at, yaw, house: i, pose: 'sit', on: { ...on, y: floor(i) + y + ROOM[kind]!.h + HIPS, yaw } };
}

function abed({ home: i, bed: which = 0 }: Villager): Post | null {
	const bed = kinds(i, 'bed')[which];
	if (!bed) return null;
	const [, u, y, v, turn] = bed;
	// The head of a bed is at its own -x, and one on their back has theirs at the figure's -z.
	const t = turn + HAMLET[i].yaw;
	const yaw = Math.atan2(Math.cos(t), -Math.sin(t));
	const middle = place(i, u, v);
	return { ...by(i, bed), yaw, house: i, pose: 'lie', on: { x: middle.x + Math.sin(yaw) * MIDDLE, y: floor(i) + y + ROOM.bed!.h + BACK, z: middle.z + Math.cos(yaw) * MIDDLE, yaw } };
}

/** How far apart those stand who have the same work in a house, in metres. */
const SIDE = 0.8;
const indoors = (i: number, n = 0): Post => {
	const { inside, outside } = door(i);
	const yaw = toward(inside, outside);
	return { x: inside.x - Math.cos(yaw) * SIDE * n, z: inside.z + Math.sin(yaw) * SIDE * n, yaw, house: i, pose: 'stand' };
};

/** Somewhere open about a place, `n` of them the same every time, with `room` about it. */
function about({ x, z }: Spot, n: number, from: number, room: number): Spot {
	for (let i = 0; i < 120; i++) {
		const [a, r] = [(n * 2.4 + i) * 2.399, from + i * 0.12];
		const at = { x: x + Math.sin(a) * r, z: z + Math.cos(a) * r };
		if (clearance(at) > room && Math.abs(at.x - road(at.z)) > 2.2 && LAMPS.every((l) => apart(l, at) > 1)) return at;
	}
	return { x, z };
}

/** The square is the road before the inn, and those who meet there stand in a ring. */
const SQUARE = (() => {
	const { outside } = door(INN);
	return { x: road(outside.z), z: outside.z };
})();
const RING = 2.1;

/** How much nearer their own door seems to one who runs, in metres. */
const OWN = 15;
/** How many times over each metre counts that a door is nearer to what they run from than to them. */
const PAST = 6;

/** Within which house one at `at` is safe from `threat`: soon got to, and not past it; if they run `out` already, one that is ahead of them and away from it, where there is any. */
export function refuge({ home }: Villager, at: Spot, threat: Spot, out?: Spot): Post {
	const worth = (i: number) => {
		const { outside } = door(i);
		const far = apart(at, outside);
		return far - (i === home ? OWN : 0) + PAST * Math.max(0, far - apart(threat, outside));
	};
	const all = HAMLET.map((_, i) => i).filter((i) => plan(i).doors.length).sort((a, b) => worth(a) - worth(b));
	const ahead = (i: number) => {
		const { x, z } = door(i).outside;
		const far = Math.max(apart(at, { x, z }), 1);
		const next = { x: at.x + (x - at.x) / far, z: at.z + (z - at.z) / far };
		return (x - at.x) * out!.x + (z - at.z) * out!.z > 0 && apart(next, threat) > apart(at, threat);
	};
	return indoors((out && all.find(ahead)) ?? all[0]);
}

/** How far one who is frightened sees that nothing is in their way, in metres, and by how much they turn aside from straight away where something is, in radians. */
const OPEN = 3;
const TURNS = [0, 0.4, -0.4, 0.8, -0.8, 1.2, -1.2, 1.5, -1.5];

/** Where one comes to who goes `far` from `at` along `way`, kept out of all that is solid. */
function gets(at: Spot, way: Spot, far: number): Spot {
	const to = { x: at.x, y: 0, z: at.z };
	// No step so long that it ends beyond a wall.
	for (let gone = 0; gone < far; gone += 0.25) {
		[to.x, to.z] = [to.x + way.x * 0.25, to.z + way.z * 0.25];
		footing.collide(to, 0.3);
	}
	return to;
}

/** Which way one out of doors runs from `threats`, the nearest first, until they know the way to their refuge: straight away, or as nearly so as there is room; null when there is none. */
export function flees(at: Spot, [by, ...others]: readonly Spot[], had?: Spot): Spot | null {
	const away = Math.atan2(at.x - by.x, at.z - by.z);
	// To the side they ran before, of two that are as good.
	const side = had && had.x * Math.cos(away) - had.z * Math.sin(away) < 0 ? -1 : 1;
	const near = others.filter((o) => apart(o, at) < OPEN * 3);
	for (let far = OPEN; far >= 1; far--)
		for (const turn of TURNS) {
			const [x, z] = [Math.sin(away + turn * side), Math.cos(away + turn * side)];
			const to = { x: at.x + x * far, z: at.z + z * far };
			if (clear(at, to) && !flooded(to.x, to.z) && near.every((o) => apart(o, to) >= apart(o, at))) return { x, z };
		}
	// Right by a wall, along it: to wherever they are pushed that is furthest off.
	let [best, most] = [null as Spot | null, apart(at, by)];
	for (const turn of TURNS) {
		const to = gets(at, { x: Math.sin(away + turn * side), z: Math.cos(away + turn * side) }, 0.5);
		const [far, off] = [apart(to, at), apart(to, by)];
		if (far > 0.25 && off > most && !flooded(to.x, to.z) && near.every((o) => apart(o, to) >= apart(o, at))) [best, most] = [{ x: (to.x - at.x) / far, z: (to.z - at.z) / far }, off];
	}
	return best;
}

/** Whether they can go on the way `out` they chose: nothing is in it, and it leads toward none of `threats`, the nearest first. */
export function onward(at: Spot, threats: readonly Spot[], out: Spot): boolean {
	const to = { x: at.x + out.x, z: at.z + out.z };
	return apart(gets(at, out, 1), to) < 0.1 && !flooded(to.x, to.z) && threats.every((o, k) => (k > 0 && apart(o, at) > OPEN * 3) || apart(o, to) >= apart(o, at));
}

/** What one is about while there is danger: where they run to, or where they stood when they drew; and how long until they think it over, in seconds. */
export interface Fear {
	fights: boolean;
	stood: Spot;
	to: Post;
	left: number;
	/** Which way they run until they know theirs, and how much longer they keep to it, in seconds. */
	out?: Spot & { keeps: number };
	/** Whether they chose another refuge already, rather than turn back. */
	turned?: boolean;
}

/** Until what hour one who was struck down keeps their bed. */
export interface Hurt {
	until: number;
	to: Post;
	lain: number;
}

/** The hour one is about again, and how long they lie in at least, in hours. */
const MENDED = 5;
const LAID_UP = 6;
export function struckDown(v: Villager, hours: number): Hurt {
	return { until: Math.ceil((hours + LAID_UP - MENDED) / 24) * 24 + MENDED, to: abed(v) ?? indoors(v.home), lain: 0 };
}

const nth = (v: Villager) => FOLK.indexOf(v);

/** What the hour asks of someone, as their row has it. */
export function task({ row, day }: Villager, hours: number): string {
	const hour = ((hours % 24) + 24) % 24;
	const stops = day ?? npcdb[row].routine.stops;
	return ([...stops].reverse().find((s) => s.hour <= hour) ?? stops[stops.length - 1]).task;
}

const settled = new Map<string, Post>();
/** Where someone is to be at an hour. */
export function post(v: Villager, hours: number): Post {
	const does = task(v, hours);
	const yard = does === 'work' && v.yard ? Math.floor(hours / POTTERS) % YARD : 0;
	const key = `${v.id} ${does} ${yard}`;
	const known = settled.get(key);
	if (known) return known;
	const made = found(v, does, yard);
	settled.set(key, made);
	return made;
}

const ERRANDS: Record<string, number> = { 'errand-food': INN, 'errand-merchant': MERCHANT, 'errand-banker': MERCHANT, 'errand-storage': LONGHOUSE };

function found(v: Villager, does: string, yard: number): Post {
	const n = nth(v);
	const near = (i: number) => apart(HAMLET[i].block, HAMLET[v.home].block) < WORTH;
	if (does === 'sleep') return abed(v) ?? indoors(v.home);
	if (does === 'work' && v.work !== undefined) {
		if (!v.yard) return indoors(v.work, FOLK.filter((o) => o.work === v.work && o.row === v.row).indexOf(v));
		if (v.row === 'smith') {
			const works = yard === 1 ? 'bellows' : 'anvil';
			const { stands, ...of } = WORKS[works];
			const at = place(v.work, stands.u, stands.v);
			return { ...at, yaw: toward(at, place(v.work, of.u, works === 'anvil' ? of.v : stands.v)), pose: 'stand', works };
		}
		const { outside } = door(v.work);
		const at = about(outside, n + yard * 7, 1.5 + yard, 0.4);
		return { ...at, yaw: (n + yard) * 2.1, pose: 'stand' };
	}
	const own = HAMLET[v.home].block;
	const meets = [...(near(INN) ? [SQUARE] : []), ...GREENS.filter((g) => apart(own, g) < ABOUT)].sort((a, b) => apart(own, a) - apart(own, b))[0];
	if (does === 'square' && meets) {
		const a = n * 2.4;
		const at = { x: meets.x + Math.sin(a) * RING, z: meets.z + Math.cos(a) * RING };
		return { ...at, yaw: toward(at, meets), pose: 'stand' };
	}
	const to = ERRANDS[does];
	if (to !== undefined && near(to)) return (to === INN && seated(INN, n)) || indoors(to);
	return seated(v.home, n) ?? indoors(v.home);
}

/** Where a horse is left by whoever goes to a place. */
export function hitch(to: Post): Spot {
	const at = to.house === undefined ? to : door(to.house).outside;
	return about(at, 1, 3, 1.1);
}

/** How far to their own side of the road's middle one goes, on foot and on a horse, and how far apart the places along it are, in metres. */
export const LANE = { foot: 1.4, horse: 1 };
const EACH = 8;
/** How far off one goes straight there rather than by the road, in metres. */
const NIGH = 25;
/** How far from a green one goes between places without the road, in metres. */
const ABOUT = 45;

function* lead(a: Spot, b: Spot): Search<Spot[]> {
	yield;
	return clear(a, b) ? [b] : ((yield* seekPath(a, b)) ?? [b]);
}

/** The way from one place outside to another, by the road unless they are near each other. */
export const outdoors = (a: Spot, b: Spot, lane: number): Spot[] => whole(seekOutdoors(a, b, lane));
/** The same, a step at a time. */
export function* seekOutdoors(a: Spot, b: Spot, lane: number): Search<Spot[]> {
	if (apart(a, b) < NIGH) return yield* lead(a, b);
	const straight = GREENS.some((g) => apart(a, g) < ABOUT && apart(b, g) < ABOUT) ? yield* seekPath(a, b) : null;
	if (straight) return straight;
	const on = Math.sign(b.z - a.z) || 1;
	const spot = (z: number) => ({ x: road(z) - on * lane, z });
	const way = [spot(a.z)];
	for (let z = a.z + on * EACH; (b.z - z) * on > EACH / 2; z += on * EACH) way.push(spot(z));
	const last = spot(b.z);
	return [...(yield* lead(a, way[0])), ...way.slice(1), ...(yield* lead(way[way.length - 1], last)), ...(yield* lead(last, b))];
}

/** How many straight ways are tried in one step of a search. */
const TRIES = 32;

/** How much higher than the floor one stands who has stepped onto something, and how far aside there may be room for them on the floor, in metres. */
const UP = 0.1;
const ASIDE = [0.04, 0.08];

/** Where a body that is to be at `at` stands, out of the walls and off a bench beside it: the grid lets a way go a little nearer to them, and one who takes short steps is stopped there by a corner. */
function out(at: Spot, y: number): Spot {
	const to = { x: at.x, z: at.z };
	footing.collide(to, GIRTH, y);
	if (footing.ground(to, GIRTH, y) <= y + UP) return to;
	for (const far of ASIDE) for (let k = 0; k < 8; k++) {
		const by = { x: to.x + Math.sin((k * Math.PI) / 4) * far, z: to.z + Math.cos((k * Math.PI) / 4) * far };
		const held = { ...by };
		footing.collide(held, GIRTH, y);
		if (apart(held, by) < 1e-6 && footing.ground(by, GIRTH, y) <= y + UP) return by;
	}
	return to;
}

/** The way from `a` to `b`, no more than a house apart, round what stands between for feet at `y`; null when there is none. */
function* threaded(a: Spot, b: Spot, y: number, middle: Spot, more: Solid[] = []): Search<Spot[] | null> {
	const ways = new Ways({ open: () => true, props: () => [], swung: () => 0 });
	yield* ways.lay(middle, [...(yield* seekStanding(middle, y)), ...more]);
	if (ways.clear(a, b)) return [b];
	const all = yield* ways.seek(out(a, y), b);
	if (!all) return null;
	const way: Spot[] = [];
	// Only where it turns.
	for (let at = a, k = 0, n = 0; k < all.length; ) {
		let far = all.length - 1;
		while (far > k && !ways.clear(at, all[far])) {
			far--;
			if (++n % TRIES === 0) yield;
		}
		way.push((at = all[far]));
		k = far + 1;
	}
	return [...way.map((at) => out(at, y)), b];
}

/** Stools are low enough to step onto, but nobody walks over one. */
const stools = (i: number): Solid[] => {
	if (!stooled.has(i))
		stooled.set(i, kinds(i, 'stool').map(([, u, , v]) => {
			const at = place(i, u, v);
			return { a: at, b: at, r: ROOM.stool!.w / 2 };
		}));
	return stooled.get(i)!;
};
const stooled = new Map<number, Solid[]>();

/** The way between two places in or just before a house. */
export const through = (i: number, a: Spot, b: Spot): Spot[] => whole(seekThrough(i, a, b));
function* seekThrough(i: number, a: Spot, b: Spot): Search<Spot[]> {
	return (yield* threaded(a, b, floor(i) + 0.02, { x: (a.x + b.x) / 2, z: (a.z + b.z) / 2 }, stools(i))) ?? [b];
}

/** Ways that are still looked for, each with what looks for it and puts it in. */
const sought = new WeakMap<Spot[], Seek>();
/** A way that is to be looked for a few steps each frame, and until it is found is what `way` has. */
export function later(search: Search<Spot[]>, way: Spot[] = []): Spot[] {
	const puts = function* (): Search<void> {
		const found = yield* search;
		way.splice(0, way.length, ...found);
	};
	sought.set(way, new Seek(puts()));
	return way;
}
/** Whether a way is found. Until then it is asked for among `all`, before the calm if it `presses` and after them if they are `afar`, or looked for at once where there are none. */
function finds(way: Spot[], all?: Turns, presses = false, afar = false): boolean {
	const seek = sought.get(way);
	if (!seek) return true;
	if (!all) whole(seek.search);
	else if (!seek.done) return all.asks(seek, presses, afar), false;
	return sought.delete(way);
}

/** How near a place on their way one on foot has been there, how near the last one, or any for one who runs from danger, how long they get no nearer before they look about them, in seconds, and how far off what they then make for is, in metres. */
const STEPS = 0.15;
const THERE = 0.35;
const LOOKS = 1.2;
/** The same for one who runs from danger. */
const HASTE = 0.4;
const ROUND = 8;
/** How long one out of the player's sight lets those who are in it go first, in seconds. */
const YIELDS = 10;
/** The most one goes on their own feet in a frame, in metres. */
const FRAME = 0.5;
/** How near where they are to be is near enough when they can get no nearer, in metres. */
const CLOSE = 0.8;

/** Where one who went from `a` to `b` was nearest to `to`. */
function nearest(a: Spot, b: Spot, to: Spot): Spot {
	const [dx, dz] = [b.x - a.x, b.z - a.z];
	const k = Math.max(0, Math.min(1, ((to.x - a.x) * dx + (to.z - a.z) * dz) / (dx * dx + dz * dz || 1)));
	return { x: a.x + dx * k, z: a.z + dz * k };
}

/** Someone's way on foot. */
export class Walk {
	private nearest = Infinity;
	private stuck = 0;
	/** How many places of the way round what held them up are left. */
	private round = 0;
	/** Whether one who runs from danger is let through what is before the next place, until they are there. */
	private lets = false;
	/** Where they were when they began to wait for their way. */
	private from: Spot | null = null;
	/** Where they were a frame ago. */
	private last: Spot | null = null;
	/** How long they have waited for it, in seconds. */
	private waited = 0;
	constructor(readonly way: Spot[]) {}

	/** Whether they stand there while their way is looked for. */
	get seeks(): boolean {
		return sought.has(this.way);
	}

	/** Which way to go from `at`, with feet at `y`, or null once they are there or while they look for their way, which is one of `all` that are looked for. `through` is when nothing else has got them on, and they are to be let through what is in the way. */
	step(at: Spot, y: number, dt: number, all?: Turns, presses = false, afar = false): { x: number; z: number; through: boolean } | null {
		const { way } = this;
		if (!finds(way, all, presses, afar && (this.waited += dt) < YIELDS)) return (this.from ??= { x: at.x, z: at.z }), null;
		// Not back to where it began, if they ran on meanwhile.
		if (this.from && apart(this.from, at) > STEPS) while (way.length > 1 && apart(way[1], at) < ROUND && clear(at, way[1])) this.pass();
		[this.from, this.waited] = [null, 0];
		let last = this.last && apart(this.last, at) < FRAME ? this.last : at;
		while (way.length) {
			// Each place only by what they walked since the one before, and the last by where they are.
			last = way.length > 1 ? nearest(last, at, way[0]) : at;
			if (apart(last, way[0]) >= (way.length > 1 && !presses ? STEPS : THERE)) break;
			this.pass();
		}
		this.last = { x: at.x, z: at.z };
		if (!way.length) return null;
		const far = apart(way[0], at);
		const looks = presses ? HASTE : LOOKS;
		this.stuck += dt;
		if (far < this.nearest - 0.1) [this.nearest, this.stuck] = [far, 0];
		if (this.stuck > looks && way.length === 1 && far < CLOSE) return this.pass(), null;
		if (this.stuck > looks && !this.round) {
			// To the last of what is near, for the next may be what they are held up by.
			let n = 1;
			while (n < way.length && apart(way[n], at) < ROUND) n++;
			sought.set(way, new Seek(this.rounds({ x: at.x, z: at.z }, y, n)));
			return this.step(at, y, 0, all, presses, afar);
		}
		const through = this.round > 0 && this.stuck > looks;
		this.lets ||= presses && through;
		return { x: (way[0].x - at.x) / far, z: (way[0].z - at.z) / far, through: through || this.lets };
	}

	/** Finds a way round to the `n`th place from here, and puts it in for those before that. */
	private *rounds(at: Spot, y: number, n: number): Search<void> {
		const { way } = this;
		const round = apart(way[n - 1], at) < ROUND * 1.5 ? yield* threaded(at, way[n - 1], y, at) : null;
		if (round) way.splice(0, n, ...round);
		[this.nearest, this.stuck, this.round] = [Infinity, 0, round?.length ?? 1];
	}

	private pass(): void {
		this.way.shift();
		[this.nearest, this.stuck, this.round, this.lets] = [Infinity, 0, Math.max(0, this.round - 1), false];
	}
}

/** How far from the smithy's middle one is among its posts, in metres. */
const SHED = 5;

/** The way on foot from where someone is, in the house `from` if any, to where they are to be. */
export const route = (at: Spot, from: number | undefined, to: Post): Spot[] => whole(seekRoute(at, from, to));
/** The same, a step at a time. */
export function* seekRoute(at: Spot, from: number | undefined, to: Post): Search<Spot[]> {
	if (from !== undefined && from === to.house) return yield* seekThrough(from, at, to);
	const shed = from === undefined && apart(at, HAMLET[SMITHY]) < SHED;
	if (shed && to.works) return yield* seekThrough(SMITHY, at, to);
	const way: Spot[] = [];
	let now = at;
	const go = (more: Spot[]) => {
		way.push(...more);
		now = way[way.length - 1] ?? now;
	};
	if (from !== undefined) go(yield* seekThrough(from, now, door(from).outside));
	if (shed) go(yield* seekThrough(SMITHY, now, door(SMITHY).outside));
	if (to.works) {
		go(yield* seekOutdoors(now, door(SMITHY).outside, LANE.foot));
		go(yield* seekThrough(SMITHY, now, to));
	} else if (to.house === undefined) go(yield* seekOutdoors(now, to, LANE.foot));
	else {
		go(yield* seekOutdoors(now, door(to.house).outside, LANE.foot));
		go(yield* seekThrough(to.house, now, to));
	}
	return way;
}

/** Someone who is to ride: which horse, by whose it is, whether they are to be in its saddle, and the way it is to go. */
export interface Rider {
	horse: string;
	up: boolean;
	way: Spot[];
	/** The nearest it has come to the next place on its way, and how long ago, in seconds. */
	nearest: number;
	stuck: number;
}

/** How near a place on its way a horse has been there, and how near the last one, in metres. */
const PASSES = 2.5;
const ARRIVES = 1.6;
/** How near the end it slows to a walk, in metres, and how long it gets no nearer before it looks for another way, in seconds. */
const SLOWS = 12;
const BALKS = 4;

/** What a rider asks of their horse to go the way they have; what is behind them of it is dropped. */
export function guide(rider: Rider, h: Pick<Horse, 'x' | 'z'>, r: Ride, dt: number, all?: Turns): Reins {
	const { way } = rider;
	const stands = { ahead: 0, spurs: false, looks: r.yaw };
	if (!finds(way, all)) return stands;
	const pass = () => {
		way.shift();
		[rider.nearest, rider.stuck] = [Infinity, 0];
	};
	while (way.length && apart(way[0], h) < (way.length > 1 ? PASSES : ARRIVES)) pass();
	if (!way.length) return stands;
	const far = apart(way[0], h);
	rider.stuck += dt;
	if (far < rider.nearest - 0.3) [rider.nearest, rider.stuck] = [far, 0];
	if (rider.stuck > BALKS) {
		const search = seekPath({ x: h.x, z: h.z }, way[0], STEEPEST);
		const rounds = function* (): Search<void> {
			const round = yield* search;
			pass();
			if (round) way.unshift(...round);
		};
		sought.set(way, new Seek(rounds()));
		return stands;
	}
	const want = toward(h, way[0]);
	const off = Math.atan2(Math.sin(want - r.yaw), Math.cos(want - r.yaw));
	const left = way.length > 3 ? SLOWS : far + way.slice(1).reduce((n, p, i) => n + apart(way[i], p), 0);
	r.walks = left < SLOWS || Math.abs(off) > 0.6;
	return { ahead: Math.abs(off) < 1.2 ? 1 : 0, spurs: false, looks: r.yaw, steer: Math.max(-1, Math.min(1, -off * 2)) };
}

/** What someone says, of the lines their row has for it; `roll` is 0 to 1. */
export function says({ row }: Villager, trigger: 'greet' | 'chatter' | 'asleep', roll: number): string {
	const all: readonly { trigger: string; messages: readonly string[] }[] = npcdb[row].flavor_text;
	// Some speak to another of the village by name.
	const lines = (all.find((f) => f.trigger === trigger)?.messages ?? []).filter((m) => !m.includes('{'));
	return gloss(lines[Math.min(lines.length - 1, Math.floor(roll * lines.length))] ?? '');
}
export const nameOf = ({ row }: Villager): string => gloss(npcdb[row].name);
