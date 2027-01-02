/** What the zone's half of the contract holds of a character: what they have, and each bag, to the limits that are baked for it. */
import rules from '../zone/src/rules.json';
import { STAYS } from './loot';
import { ARROW, BROKEN, kind, size, type Some } from './pack';
import { PAGE, type Deed, type Laying, type Own, type Sheet, type Where } from './tally';

type Counts = Record<string, number>;
interface Spot {
	x: number;
	y?: number;
	z: number;
	below: boolean;
}
const ITEMS: Record<string, { worth: number; prints?: number; sigil?: boolean }> = rules.items;
const BAGS: Record<string, { cells: number; worn: number; first: Counts }> = rules.bags;

/** As `Bag::fits` of zone/src/sheet.rs: one of a kind alone in its pile may be worn, and takes no cell then. */
export function holds(name: string, have: Counts): boolean {
	let cells = 0;
	const spared: number[] = [];
	for (const [ref, n] of Object.entries(have)) {
		const [w, h] = size(ref);
		const most = kind(ref).max_stack ?? kind(ref).stacking?.pack_max ?? 1;
		cells += Math.ceil(n / most) * w * h;
		if ((n - 1) % most === 0) spared.push(w * h);
	}
	return cells - spared.sort((a, b) => b - a).slice(0, BAGS[name].worn).reduce((n, a) => n + a, 0) <= BAGS[name].cells;
}

const add = (to: Counts, ref: string, by: number) => {
	to[ref] = (to[ref] ?? 0) + by;
	if (!to[ref]) delete to[ref];
};

/** As zone/src/heaps.rs has it. How far off things may be laid and arrows shot, and from how near they are taken, and gathered by allies, on the ground and in height, in metres; how many heaps one may have and how many entries in all of them, and of arrows alone; how many entries a heap has; for how long each lies, in milliseconds; and how many one may lay and take at once, and a second. */
export const GROUND = { lays: [16, 40], shoots: [80, 40], takes: [6, 10], gathers: [25, 10], most: [60, 200], shot: [96, 100], entries: 32, lasts: 30 * 60 * 1000, burst: 120, pace: 4 };
/** What one may take in all of what was laid by those who are new. */
const WORTH = 50_000;

interface Heap {
	id: number;
	whose: Held;
	page: number;
	seq: number;
	at: Laying['at'];
	below: boolean;
	items: Map<number, Some>;
	until: number;
	young: boolean;
}
/** Whether something in it stays, so that it makes room for no other. */
const stays = ({ items }: Heap) => [...items.values()].some(({ ref }) => STAYS.has(ref));
const shot = (items: Iterable<Some>) => [...items].every(({ ref }) => ref === ARROW || ref === BROKEN);

const grounds = ({ heap, from }: Deed): boolean => !!heap || from?.kind === 'lying';

/** What lies on the ground, for all who play. */
export class Ground {
	readonly heaps = new Map<number, Heap>();
	private last = 0;
	constructor(readonly now: () => number = Date.now) {}

	lays(of: Omit<Heap, 'id' | 'until'>): Heap {
		const heap = { ...of, id: ++this.last, until: this.now() + GROUND.lasts };
		this.heaps.set(heap.id, heap);
		const arrows = shot(heap.items.values());
		const theirs = [...this.heaps.values()].filter((h) => h.whose === of.whose && shot(h.items.values()) === arrows);
		const [most, entries] = arrows ? GROUND.shot : GROUND.most;
		while (theirs.length > most || theirs.reduce((n, { items }) => n + items.size, 0) > entries) {
			const [{ id }] = theirs.splice(theirs.findIndex((h) => !stays(h)), 1);
			this.heaps.delete(id);
			of.whose.lies.push(this.line(id, of.whose));
		}
		return heap;
	}

	/** All that lies there still. */
	all(): Heap[] {
		for (const { items, until } of this.heaps.values()) if (until <= this.now()) for (const [number, { ref }] of [...items]) if (!STAYS.has(ref)) items.delete(number);
		return [...this.heaps.values()].filter(({ items }) => items.size);
	}

