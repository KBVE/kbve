import { ease, recipes } from './craft';
import { Work, long } from './hide';
import { Setting } from './jewels';
import { actions, type Action } from './skill';

/** What an engineer bolts together of a carpenter's planks, at the same bench. */
export const BOLTED = recipes('engineering', 'workbench');
/** What a carpenter or an engineer makes. */
export const BUILT: ReadonlySet<string> = new Set([...actions('carpentry'), ...BOLTED].flatMap((a) => (a.outputs ?? []).map((o) => o.item_ref)));
type Roll = () => number;

/** Which of the ways of working wood each row is. */
export type Way = 'saw' | 'shave' | 'tiller' | 'bolt';
const WAYS: Record<string, Way> = { 'shave-arrows': 'shave', 'carve-staff-shaft': 'shave', 'build-barrel': 'shave', 'tiller-recurve-bow': 'tiller', 'dress-wood': 'shave' };
export const way = (a: Action): Way => WAYS[a.ref] ?? (BOLTED.includes(a) ? 'bolt' : 'saw');

/** How far to the side of its line a cut may go, how hard the grain pulls the saw off it and the player can lean against that, a second, all in half widths of a board. */
export const KERF = { narrow: 0.13, eased: 0.07 };
const PULLS = { least: 0.1, more: 0.12 };
const LEANS = 0.55;
/** How many times on its way along a board the grain turns. */
export const TURNS = 5;
/** How quickly the saw takes up what the grain asks of it, per second. */
const TAKES_UP = 5;

export type Sawn = 'idle' | 'saws' | 'strays';

/** A saw on its line: it goes on by itself while the button is held, the grain pulls it aside, and the player leans it back. */
export class Sawing extends Work {
	/** How far along the line the cut is, 0 to 1, and how far it is off the line. */
	cut = 0;
	off = 0;
	readonly wide: number;
	/** Which way the grain pulls in each part of the board, and how hard. */
	readonly grain: readonly number[];
	/** Where the cut has been: how far along, and how far off. */
	readonly been: [along: number, off: number][] = [[0, 0]];
	private readonly quick: number;
	private pull = 0;
	private lifted = false;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		this.wide = KERF.narrow + KERF.eased * ease(a, level);
		this.quick = 1 / long(a, level);
		const hard = PULLS.least + PULLS.more * Math.min(1, a.required_level / 20);
		let side = roll() < 0.5 ? -1 : 1;
		this.grain = Array.from({ length: TURNS }, () => (side = roll() < 0.75 ? -side : side) * hard * (0.7 + 0.6 * roll()));
	}

	get done(): number {
		return Math.min(1, this.cut);
	}

	/** `leans` is how hard the player leans to a side, -1 to 1. */
	step(dt: number, leans: number, holds: boolean): Sawn {
		if (!holds) this.lifted = false;
		if (!holds || this.lifted || this.finished || this.spoiled) {
			this.pull = 0;
			return 'idle';
		}
		this.pull += (this.grain[Math.min(TURNS - 1, Math.floor(this.cut * TURNS))] - this.pull) * (1 - Math.exp(-dt * TAKES_UP));
		this.off += (this.pull + Math.max(-1, Math.min(1, leans)) * LEANS) * dt;
		this.cut += this.quick * dt;
		if (Math.abs(this.off) > this.wide) {
			this.been.push([this.cut, this.off]);
			this.flaws++;
			// It is set back on the line for the next stroke.
			[this.lifted, this.off, this.pull] = [true, 0, 0];
			return 'strays';
		}
		const [last] = this.been[this.been.length - 1];
		if (this.cut - last > 0.02) this.been.push([this.cut, this.off]);
		return 'saws';
	}
}

/** How many parts a stave has along it, how many shavings come off each, how much of a part one stroke has to go over, and how far against the grain the knife may slip before it splits, as shares of a part. */
export const LENGTHS = 7;
const COATS = 2;
const STROKE = 0.55;
const SLIPS = 0.16;

export type Shaved = 'idle' | 'shaves' | 'curls' | 'splits';

