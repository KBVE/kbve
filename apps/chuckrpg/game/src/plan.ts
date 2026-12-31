import { dice, MODULES } from './dungeon';
import { hollow, join, across, AROUND, bypass, halled, KEPT, mix, paces, reach, Side } from './modules';
import { VAST } from './hollow';
import { type Road, survey } from './road';
import { dugFor, shaft } from './shaft';
import type { Shaft } from './lift';
import { floorOf, levelOf, type Stair, stairs, within as inLevel } from './stairs';

/** How often a module is wanted. This is what makes rooms and halls out of noise. */
const LIKING = { rock: 3000, inside: 300, edge: 150, corner: 100, way: 60, hall: 900, bend: 250, end: 10, fork: 120, odd: 1 };

/** Every module there can be. All are here, so whatever its neighbours ask for, one fits: it cannot fail or need a retry. */
const PIECES = Array.from({ length: 81 }, (_, i) => {
	const sides = [i % 3, Math.floor(i / 3) % 3, Math.floor(i / 9) % 3, Math.floor(i / 27)];
	return { sides, weight: liking(sides) };
});

function liking(sides: number[]): number {
	const wide = sides.filter((s) => s === Side.wide).length;
	const doors = sides.filter((s) => s === Side.door).length;
	const facing = (what: number) => (sides[0] === what && sides[2] === what) || (sides[1] === what && sides[3] === what);
	if (wide === 4) return LIKING.inside;
	if (wide === 3) return doors ? LIKING.way : LIKING.edge;
	if (wide === 2 && !facing(Side.wide)) return [LIKING.corner, LIKING.way, LIKING.odd][doors];
	if (wide) return LIKING.odd;
	if (doors === 2) return facing(Side.door) ? LIKING.hall : LIKING.bend;
	return [LIKING.rock, LIKING.end, 0, LIKING.fork, LIKING.odd][doors];
}

/**
 * The doorway in a block's north or west edge, as a module along it, or -1. Both blocks ask this, so they agree
 * without either being made. Every block has one to its east or its south, so the way on never ends; but none leads to another level.
 */
export function gate(seed: number, bx: number, bz: number, edge: 'north' | 'west'): number {
	const [x, z] = edge === 'north' ? [bx, bz - 1] : [bx - 1, bz];
	const south = mix(seed, x, z, 1) % 2 === 0;
	const salt = edge === 'north' ? 2 : 3;
	if (edge === 'west' && levelOf(bx) !== levelOf(bx - 1)) return -1;
	// One always leads from the first block of a cave to its cavern.
	const near = [inLevel(bx) || bz, inLevel(x) || z].some((off) => !off) && (hollow(seed, bx, bz) || hollow(seed, x, z));
	if (!near && south !== (edge === 'north') && mix(seed, bx, bz, salt) % 2) return -1;
	return mix(seed, bx, bz, salt + 2) % MODULES;
}

/** How many modules a hall is across. */
export const GREAT = 5;

/** Tries at a room in a block, and the least and most modules one is across. */
const TRIES = 7;
const LEAST = 2;
const MOST = 4;

/** Sets out rooms, walled all round but for a few doors, for the collapse to lead halls to. Returns which room each module is in, from 1, or 0; the first is a hall of `hall` modules across, if that is any. None is in `rock`. */
function rooms(roll: (n: number) => number, sides: Int8Array, hall: number, rock: number[]): Uint8Array {
	const inside = new Uint8Array(MODULES * MODULES);
	for (let t = 0, n = 0; t < TRIES; t++) {
		const great = hall > 0 && !t;
		const [w, d] = great ? [hall, hall] : [LEAST + roll(MOST - LEAST + 1), LEAST + roll(MOST - LEAST + 1)];
		const [x, z] = great ? [1 + roll(MODULES - hall - 1), 1 + roll(MODULES - hall - 1)] : [roll(MODULES - w + 1), roll(MODULES - d + 1)];
		const all = Array.from({ length: w * d }, (_, i) => (z + Math.floor(i / w)) * MODULES + x + (i % w));
		if (all.some((m) => inside[m] || rock.includes(m))) continue;
		n++;
		for (const m of all) inside[m] = n;
		const round: [number, number][] = [];
		for (const m of all)
			for (let s = 0; s < 4; s++) {
				if (sides[m * 4 + s] >= 0) continue;
				if (all.includes(across(m, s))) join(sides, m, s, Side.wide);
				else round.push([m, s]);
			}
		const doors = 2 + roll(2);
		round.forEach(([m, s]) => join(sides, m, s, Side.wall));
		for (let i = 0; i < doors && round.length; i++) join(sides, ...round.splice(roll(round.length), 1)[0], Side.door);
	}
	return inside;
}