	/** As `ZoneClient.lies` has one for `who`. */
	line(id: number, who: Held, of?: { page: number; seq: number }): string {
		const heap = this.all().find((h) => h.id === id);
		const { page, seq } = of ?? (heap?.whose === who ? heap : { page: 0, seq: 0 });
		if (!heap) return [id, 0, page, seq, 0, 0, 0, 0, ''].join('\t');
		return [id, 0, page, seq, Number(heap.below), ...heap.at, [...heap.items].map(([number, { ref, count, wear = 0, print = '', sigil = '' }]) => [number, ref, count, wear, print, sigil].join(':')).join(';')].join('\t');
	}
}

export class Held {
	/** Where the player is, which none is held to where it is not said. */
	at: Spot | null = null;
	/** Where else they were in the last minute, which counts as well. */
	readonly been: Spot[] = [];
	/** Whether they were made less than a day ago, and what they may still take of what such have laid. */
	young = false;
	spare = WORTH;
	/** What came and waits until they may lay and take again. */
	waits: Deed[] = [];
	private readonly kept = new Map<number, number>();
	private pace = { left: GROUND.burst, ms: 0 };
	/** What was told of the ground since last asked. */
	lies: string[] = [];
	readonly bags: Record<string, Counts>;
	readonly acks = new Map<number, number>();
	/** The trades that were struck. */
	deals: Sheet['deals'];
	/** What lies for them alone, by its name. */
	piles = new Map<string, Some[]>();
	/** What each house has where, by what is taken or put. */
	readonly shelves = new Map<string, string>();
	constructor(
		public have: Counts = {},
		bags: Record<string, Counts> = {},
		readonly ground = new Ground(),
	) {
		this.bags = Object.fromEntries(Object.entries(BAGS).map(([name, { first }]) => [name, { ...(bags[name] ?? first) }]));
	}

	get sheet(): Sheet {
		return structuredClone({ have: this.have, bags: this.bags, skills: {}, pages: [...this.acks], ...(this.deals && { deals: this.deals }), piles: [...this.piles].map(([name, items]) => ({ page: Number(name.split('.')[0]), number: Number(name.split('.')[1]), items: items.map(({ ref, ...is }) => ({ item: ref, ...is })) })) });
	}

	/** Joins anew, and is told of all that lies there. */
	joins(): string[] {
		return ['anew', ...this.ground.all().filter(({ below }) => !this.at || below === this.at.below).map(({ id }) => this.ground.line(id, this))];
	}

	/** What is answered first on a line. */
	meets(): Own[] {
		this.waits = [];
		return [...[...this.acks.keys()].filter((page) => page !== PAGE).map((page) => this.own(page)), { ...this.own(PAGE), sheet: this.sheet }];
	}

	/** Weighs deeds and answers them, `lies` first: once for each page, and with the sheet only for the one that joined, if any was refused or an earlier page's. */
	answers(deeds: readonly Deed[], kept = false): Own[] {
		this.waits.push(...deeds);
		const pages = new Map<number, number[]>();
		for (let deed = this.waits[0]; deed && this.may(deed); deed = this.waits[0]) {
			this.waits.shift();
			const refused = pages.get(deed.page) ?? [];
			pages.set(deed.page, refused);
			const known = deed.seq <= (this.acks.get(deed.page) ?? 0);
			if (this.weighs(deed)) refused.push(deed.seq);
			else if (!known && grounds(deed)) this.pace.left--;
			if (kept) this.kept.set(deed.page, deed.seq);
		}
		const whole = [...pages].some(([page, refused]) => page !== PAGE || refused.length);
		const last = pages.get(PAGE) ?? (whole ? [] : null);
		pages.delete(PAGE);
		return [...[...pages].map(([page, refused]) => this.own(page, refused)), ...(last ? [{ ...this.own(PAGE, last), ...(whole && { sheet: this.sheet }) }] : [])];
	}

	private own(page: number, refused: number[] = []): Own {
		return { page, ack: this.acks.get(page) ?? 0, refused, kept: this.kept.get(page) ?? 0, kept_ms: 1 };
	}

	private may(deed: Deed): boolean {
		const now = this.ground.now();
		this.pace = { left: Math.min(GROUND.burst, this.pace.left + ((now - this.pace.ms) / 1000) * GROUND.pace), ms: now };
		return !grounds(deed) || deed.seq <= (this.acks.get(deed.page) ?? 0) || this.pace.left >= 1;
	}