/** A drawknife on a stave whose grain runs one way here and the other there: with the grain a shaving curls off, against it the wood splits. */
export class Shaving extends Work {
	/** Which way the grain runs in each part now, 1 or -1 along the stave, and how many shavings are still to come off it. */
	readonly grain: number[];
	readonly left: number[];
	private readonly spare: number;
	private readonly roll: Roll;
	private last: number | null = null;
	private part = -1;
	private went = 0;
	private back = 0;
	private lifted = false;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		this.roll = roll;
		this.spare = SLIPS * (1 + ease(a, level));
		this.left = Array.from({ length: LENGTHS }, () => COATS);
		let side = roll() < 0.5 ? -1 : 1;
		this.grain = this.left.map((_, k) => (side = k && roll() < 0.45 ? -side : side));
	}

	get done(): number {
		return 1 - this.left.reduce((n, l) => n + l, 0) / (LENGTHS * COATS);
	}

	/** `at` is where along the stave the knife is, 0 to 1, or null off it. */
	step(at: number | null, holds: boolean): Shaved {
		if (!holds) this.lifted = false;
		if (!holds || at === null || this.lifted || this.finished || this.spoiled) {
			[this.last, this.part] = [null, -1];
			return 'idle';
		}
		const from = this.last;
		this.last = at;
		const part = Math.max(0, Math.min(LENGTHS - 1, Math.floor(at * LENGTHS)));
		if (part !== this.part) [this.part, this.went, this.back] = [part, 0, 0];
		if (from === null || at === from || !this.left[part]) return 'idle';
		// Only what of the way lies in this part is counted for it.
		const edge = Math.max(part / LENGTHS, Math.min((part + 1) / LENGTHS, from));
		const by = (at - edge) * LENGTHS * this.grain[part];
		if (by > 0) this.went += by;
		else this.back -= by;
		if (this.back > this.spare) {
			this.flaws++;
			this.lifted = true;
			return 'splits';
		}
		if (this.went < STROKE) return 'shaves';
		[this.went, this.back] = [0, 0];
		this.left[part]--;
		// Under the first shaving the grain may run the other way, and the knife has to be lifted to see.
		if (this.left[part] && this.roll() < 0.35) {
			this.grain[part] *= -1;
			this.lifted = true;
		}
		return 'curls';
	}
}

/** How many parts of each limb bend on their own, and how much a scrape takes off, as a share of what a part's thickness should be. */
export const JOINTS = 3;
const SCRAPE = 0.1;
/** How much too thick a part may still be to bend well, for a beginner, and how much more for a master. */
const EVEN = { least: 0.055, more: 0.035 };

export type Tillered = 'thins' | 'weak';

/** A bow's stave on the tiller: each part of its limbs bends as its thickness lets it, and what is too stiff is scraped until both limbs bend alike. */
export class Tillering extends Work {
	/** How thick each part is next to what it should be, from the tip of one limb to that of the other. */
	readonly thick: number[];
	readonly even: number;
	private readonly whole: number;

	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super();
		this.even = EVEN.least + EVEN.more * ease(a, level);
		this.thick = Array.from({ length: JOINTS * 2 }, () => 1 + SCRAPE * Math.floor(roll() * 5) + 0.02 * (roll() - 0.5));
		// No two staves are right as they are cut.
		if (this.owes === 0) this.thick[0] = this.thick[JOINTS * 2 - 2] = 1 + SCRAPE * 3;
		this.whole = this.owes;
	}

	/** How many scrapes it still wants. */
	private get owes(): number {
		return this.thick.reduce((n, t) => n + (t - 1 > this.even ? Math.ceil((t - 1 - this.even) / SCRAPE) : 0), 0);
	}

	get done(): number {
		return this.whole ? 1 - this.owes / this.whole : 1;
	}

	/** How far each part bends, 1 being as far as it should. */
	get bends(): number[] {
		return this.thick.map((t) => 1 / t ** 3);
	}

	scrape(part: number): Tillered {
		if (this.thick[part] - 1 > this.even) {
			this.thick[part] -= SCRAPE;
			return 'thins';
		}
		// What is too thin already is not made thinner, only the bow weaker.
		this.flaws++;
		return 'weak';
	}
}

/** A frame drawn together by its bolts, more of them for heavier work: each turn of one pulls the boards its way, and they spring off it if they are pulled too far. */
export class Bolting extends Setting {
	constructor(a: Action, level: number, roll: Roll = Math.random) {
		super(a, level, roll, 4 + (a.required_level >= 4 ? 1 : 0) + (a.required_level >= 7 ? 1 : 0));
	}
}

/** The bow as it is bent, from the middle of its grip out along one limb and the other: where the end of each part is, for a limb `long` metres long whose parts each turn by `most` radians when they are right. */
export function limbs(bends: readonly number[], long: number, most: number): [left: [number, number][], right: [number, number][]] {
	const each = long / JOINTS;
	const run = (side: number, turns: readonly number[]): [number, number][] => {
		let [x, y, a] = [0, 0, 0];
		return turns.map((b) => {
			a += b * most;
			x += side * Math.cos(a) * each;
			y += Math.sin(a) * each;
			return [x, y];
		});
	};
	return [run(-1, bends.slice(0, JOINTS).reverse()), run(1, bends.slice(JOINTS))];
}
