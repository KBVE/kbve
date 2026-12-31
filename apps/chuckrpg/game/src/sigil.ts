import { itemdb } from './rows';
import { action, actions, type Action, type Done } from './skill';

type Bonuses = Readonly<Record<string, unknown>>;
const row = (ref: string) => (itemdb as Record<string, { equipment?: { slot: string; bonuses?: Bonuses } }>)[ref];

/** Every sigil the game has, by the work that binds it. */
const BINDS = new Map<string, Action>(actions('enchanting').flatMap((a): [string, Action][] => (a.ref.startsWith('bind-') && row(a.inputs![0].item_ref) ? [[a.inputs![0].item_ref, a]] : [])));
export const isSigil = (ref: string): boolean => BINDS.has(ref);
/** The work that binds one, and where what it is bound to is worn. */
export const binds = (sigil: string): Action => BINDS.get(sigil)!;
export const boundOn = (sigil: string): string => row(sigil).equipment!.slot;
/** How much of something one gives to whoever wears what it is bound to. */
export const lends = (sigil: string | undefined, name: string): number => Number((sigil && row(sigil)?.equipment?.bonuses?.[name]) || 0);

/** How likely a sigil is to take: what its row says, more the longer its light was on the mark, `held` being 0 to 1, and surely where it never left it. */
export const takes = (a: Action, held: number, spotless: boolean): number => {
	const { chance = 1 } = a.outputs?.[0] ?? {};
	return spotless ? 1 : chance + (1 - chance) * 0.6 * held * held;
};
/** How much of a piece's life is burnt off it by a sigil that does not take, 0 to 1. */
export const SCORCHES = 0.12;

/** How wide the mark is that the light has to be held on, as a share of half the page, for someone so far over what it asks. */
export const wide = (a: Action, ease: number): number => 0.17 - a.required_level * 0.0012 + 0.06 * ease;
/** How far the light strays from where it is held, as a share of half the page, and how it wanders: turns a second, across and up. */
const STRAYS = { least: 0.2, more: 0.3 };
const WANDERS = [[0.31, 0.43], [0.83, 0.67], [1.7, 1.37]] as const;
/** How much of its time it must be on the mark, in seconds of the row's, and how soon what was won is lost again off it, a second. */
const TAKES = 0.6;
const LOSES = 0.35;

/** A sigil's light over the piece it is bound to. It strays from where it is held, further as it sinks in, and has to be held against that. */
export class Holding {
	done = 0;
	/** How often it slid off the mark, and for how much of the time it was on it, 0 to 1. */
	slips = 0;
	private on = 0;
	private all = 0;
	private was = false;
	private t = 0;
	readonly mark: number;
	private readonly long: number;
	/** Where the light is, from the middle of the mark. */
	readonly at: [number, number] = [0, 0];

	constructor(
		readonly a: Action,
		ease: number,
		private readonly turns = Math.random() * 40,
	) {
		this.mark = wide(a, ease);
		this.long = ((a.duration_ms ?? 6000) / 1000) * TAKES;
	}

	get finished(): boolean {
		return this.done >= 1;
	}

	get held(): number {
		return this.all ? this.on / this.all : 0;
	}

	get spotless(): boolean {
		return this.finished && !this.slips;
	}

	/** How far it strays now from where it is held. */
	strays(): [number, number] {
		const far = STRAYS.least + STRAYS.more * this.done;
		const at = (k: 0 | 1) => WANDERS.reduce((n, w, i) => n + (Math.sin((this.t * w[k] + this.turns * (i + 1 + k * 0.37)) * Math.PI * 2) * [0.6, 0.3, 0.1][i]), 0) * far * Math.min(1, this.t / 1.2);
		return [at(0), at(1)];
	}

	/** Has it held at a place, or let go for null, for `dt` seconds. Says whether it is on the mark. */
	step(dt: number, to: readonly [number, number] | null): boolean {
		if (this.finished) return true;
		if (!to) {
			this.done = Math.max(0, this.done - LOSES * dt);
			if (this.was) this.slips++;
			return (this.was = false);
		}
		this.t += dt;
		const [x, y] = this.strays();
		[this.at[0], this.at[1]] = [to[0] + x, to[1] + y];
		const on = Math.hypot(...this.at) <= this.mark;
		if (this.was || this.on) this.all += dt;
		if (on) {
			this.on += dt;
			this.done = Math.min(1, this.done + dt / this.long);
		} else {
			if (this.was) this.slips++;
			this.done = Math.max(0, this.done - LOSES * dt);
		}
		return (this.was = on);
	}
}

export const BREAKS = action('enchanting', 'break-down-gear' as Done);
/** How many of the smith's marks a piece has to be read by, more on what is rarer. */
const MARKS: Record<string, number> = { common: 3, uncommon: 4, rare: 5, epic: 6, legendary: 6 };
/** How long each lights as they are shown, and between two, in seconds, less for someone at a higher level. */
const LIGHTS = 0.42;
/** How near one a touch has to land, as a share of half the page. */
export const NIGH = 0.2;
/** How many wrong marks spoil it. */
export const SPOILS = 3;

/** The marks a smith left in a piece, which light one after another, and have to be struck out in that order. */
export class Reading {
	readonly marks: readonly (readonly [number, number])[];
	readonly order: readonly number[];
	struck = 0;
	flaws = 0;
	private t = 0;
	private readonly each: number;

	constructor(rarity: string, ease: number, roll: () => number = Math.random) {
		const many = MARKS[rarity] ?? 3;
		this.each = LIGHTS * (1 + 0.5 * ease);
		// Around the piece, each in its own part of the ring.
		this.marks = Array.from({ length: many }, (_, k) => {
			const [a, r] = [((k + 0.25 + 0.5 * roll()) / many) * Math.PI * 2, 0.42 + 0.26 * roll()];
			return [Math.cos(a) * r, Math.sin(a) * r] as const;
		});
		const left = this.marks.map((_, k) => k);
		this.order = this.marks.map(() => left.splice(Math.floor(roll() * left.length), 1)[0]);
	}

	/** Whether they are still being shown. */
	get shows(): boolean {
		return this.t < this.each * (this.order.length + 0.5);
	}

	/** Which mark is lit now as they are shown, if any. */
	get lit(): number | null {
		const k = this.t / this.each - 0.5;
		return this.shows && k >= 0 && k % 1 < 0.75 ? (this.order[Math.floor(k)] ?? null) : null;
	}

	get finished(): boolean {
		return this.struck >= this.order.length;
	}

	get spoilt(): boolean {
		return this.flaws >= SPOILS;
	}

	get spotless(): boolean {
		return this.finished && !this.flaws;
	}

	step(dt: number): void {
		this.t += dt;
	}

	/** Has them shown again. */
	again(): void {
		this.t = 0;
	}

	/** Strikes one out at a place. Null where there is none there, or while they are shown. */
	strike(u: number, v: number): boolean | null {
		if (this.shows || this.finished || this.spoilt) return null;
		const at = this.marks.findIndex(([x, y]) => Math.hypot(x - u, y - v) < NIGH);
		if (at < 0 || this.order.indexOf(at) < this.struck) return null;
		if (this.order[this.struck] !== at) {
			this.flaws++;
			this.struck = 0;
			this.again();
			return false;
		}
		this.struck++;
		return true;
	}
}
