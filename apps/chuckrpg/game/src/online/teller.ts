import { kept } from '../roster';
import { DEEDS, PAGE, SOURCES, type Deed, type Laying, type Own, type Sheet, type Tally, type Told, type Where } from '../tally';
import type { Some } from '../pack';
import type { Part } from '../piles';
import type { Zone } from './zone';

/** How many deeds may go at once, and how many a second after: the zone passes over what comes faster than all a page may send. */
const [BURST, PACE] = [20, 15];
export const PAGES = 64;
/** How often it may be told how the player is, in seconds. */
const FEELS = 0.5;

/** `ref:count` with commas between, as `ZoneClient.owns` has them. */
const counts = (all: string): Record<string, number> => Object.fromEntries(all.split(',').filter(Boolean).map((one) => [one.slice(0, one.lastIndexOf(':')), Number(one.slice(one.lastIndexOf(':') + 1))]));

/** `bag=ref:count` with semicolons between. A zone that has filled them tells of the empty ones too. */
const bagged = (all: string): Record<string, Record<string, number>> => Object.fromEntries(all.split(';').map((one) => [one.slice(0, one.indexOf('=')), counts(one.slice(one.indexOf('=') + 1))]));

/** Where a deed is from or to, as `place` of client/src/web.rs reads it. */
export function where(at: Where | undefined, ref = ''): string {
	if (!at) return '';
	if (at.kind === 'bag') return ['bag', at.id].join('\t');
	if (at.kind === 'lying') return ['lying', at.id || 0, at.page, at.seq, at.number].join('\t');
	if (at.kind !== 'shelf') return ['source', SOURCES[at.kind], at.id].join('\t');
	return ('take' in at ? ['take', at.id, at.take] : ['put', at.id, at.put.into, at.put.slot, ref]).join('\t');
}

/** One pile, as `one` of client/src/web.rs reads it. */
export const pile = ({ ref, count, wear = 0, print = '', sigil = '' }: Omit<Some, 'print' | 'sigil'> & { print?: number | string; sigil?: string }): string => [ref, count, Math.round(wear), print, sigil].join(':');

/** What a deed lays on the ground, as `heap` of client/src/web.rs reads it. */
export const laid = (heap: Laying | undefined): string => (heap ? [Number(heap.below), ...heap.at, heap.items.map(pile).join(';')].join('\t') : '');

/** What goes on piles or comes off them, as `piles` of client/src/web.rs reads it. */
export function piled(parts: readonly Part[] = []): string {
	const all = new Map<string, string[]>();
	for (const [name, ref, count, look] of parts) all.set(name, [...(all.get(name) ?? []), pile({ ref: ref as Some['ref'], count, ...look })]);
	return [...all].map(([name, items]) => `${name}>${items.join(';')}`).join('|');
}

/** `ref:count:wear:print:sigil` with commas between, or whatever else. */
const loose = (all: string, by = ','): Told[] =>
	all.split(by).filter(Boolean).map((one) => {
		const [item, count, wear, print, sigil] = one.split(':');
		return { item, count: Number(count), wear: Number(wear), ...(print && { print: Number(print) }), ...(sigil && { sigil }) };
	});

/** `table>gave>got` with bars between, and semicolons between the piles. */
const deals = (all: string): Sheet['deals'] =>
	all.split('|').map((one) => {
		const [table, gave, got] = one.split('>');
		return { table: Number(table), gave: loose(gave, ';'), got: loose(got, ';') };
	});

/** The same the other way. */
const heaps = (all: string): Sheet['piles'] =>
	all.split('|').filter(Boolean).map((one) => {
		const [name, items] = one.split('>');
		const [page, number] = name.split('.').map(Number);
		return { page, number, items: loose(items, ';') };
	});

/** One line of `ZoneClient.owns`. */
export function told(line: string): Own {
	const [page, ack, refused, done, ms, have, skills, vitals, bags, taken, dealt, lain] = line.split('\t');
	const own = { page: Number(page), ack: Number(ack), refused: refused ? refused.split(',').map(Number) : [], kept: Number(done), kept_ms: Number(ms) };
	if (have === undefined) return own;
	const [health, energy, mana] = (vitals ?? '').split(',').map(Number);
	return { ...own, sheet: { have: counts(have), skills: counts(skills ?? ''), vitals: vitals ? { health, energy, mana } : null, ...(bags && { bags: bagged(bags) }), ...(taken && { taken: loose(taken) }), ...(dealt && { deals: deals(dealt) }), piles: heaps(lain ?? '') } };
}