	/** Returns why a deed is refused, or null where it is done or was before. */
	weighs(deed: Deed): string | null {
		const { page, seq, kind, changes, from, to, heap } = deed;
		if (seq <= (this.acks.get(page) ?? 0)) {
			const was = [...this.ground.heaps.values()].find((h) => h.whose === this && h.page === page && h.seq === seq);
			if (heap) this.lies.push(this.ground.line(was?.id ?? 0, this, { page, seq }));
			return null;
		}
		this.acks.set(page, seq);
		const lay = structuredClone(this.piles);
		const was = structuredClone([this.have, this.bags]) as [Counts, Record<string, Counts>];
		const why = heap ? this.lays({ page, seq, kind, changes, from, to, heap }) : from?.kind === 'lying' ? this.takes(kind, changes, from, to) : (this.does(kind, changes, from, to) ?? this.heaps(deed));
		if (why) {
			this.piles = lay;
			this.have = was[0];
			Object.assign(this.bags, was[1]);
		}
		return why;
	}

	/** As `Pile` of zone/src/sheet.rs. */
	private heaps({ kind, changes, lain = [], again = [], gone = [] }: Deed): string | null {
		if ((lain.length && kind !== 'laid') || (again.length && kind !== 'found') || (gone.length && (kind !== 'used' || changes.length))) return 'that is done with no pile';
		const sum = (all: typeof lain, ref: string) => all.reduce((n, [, of, count]) => n + (of === ref ? count : 0), 0);
		if (changes.some(([ref, by]) => sum(lain, ref) > Math.max(0, -by) || (again.length && sum(again, ref) !== by))) return 'not what is on the piles';
		const alike = (a: Omit<Some, 'ref' | 'count'>, b: Omit<Some, 'ref' | 'count'>) => a.print === b.print && Math.round(a.wear ?? 0) === Math.round(b.wear ?? 0) && a.sigil === b.sigil;
		for (const [name, ref, count, look = {}] of [...again, ...gone]) {
			let left = count;
			const has = this.piles.get(name) ?? [];
			for (const is of [(s: Some) => s.ref === ref && alike(s, look), (s: Some) => s.ref === ref, (s: Some) => ref === BROKEN && s.ref === ARROW])
				for (const some of has.filter(is)) {
					const n = Math.min(left, some.count);
					some.count -= n;
					left -= n;
				}
			if (left) return 'not as much on that pile';
			const rest = has.filter((s) => s.count);
			if (rest.length) this.piles.set(name, rest);
			else this.piles.delete(name);
		}
		for (const [name, ref, count, { wear, ...look } = {}] of lain) {
			const has = this.piles.get(name) ?? [];
			const some = { ref: ref as Some['ref'], count, ...look, ...(wear && { wear: Math.round(wear) }) };
			const same = has.find((s) => s.ref === ref && alike(s, some));
			if (same) same.count += count;
			else this.piles.set(name, [...has, some]);
		}
		return [...this.piles.values()].flat().length > 384 ? 'too much lies about' : null;
	}

	private near(at: Laying['at'], below: boolean, [far, high]: number[]): boolean {
		return !this.at || [this.at, ...this.been].some((b) => b.below === below && Math.hypot(at[0] - b.x, at[2] - b.z) <= far && Math.abs(at[1] - (b.y ?? 0)) <= high);
	}

