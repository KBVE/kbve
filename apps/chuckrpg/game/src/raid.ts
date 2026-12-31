/** Raiders, whom the zone sends down the road into the village after dark. */
import type { Spot } from './dungeon';
import { road } from './valley';

/** Whether an id is a raider's, and which raid theirs is. */
export const raids = (id: string): boolean => id.startsWith('raid ');
export const raid = (id: string): string => id.split(' ')[1];

/** The road through the village as `sim/src/raid.rs` has it: how far along it the square is, how far off either way it begins, and how far apart its places are, in metres. */
export const SQUARE = 97;
const FAR = 90;
const EACH = 10;
export const ROAD: readonly Spot[] = Array.from({ length: (FAR * 2) / EACH + 1 }, (_, i) => ({ x: road(SQUARE - FAR + i * EACH), z: SQUARE - FAR + i * EACH }));

/** Between which hours they make for home. */
export const HOME = [4, 18.6] as const;
/** How near a place one is there, in metres. */
const THERE = 3;

/** Where a raider who sees nobody goes next: along the road to the square, or away from it by day. Null once they are there. */
export function bound(at: Spot, hours: number): Spot | null {
	const hour = ((hours % 24) + 24) % 24;
	const off = at.z - SQUARE;
	const goal = hour >= HOME[0] && hour < HOME[1] ? SQUARE + (off < 0 ? -FAR : FAR) : SQUARE;
	const left = goal - at.z;
	const z = at.z + Math.sign(left) * Math.min(Math.abs(left), EACH);
	const to = { x: road(z), z };
	return Math.hypot(to.x - at.x, to.z - at.z) < THERE ? null : to;
}

/** As `sim/src/raid.rs` has it: between which hours they set out and until when they may yet, every how many nights, how many come for one player, how near the square the player must be and how far from where they come, and how far aside and apart they go, in metres. */
export const SETS_OUT = [HOME[1], 19.1] as const;
export const LATEST = 23;
export const NIGHTS = 2;
export const MANY = 3;
export const NEAR = 130;
export const UNSEEN = 85;
const ASIDE = 0.8;
const APART = 1.6;

/** 0 to 1, the same for a night every time. */
export function chance(night: number): number {
	const n = Math.imul(night ^ 0x5bd1, 0x9e3779b9) >>> 0;
	return ((n ^ (n >>> 15)) >>> 0) / 0xffffffff;
}

/** Whether it is a night of raids, and late enough for one but not too late. */
export function due(hours: number): boolean {
	const [night, hour] = [Math.floor(hours / 24), hours % 24];
	return night % NIGHTS === 0 && hour >= SETS_OUT[0] + chance(night) * (SETS_OUT[1] - SETS_OUT[0]) && hour < LATEST;
}

/** Where those who raid a player at `at` begin, out of their sight, or null while they are too far from the village or too near where the raid would come from. */
export function musters(at: Spot): { x: number; z: number; aside: number }[] | null {
	const off = (p: Spot) => Math.hypot(p.x - at.x, p.z - at.z);
	const [first, last] = [ROAD[0], ROAD[ROAD.length - 1]];
	const from = off(first) > off(last) ? first : last;
	if (off(ROAD[(ROAD.length - 1) / 2]) > NEAR || off(from) < UNSEEN) return null;
	return Array.from({ length: MANY }, (_, n) => {
		const aside = n % 2 ? -ASIDE : ASIDE;
		return { x: from.x + aside, z: from.z + n * APART * (from === first ? -1 : 1), aside };
	});
}