export interface Feels {
	health: number;
	energy: number;
	mana: number;
}

/** Tells the zone what an account's character does and how they are, and hears what it holds of them. */
export class Teller {
	/** Those yet to go on this line, in order. */
	private queue: Deed[] = [];
	private free = BURST;
	private since = 0;
	private felt = '';
	private names: Map<number, number> | null = null;
	private went = 0;

	constructor(
		private readonly zone: Pick<Zone, 'deed' | 'vitals' | 'owns'>,
		private readonly send: (frame: Uint8Array) => void,
		private readonly tally: Pick<Tally, 'tells' | 'owes' | 'hears' | 'drops'>,
		/** Whether the pages it names have the character go on elsewhere; then nothing it says is for this one. */
		private readonly elsewhere: (pages: number[]) => boolean = () => false,
	) {}

	/** There is a line: all that is owed goes again before anything new. */
	begins(): void {
		this.queue = this.tally.owes();
		this.names = this.queue.some(({ page, seq, filed }) => (page === PAGE ? seq <= this.went : filed)) ? new Map() : null;
		[this.free, this.since, this.felt] = [BURST, FEELS, ''];
		this.tally.tells = (deed) => {
			kept.done = deed.seq;
			this.queue.push(deed);
		};
	}

	ends(): void {
		this.tally.tells = null;
		this.queue = [];
		this.names = null;
	}

	/** Returns whether what the player has was put right. */
	hears(): boolean {
		let wrong = false;
		const all = this.zone.owns().map(told);
		if (this.elsewhere(all.map(({ page }) => page))) return false;
		for (const own of all) {
			this.names?.set(own.page, own.ack);
			if (own.sheet) this.sheds();
			wrong = this.tally.hears(own) || wrong;
		}
		kept.changed();
		return wrong;
	}

	private sheds(): void {
		const { names } = this;
		this.names = null;
		if (!names) return;
		const known = ({ page, seq }: Deed) => seq <= (names.get(page) ?? 0);
		this.queue = [...this.queue.filter(known), ...this.queue.filter((deed) => !known(deed))];
		if (names.size < PAGES) return;
		for (const page of new Set(this.queue.map((deed) => deed.page))) {
			const all = this.queue.filter((deed) => deed.page === page);
			const ack = names.get(page);
			if (page === PAGE || ack || !all.every(({ filed }) => filed && (ack === undefined || filed === 2))) continue;
			this.queue = this.queue.filter((deed) => !all.includes(deed));
			this.tally.drops(page, Math.max(...all.map(({ seq }) => seq)));
		}
	}

	/** Whether all that was done has gone. */
	get idle(): boolean {
		return !this.queue.length;
	}

	/** Goes at the end of each frame, once its deeds are counted. */
	tick(dt: number, { health, energy, mana }: Feels): void {
		this.free = Math.min(BURST, this.free + dt * PACE);
		for (; !this.names && this.queue.length && this.free >= 1; this.free--) {
			const { page, seq, kind, by, changes, learnt, from, to, heap, lain, again, gone } = this.queue.shift()!;
			if (page === PAGE) this.went = Math.max(this.went, seq);
			this.send(this.zone.deed(page === PAGE ? 0 : page, seq, DEEDS[kind], by, changes.map(([ref]) => ref), Int32Array.from(changes, ([, n]) => n), learnt.map(([skill]) => skill), Uint32Array.from(learnt, ([, xp]) => xp), where(from), heap ? 'lying\t0\t0\t0\t0' : where(to, changes[0]?.[0]), laid(heap), piled(lain ?? again ?? gone)));
		}
		this.since += dt;
		const feels = [health, energy, mana].map(Math.round).join();
		if (this.since < FEELS || feels === this.felt) return;
		[this.since, this.felt] = [0, feels];
		this.send(this.zone.vitals(health, energy, mana));
	}
}
