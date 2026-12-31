import { questdb } from './rows';
import type { Target } from './target';

/** Hunting contracts: so many of a kind to be put down, off the board at the inn. Their rows are in questdb. */

export type Job = keyof typeof questdb;
export interface Contract {
	ref: Job;
	day: number;
	had: number;
}

export const JOBS = Object.keys(questdb) as Job[];
/** From which level the harder ones are for. */
const HARDER = 20;
/** How near the player one has to fall for it to count, in metres, whoever strikes it down. */
const NEAR = 20;

export const known = (ref: string): ref is Job => ref in questdb;
export const asksOf = (ref: Job): number => questdb[ref].recommended_level;
const goal = (ref: Job) => questdb[ref].steps[0].objectives[0];
export const many = (ref: Job): number => goal(ref).required_amount;
export const whom = (ref: Job): 'timber-wolf' | 'skeleton' => goal(ref).target_refs[0];
export const signed = (ref: Job, day: number): string => `${ref}:${day}`;
export const filled = ({ ref, had }: Contract): boolean => had >= many(ref);

/** What hangs on the board on a day: one for anyone, and one of the harder ones. */
export const posted = (day: number): Job[] => [JOBS.filter((j) => asksOf(j) < HARDER), JOBS.filter((j) => asksOf(j) >= HARDER)].map((of) => of[day % of.length]);

/** Counts one that fell, if the contract is for its kind and not filled yet. Gives whether it did. */
export function counts(c: Contract, kind: string): boolean {
	if (filled(c) || kind !== whom(c.ref)) return false;
	c.had++;
	return true;
}

/** Sees who falls near the player. Whoever already lay there when they came is none of these. */
export class Falls {
	private readonly up = new WeakSet<Target>();

	update(all: Iterable<Target>, from: { x: number; y: number; z: number }): Target['kind'][] {
		const fell: Target['kind'][] = [];
		for (const t of all) {
			if (!t.fallen) this.up.add(t);
			else if (this.up.delete(t) && Math.hypot(t.at.x - from.x, t.at.y - from.y, t.at.z - from.z) < NEAR) fell.push(t.kind);
		}
		return fell;
	}
}