/** Picks every module's sides: the one with least choice first, then its neighbours are held to it. */
function collapse(roll: (n: number) => number, sides: Int8Array): void {
	const done = new Uint8Array(MODULES * MODULES);
	for (let left = done.length; left > 0; left--) {
		let [best, most, ties] = [0, -1, 0];
		for (let m = 0; m < done.length; m++) {
			if (done[m]) continue;
			let known = 0;
			for (let s = 0; s < 4; s++) if (sides[m * 4 + s] >= 0) known++;
			if (known > most) [best, most, ties] = [m, known, 1];
			else if (known === most && roll(++ties) === 0) best = m;
		}
		const fits = PIECES.filter((p) => p.sides.every((side, s) => sides[best * 4 + s] < 0 || sides[best * 4 + s] === side));
		let pick = roll(fits.reduce((n, p) => n + p.weight, 0));
		const piece = fits.find((p) => (pick -= p.weight) < 0)!;
		done[best] = 1;
		piece.sides.forEach((side, s) => join(sides, best, s, side));
	}
}

/** One block in how many of the upper halls has a gate between two of its passages, and how many modules of walking it has to save. */
const GATED = 2;
const SAVES = 5;

/** The wall between two passages whose going saves most, as the module on the side that is come to first and which of its sides it is. One comes in at `heart`. */
function shortcut(sides: Int8Array, rock: number[], heart: number, free: (m: number) => boolean): { m: number; s: number } | null {
	const back = paces(sides, heart, rock);
	let [best, most]: [{ m: number; s: number } | null, number] = [null, SAVES - 1];
	for (let m = 0; m < MODULES * MODULES; m++) {
		if (!free(m)) continue;
		const far = paces(sides, m, rock);
		for (let s = 0; s < 4; s++) {
			const to = across(m, s);
			if (to < 0 || sides[m * 4 + s] !== Side.wall || !free(to) || back[to] <= back[m] || far[to] <= most) continue;
			[best, most] = [{ m, s }, far[to]];
		}
	}
	return best;
}

/** One block in how many has no road. */
const PATHLESS = 4;

/** A road between two of a block's doorways, or to stairs that go `down`, which always have one: it begins at those that come down from the valley, if any do. */
function way(roll: (n: number) => number, sides: Int8Array, rock: number[], doors: number[], down?: number, valley?: number): Road | null {
	if (down !== undefined && valley !== undefined) return survey(roll, sides, rock, valley, down, 0, true);
	if (down === undefined && roll(PATHLESS) === 0) return null;
	const ends = doors.filter((m) => m !== down);
	// Any corner will do for the far end where there is but one doorway.
	ends.push(...[0, MODULES - 2, (MODULES - 2) * MODULES, (MODULES - 2) * (MODULES + 1)]);
	// The first thing to be seen of the dungeon is to be a long way down it.
	const tries = down === undefined ? 1 : 4;
	for (let t = 0; t < ends.length * 2 * tries; t++) {
		const [from, to] = [ends[down === undefined ? roll(ends.length) : t % ends.length], down ?? ends[roll(ends.length)]];
		const road = survey(roll, sides, rock, from, to, down === undefined || t >= ends.length * 4 ? 0 : 3);
		if (road) return road;
	}
	return null;
}

/** Which of a block's modules lead where, before anything is dug. */
export interface Plan {
	/** What is left of the dice it was drawn up with. */
	roll: (n: number) => number;
	/** The four sides of every module. */
	sides: Int8Array;
	/** How each module is come to from where one comes in: less than 0 is rock. */
	back: Int16Array;
	/** Which room each module is in, from 1, or 0. */
	inside: Uint8Array;
	/** The modules that stairs and the lift take. */
	held: number[];
	wells: Stair[];
	sunk: Shaft;
	lift: ReturnType<typeof dugFor> | null;
	road: Road | null;
	/** The wall that a bolted gate is put in, if there is one. */
	cut: { m: number; s: number } | null;
	/** Whether its first room is a great hall, or a cavern. */
	great: boolean;
	vast: boolean;
}

