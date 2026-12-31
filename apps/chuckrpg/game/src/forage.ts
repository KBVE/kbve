import { Vector3 } from 'three';
import { DAY } from './clock';
import { KINDS, bloom, chances, type Bed, type Bloom } from './flowers';
import type { Ref } from './pack';
import { action, type Action, type Done } from './skill';

/** Each kind of plant with something on it to pick: the action that does, and whether all of it goes with that or only its fruit. */
const WILD: Record<string, { does: Done; whole: boolean }> = {
	blueberry: { does: 'gather-berry', whole: false },
	strawberry: { does: 'gather-strawberry', whole: false },
	mushroom: { does: 'gather-mushroom', whole: true },
};
/** By its place in `KINDS`. */
const BY = KINDS.map(({ name }) => WILD[name] ?? null);
/** How long one that was picked is bare, in seconds. */
export const BARE = DAY / 2;
/** The least and the most there is on one. */
const BEARS = [2, 4] as const;
/** How far beside a plant a look may pass and still be at it, beyond what its own width gives, in metres. */
const SPARE = 0.08;

/** A plant with something to pick, by the spot of the grid it grows on. */
export interface Find extends Bloom {
	spot: string;
	does: Action;
	item: Ref;
	/** How much there is on it. */
	much: number;
	/** How high it is, in metres. */
	high: number;
}

/** What a spot of the grid goes by in a save. */
export const named = (i: number, j: number) => `${i},${j}`;
/** Whether all of a kind goes when it is picked. */
export const whole = (kind: number): boolean => !!BY[kind]?.whole;

/** All there is to pick within `reach` metres of a place. */
export function finds(bed: Bed, x: number, z: number, reach: number): Find[] {
	const out: Find[] = [];
	const n = Math.ceil(reach / bed.each) + 1;
	const [cx, cz] = [Math.floor(x / bed.each), Math.floor(z / bed.each)];
	for (let i = cx - n; i <= cx + n; i++)
		for (let j = cz - n; j <= cz + n; j++) {
			const b = bloom(bed, i, j);
			const wild = b && BY[b.kind];
			if (!b || !wild || Math.hypot(b.x - x, b.z - z) > reach) continue;
			const does = action('foraging', wild.does);
			out.push({ ...b, spot: named(i, j), does, item: does.outputs![0].item_ref as Ref, much: BEARS[0] + Math.floor(chances(i, j, 4)[0] * (BEARS[1] - BEARS[0] + 0.999)), high: (KINDS[b.kind].card[1] / 1000) * b.size });
		}
	return out;
}

const to = new Vector3();
/** Of some plants, the one looked at from `eye` along `look`, or null. `ground` is how high the land is at a place. */
export function sought(all: readonly Find[], eye: Vector3, look: Vector3, reach: number, ground: (x: number, z: number) => number): Find | null {
	let [best, least]: [Find | null, number] = [null, Infinity];
	for (const f of all) {
		to.set(f.x, ground(f.x, f.z) + f.high * 0.6, f.z).sub(eye);
		const along = to.dot(look);
		if (along <= 0 || to.length() > reach) continue;
		const beside = Math.sqrt(Math.max(0, to.lengthSq() - along * along));
		if (beside > Math.max(f.high, (KINDS[f.kind].card[0] / 2000) * f.size) * 0.7 + SPARE || beside >= least) continue;
		[best, least] = [f, beside];
	}
	return best;
}

/** What was picked, out of a save: for how many seconds yet each is bare. */
export const bare = (kept: Record<string, number> | undefined): Map<string, number> =>
	new Map(Object.entries(kept ?? {}).flatMap(([spot, left]) => (/^-?\d+,-?\d+$/.test(spot) && Number(left) > 0 ? [[spot, Math.min(BARE, Number(left))]] : [])));

/** Lets `dt` seconds go by for all that was picked. One whose time is up bears again once nobody by it would `see` it. Says whether any does. */
export function grows(picked: Map<string, number>, dt: number, see: (i: number, j: number) => boolean): boolean {
	const was = picked.size;
	for (const [spot, left] of picked) {
		const [i, j] = left > dt ? [0, 0] : spot.split(',').map(Number);
		if (left > dt || see(i, j)) picked.set(spot, Math.max(left - dt, 0.001));
		else picked.delete(spot);
	}
	return picked.size < was;
}
