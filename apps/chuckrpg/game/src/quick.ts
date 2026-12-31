import { SPELLS, type Spell } from './sorcery';

/** How many spells are at the number keys. */
export const NINE = 9;
/** How long they are shown once one is chosen, in seconds. */
export const SHOWS = 2;

/** The spell at each number key, or null where there is none. */
export type Quick = (Spell | null)[];

/** What a save has at the number keys, or the first of the spells if it says nothing of them. */
export function quick(kept?: readonly (string | null)[]): Quick {
	if (!Array.isArray(kept)) return SPELLS.slice(0, NINE);
	const all = Array.from({ length: NINE }, (_, i) => SPELLS.find((s) => s === kept[i]) ?? null);
	return all.map((s, i) => (all.indexOf(s) === i ? s : null));
}

/** Puts a spell at a number. If it was at another, what was here goes there. */
export function put(all: Quick, spell: Spell, at: number): Quick {
	const was = all.indexOf(spell);
	return all.map((s, i) => (i === at ? spell : i === was ? all[at] : s));
}

/** The spell a step on from this one, round and round, past the numbers that have none. */
export function step(all: Quick, spell: Spell, way: number): Spell {
	const there = all.filter((s) => s !== null);
	const at = there.indexOf(spell);
	if (!there.length) return spell;
	return there[at < 0 ? (way > 0 ? 0 : there.length - 1) : (at + way + there.length) % there.length];
}

/** How far a wheel that runs smoothly turns for one step, in pixels, and how long it is still before it is a new turn, in milliseconds. */
const NOTCH = 100;
const STILL = 150;

/** Makes steps of what a wheel says, whether it goes by notches or runs smoothly. */
export class Wheel {
	private gone = 0;
	private last = -Infinity;

	/** Which way it has stepped, -1 or 1, or 0 while it has not. */
	turn(by: number, now: number): number {
		const anew = now - this.last > STILL || by * this.gone < 0;
		this.last = now;
		this.gone = anew ? by : this.gone + by;
		if (!by || (!anew && Math.abs(this.gone) < NOTCH)) return 0;
		// What began the turn has stepped already.
		this.gone = Math.sign(by) * 1e-6;
		return Math.sign(by);
	}
}