/** Draws up one block, from nothing but the seed and where it is. */
export function plan(seed: number, bx: number, bz: number): Plan {
	const roll = dice(mix(seed, bx, bz, 0));
	const sides = new Int8Array(MODULES * MODULES * 4).fill(-1);
	const gates = [gate(seed, bx, bz, 'north'), gate(seed, bx + 1, bz, 'west'), gate(seed, bx, bz + 1, 'north'), gate(seed, bx, bz, 'west')];
	const last = MODULES - 1;
	const doors: number[] = [];
	for (let s = 0; s < 4; s++)
		for (let i = 0; i < MODULES; i++) {
			const m = [i, i * MODULES + last, last * MODULES + i, i * MODULES][s];
			sides[m * 4 + s] = i === gates[s] ? Side.door : Side.wall;
			if (i === gates[s]) doors.push(m);
		}
	const wells = stairs(seed, bx, bz);
	const sunk = shaft(seed);
	const lift = sunk.own === inLevel(bx) && sunk.bz === bz ? dugFor(sunk, dice(mix(seed, bx, bz, 50))(2) === 0) : null;
	const rock = [...wells.flatMap((s) => s.rock), ...(lift?.rock ?? [])];
	for (const m of rock) for (let s = 0; s < 4; s++) join(sides, m, s, Side.wall);
	for (const { entry } of wells) {
		join(sides, entry, 2, Side.door);
		doors.push(entry);
	}
	for (const m of lift?.room ?? [])
		for (let s = 0; s < 4; s++) join(sides, m, s, lift!.room.includes(across(m, s)) ? Side.wide : lift!.doors.some((d) => d.m === m && d.s === s) ? Side.door : Side.wall);
	// What no road, room or way dug through may take.
	const held = lift ? [...rock, ...lift.room] : rock;
	const { cave } = floorOf(bx);
	const great = halled(seed, bx, bz);
	const vast = hollow(seed, bx, bz);
	const road = cave || great ? null : way(dice(mix(seed, bx, bz, 20)), sides, held, doors, wells.find((s) => s.down)?.entry, wells.find((s) => s.from < 0)?.entry);
	const inside = rooms(roll, sides, great ? GREAT : vast ? VAST : 0, [...held, ...(road ? [...road.line, ...road.flanks.keys()] : [])]);
	collapse(roll, sides);
	if (lift) doors.push(...lift.doors.map((d) => d.past));

	// Every doorway is dug through to the largest part, and what still nobody can reach is filled in.
	const seen = new Set<number>();
	let [heart, size] = [0, 0];
	for (let m = 0; m < MODULES * MODULES; m++) {
		if (seen.has(m) || rock.includes(m)) continue;
		const before = seen.size;
		reach(sides, m, rock).forEach((b, i) => b >= 0 && seen.add(i));
		if (seen.size - before > size) [heart, size] = [m, seen.size - before];
	}
	if (road) heart = road.line[0];
	const ways = reach(sides, heart, held, true);
	for (const door of doors)
		for (let m = door; m !== heart && reach(sides, heart, rock)[door] < 0; m = ways[m]) {
			const s = AROUND.findIndex((_, i) => across(m, i) === ways[m]);
			if (!sides[m * 4 + s]) join(sides, m, s, Side.door);
		}
	if (road && wells.some((s) => s.down)) bypass(sides, road.line, (m) => road.flanks.has(m), rock);
	const back = reach(sides, heart, rock);
	for (const [m, { s }] of road?.flanks ?? []) {
		if (back[m] >= 0) join(sides, m, (s + 2) % 4, Side.door);
		else back[m] = KEPT;
	}

	const gated = !levelOf(bx) && !great && dice(mix(seed, bx, bz, 28))(GATED) === 0;
	const cut = gated ? shortcut(sides, rock, heart, (m) => back[m] >= 0 && back[m] !== KEPT && !inside[m] && !held.includes(m) && !road?.line.includes(m) && !road?.flanks.has(m)) : null;
	return { roll, sides, back, inside, held, wells, sunk, lift, road, cut, great, vast };
}