	private lays({ page, seq, kind, changes, from, to, heap }: Pick<Deed, 'page' | 'seq' | 'kind' | 'changes' | 'from' | 'to' | 'heap'>): string | null {
		const { at, below, items } = heap!;
		if (kind !== 'laid' || to || from) return 'not of that kind';
		if (!items.length || items.length > GROUND.entries || !at.every(Number.isFinite)) return 'that is no heap';
		if (items.some(({ count, wear = 0 }) => !Number.isInteger(count) || count < 1 || wear < 0 || wear > 1e6)) return 'that is no heap';
		if (items.some(({ ref, print, sigil }) => !Object.hasOwn(ITEMS, ref) || (print !== undefined && !(print >= 0 && print < (ITEMS[ref].prints ?? 0))) || (sigil && !ITEMS[sigil]?.sigil))) return 'that is no heap';
		const sums: Counts = {};
		for (const { ref, count } of items) add(sums, ref, -count);
		if (JSON.stringify(Object.entries(sums).sort()) !== JSON.stringify([...changes].sort())) return 'not what is given up';
		if (!this.near(at, below, shot(items) ? GROUND.shoots : GROUND.lays)) return 'out of reach';
		const stay = this.ground.all().filter((h) => h.whose === this && stays(h));
		if (!shot(items) && (stay.length >= GROUND.most[0] || stay.reduce((n, h) => n + h.items.size, items.length) > GROUND.most[1])) return 'too much lies about';
		const why = this.does('laid', changes);
		if (why) return why;
		const { id } = this.ground.lays({ whose: this, page, seq, at, below, young: this.young, items: new Map(items.map((some, i) => [i + 1, { ...some }])) });
		this.lies.push(this.ground.line(id, this));
		return null;
	}

	private takes(kind: Deed['kind'], changes: Deed['changes'], from: Where & { kind: 'lying' }, to?: Where): string | null {
		if (kind !== 'moved' || changes.length !== 1 || (to && (to.kind !== 'bag' || !Object.hasOwn(this.bags, to.id)))) return 'not of that kind';
		const [[ref, by]] = changes;
		const heap = this.ground.all().find((h) => (from.id ? String(h.id) === from.id : h.whose === this && h.page === from.page && h.seq === from.seq));
		const some = heap?.items.get(from.number);
		const why = !some || some.ref !== ref || by <= 0 || some.count < by ? 'not there' : !this.near(heap!.at, heap!.below, to ? GROUND.gathers : GROUND.takes) ? 'out of reach' : heap!.young && ITEMS[ref].worth * by > this.spare ? 'more than so soon' : null;
		if (why) {
			this.lies.push(heap ? this.ground.line(heap.id, this) : this.ground.line(Number(from.id), this, from));
			return why;
		}
		add(to?.kind === 'bag' ? this.bags[to.id] : this.have, ref, by);
		if (to?.kind === 'bag' && !holds(to.id, this.bags[to.id])) return 'no room';
		if (heap!.young) this.spare -= ITEMS[ref].worth * by;
		some!.count -= by;
		if (!some!.count) heap!.items.delete(from.number);
		this.lies.push(this.ground.line(heap!.id, this));
		return null;
	}

	private does(kind: Deed['kind'], changes: Deed['changes'], from?: Where, to?: Where): string | null {
		for (const at of [from, to]) if (at?.kind === 'bag' && !Object.hasOwn(this.bags, at.id)) return 'no such bag';
		const of = (at?: Where): Counts => (at?.kind === 'bag' ? this.bags[at.id] : this.have);
		if (kind !== 'moved') {
			if (to || (from && (kind !== 'used' || from.kind !== 'bag'))) return 'not of that kind';
			for (const [ref, by] of changes) {
				if (from && by >= 0) return 'nothing is used up';
				add(of(from), ref, by);
			}
			return Object.values(of(from)).some((n) => n < 0) ? 'not as many' : null;
		}
		if ((!from && !to) || changes.some(([, by]) => by <= 0)) return 'nothing is moved';
		const shelf = (at: Where & { kind: 'shelf' }) => `${at.id} ${'take' in at ? at.take : JSON.stringify(at.put)}`;
		if (from?.kind === 'shelf') {
			if (changes.length !== 1 || changes[0][1] !== 1 || this.shelves.get(shelf(from)) !== changes[0][0]) return 'not there';
			this.shelves.delete(shelf(from));
		} else if (!from || from.kind === 'bag') {
			for (const [ref, by] of changes) add(of(from), ref, -by);
			if (Object.values(of(from)).some((n) => n < 0)) return 'not as many';
		}
		if (to?.kind === 'shelf') {
			if (this.shelves.has(shelf(to))) return 'not free';
			this.shelves.set(shelf(to), changes[0][0]);
			return null;
		}
		for (const [ref, by] of changes) add(of(to), ref, by);
		return to?.kind === 'bag' && !holds(to.id, this.bags[to.id]) ? 'no room' : null;
	}
}
