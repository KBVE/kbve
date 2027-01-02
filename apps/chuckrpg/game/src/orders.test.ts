import { afterEach, describe, expect, it } from 'vitest';
import { dice } from './dungeon';
import { off } from './loot';
import { ARROW, BROKEN, Pack, own, type Ref, type Some } from './pack';
import { looks } from './piles';
import type { Save } from './save';
import { Skills } from './skill';
import { listed, strays } from './strays';
import { PAGE, lays, lifted, mend, takes, tally, type Deed, type Dealt, type Sheet, type Source } from './tally';
import { Held } from './zone.fixture';

type Drop = NonNullable<Save['drops']>[number];
type Look = Omit<Some, 'ref' | 'count'>;
const [SWORD, PHOTO, POTION] = ['bronze-sword', 'old-polaroid', 'potion'] as Ref[];
const EDGE = 'sigil-of-the-edge' as Ref;
const key = (some: Some | Drop) => [some.ref, ...Object.entries(own(some as Some)).map((of) => of.join('='))].join(' ');
/** So many of each thing, by what it is like. */
class Bag extends Map<string, number> {
	add(some: string, by: number): void {
		const n = (this.get(some) ?? 0) + by;
		if (n) this.set(some, n);
		else this.delete(some);
	}
	get list(): string[] {
		return [...this].map(([k, n]) => `${n} ${k}`).sort();
	}
}
const bagged = (all: Iterable<Some>): Bag => {
	const bag = new Bag();
	for (const some of all) bag.add(key(some), some.count);
	return bag;
};

/** The zone does not hear that an arrow broke where it lies before it is taken up. */
const whole = (all: Some[]): Bag => bagged(all.map((some) => (some.ref === BROKEN ? { ...some, ref: ARROW } : some)));

/** What each of the dead has on them that is of a kind with what the player has. */
const THEIRS: Some[] = [{ ref: SWORD, count: 1, wear: 7 }, { ref: PHOTO, count: 1, print: 3 }, { ref: POTION, count: 3 }, { ref: ARROW, count: 4 }];
const most = Object.fromEntries(THEIRS.map(({ ref, count }) => [ref, count]));

/** What the zone's numbers truly are, by what was put on its piles and came off them. */
class Truth extends Held {
	readonly has = new Bag();
	refuses: (deed: Deed) => boolean = () => false;
	override weighs(deed: Deed): string | null {
		if (deed.seq <= (this.acks.get(deed.page) ?? 0)) return super.weighs(deed);
		if (this.refuses(deed)) {
			this.acks.set(deed.page, deed.seq);
			return 'no';
		}
		const before = this.lie;
		const why = super.weighs(deed);
		if (why) return why;
		const after = this.lie;
		if (deed.lain) for (const [, ref, n, look] of deed.lain) this.has.add(key({ ref: ref as Ref, count: 1, ...look }), -n);
		else if (deed.again) {
			for (const [k, n] of before) this.has.add(k, n - (after.get(k) ?? 0));
			// An arrow that broke there comes off the pile as what it is.
			const broke = deed.again.reduce((n, [, ref, by]) => n + (ref === BROKEN ? by : 0), 0) - ((before.get(key({ ref: BROKEN, count: 1 })) ?? 0) - (after.get(key({ ref: BROKEN, count: 1 })) ?? 0));
			this.has.add(key({ ref: BROKEN, count: 1 }), broke);
			this.has.add(key({ ref: ARROW, count: 1 }), -broke);
		} else for (const [ref, by] of deed.changes) this.has.add(key({ ...(deed.kind === 'moved' && THEIRS.find((some) => some.ref === ref)), ref: ref as Ref, count: 1 }), by);
		return null;
	}
	get lie(): Bag {
		return bagged([...this.piles.values()].flat());
	}
}

interface Ways {
	/** A page that goes on from the save before the last, with what the browser has of deeds, or without them as another browser would. */
	old?: boolean;
	other?: boolean;
	/** The zone refuses what falls, or the laying of anything. */
	finds?: boolean;
	lays?: boolean;
	falls?: boolean;
	trades?: boolean;
	arrows?: boolean;
	/** One of the dead is searched, who has such things too. */
	body?: boolean;
	/** Things lie there for as long as they may. */
	ends?: boolean;
}

function plays(seed: number, may: Ways, steps: number) {
	const roll = dice(seed * 7919 + 1);
	const any = <T>(of: readonly T[]): T => of[roll(of.length)];
	const did: string[] = [];
	const zone = new Truth();
	const start: Some[] = [
		{ ref: SWORD, count: 1 },
		{ ref: SWORD, count: 1, sigil: EDGE },
		{ ref: SWORD, count: 1, wear: 4 },
		{ ref: PHOTO, count: 1, print: 1 },
		{ ref: PHOTO, count: 1, print: 2 },
		{ ref: POTION, count: 5 },
		...(may.arrows ? [{ ref: ARROW, count: 5 }] : []),
	];
	const fresh = () => new Pack({ grids: { pack: { width: 40, height: 40, placed: [] } }, worn: { by_slot: {} } });
	let pack = fresh();
	const adds = (of: Pack, { ref, count, print, wear, sigil }: Some) => of.add(ref, count, print, wear, sigil);
	for (const some of start) {
		adds(pack, some);
		zone.have[some.ref] = (zone.have[some.ref] ?? 0) + some.count;
		zone.has.add(key(some), some.count);
	}
	let drops: Drop[] = [];
	const fallen = new Set<string>();
	let dead = 0;
	let body: (Pack & { from: Source }) | null = null;
	/** How many there should be but for arrows, whatever the sheet says, and by the number of a pile how many of it ran out and how many the zone would not have there. */
	const counts = (all: Iterable<Some | Drop>) => [...all].reduce((n, { ref, count = 1 }) => n + (ref === ARROW || ref === BROKEN ? 0 : count), 0);
	const due = { all: counts(start), unfound: 0, ended: new Bag(), refused: new Bag() };
	const spills = () => {
		if (!body) return;
		const on = body.grid.placed.map(({ item }): Some => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) }));
		return off(body.from, body.pile, on).flatMap(({ count, ...one }) => Array.from({ length: count }, () => ({ ...one, at }) as Drop));
	};
	let wire: Deed[] = [];
	const at = { x: 0, y: 0, z: 0 };
	const lies = (some: Some, pile?: string) => void drops.push({ ...some, ...(pile && { pile }), at } as Drop);
	const opens = (owes: Deed[] = [], dealings = {}, drawn = {}) => {
		tally.tells = null;
		tally.strays = () => strays({ aside: { drops } as never, lies: {} as never, pack }, body ? [body] : []);
		tally.relays = (all) => all.forEach(({ pile, some }) => lies(some, pile));
		tally.opens({ pack, skills: new Skills() }, owes, drawn, dealings);
		wire = [];
	};
	opens();
	zone.acks.set(PAGE, tally.told![1]);
	const saves = () => {
		tally.tidies();
		const had = new Pack(structuredClone(pack.kept));
		const over = had.holds(pack.offered?.grid.placed.map(({ item }) => item) ?? []);
		return JSON.stringify({ kept: had.kept, drops: [...drops, ...(spills() ?? [])], drawn: tally.drawn, deal: tally.dealt, settled: tally.settled, over: [...pack.thrown, ...over] });
	};
	let save = saves();
	/** Whether a page went on from an older save and has not heard since: what the mend took away lies nowhere until then. */
	let blind = false;
	const loads = (was: string, owed = true) => {
		// This page is called something else from here on, as the next one has a number of its own.
		const page = String(1 + roll(1e9));
		const as = <T>(of: T): T => JSON.parse(JSON.stringify(of).replaceAll(String(PAGE), page));
		const owes = owed ? as(tally.owes()) : [];
		body = null;
		const { kept, drops: lay, drawn, deal, settled, over } = as(JSON.parse(was)) as { kept: Pack['kept']; drawn: object; drops: Drop[]; deal: Dealt | null; settled: number[]; over: Some[] };
		for (const map of [zone.acks, (zone as unknown as { kept: Map<number, number> }).kept]) {
			const all = [...map];
			map.clear();
			for (const [of, n] of all) map.set(of === PAGE ? Number(page) : of, n);
		}
		zone.piles = new Map(as([...zone.piles]));
		save = save.replaceAll(String(PAGE), page);
		drops = lay;
		const right = mend(kept, {}, zone.sheet, owes, over, { deal, settled }, () => listed(drops));
		pack = new Pack(right.kept);
		pack.thrown.push(...right.over);
		opens(owes, { deal: deal && !right.settled.includes(deal.table) ? deal : null, settled: right.settled }, drawn);
	};
	const joins = () => {
		wire = tally.owes();
		tally.tells = (deed) => void wire.push(deed);
		for (const own of zone.meets()) tally.hears(own);
		blind = false;
		if (!tally.dealt) pack.regains();
	};
	/** The zone weighs so many, and the page hears of it or not. */
	const weighs = (most: number, hears = true) => {
		tally.hurries();
		const some = wire.splice(0, most);
		while (some.length) {
			const owns = zone.answers(some.splice(0, 1 + roll(4)), roll(2) > 0);
			if (hears) for (const own of owns) tally.hears(own);
		}
	};
	const things = () => pack.grid.placed.filter(({ item }) => ![ARROW, BROKEN].includes(item.item_ref as Ref));
	let table = 0;
	const ways: Record<string, () => void> = {
		put: () => {
			const all = pack.grid.placed;
			if (!all.length) return;
			const there = drops.map(({ pile }) => pile).filter((pile) => pile && !fallen.has(pile.split('.')[1]));
			// Only on a body does one put more to what is there.
			const pile = roll(2) || !there.length ? tally.calls() : any(there)!;
			const laid = any(all);
			const count = 1 + roll(laid.item.count);
			const some = { ref: laid.item.item_ref as Ref, count, ...own(laid.item) };
			lays(() => (laid.item.count -= count) || pack.scrap(laid), pile);
			for (let n = 0; n < count; n++) lies({ ...some, count: 1 }, pile);
			did.push(`put ${key(some)} ${pile}`);
		},
		take: () => {
			if (!drops.length) return;
			const { pile, at: _, from, ...of } = any(drops);
			const some = of as Some;
			const n = drops.findIndex((d) => d.pile === pile && d.from?.id === from?.id && key(d) === key(some));
			takes(from && { ...from, most }, () => adds(pack, { ...some, count: 1 }), '', pile);
			if ((drops[n].count ?? 1) > 1) drops[n] = { ...drops[n], count: drops[n].count! - 1 } as Drop;
			else drops.splice(n, 1);
			did.push(`take ${key(some)} ${pile}`);
		},
		weigh: () => tally.tells && weighs(1 + roll(4)),
		unheard: () => {
			if (!tally.tells) return;
			weighs(1 + roll(4), false);
			tally.tells = null;
		},
		join: () => tally.tells || joins(),
		part: () => void (tally.tells = null),
		save: () => void (blind || (save = saves())),
		load: () => void (blind || loads((save = saves()))),
		...(may.old && { old: () => (loads(save), (blind = true)) }),
		...(may.other && { other: () => (loads(save, false), (blind = true)) }),
		...(may.falls && {
			fall: () => {
				const all: Some[] = Array.from({ length: 1 + roll(2) }, () => ({ ref: POTION, count: 1 }));
				const pile = tally.falls(all);
				fallen.add(pile!.split('.')[1]);
				for (const some of all) lies(some, pile);
				due.all += all.length;
				did.push(`falls ${all.length} ${pile}`);
			},
		}),
		...(may.body && {
			search: () => {
				if (!body) {
					body = Object.assign(fresh(), { from: { kind: 'foe' as const, id: `x${++dead}`, most }, pile: tally.calls() });
					for (const some of THEIRS) adds(body, some);
				}
				const on = body;
				// Something is put there, or taken, or both at once.
				const [puts, gets] = any([[1, 0], [1, 0], [0, 1], [0, 1], [1, 1]]);
				const [mine, theirs] = [puts && pack.grid.placed.length && any(pack.grid.placed), gets && on.grid.placed.length && any(on.grid.placed)];
				const gives = (from: Pack, laid: Pack['grid']['placed'][number], to: Pack) => {
					const some = { ref: laid.item.item_ref as Ref, count: 1 + roll(laid.item.count), ...own(laid.item) };
					did.push(`${to === on ? 'puts' : 'gets'} ${some.count} ${key(some)} ${on.pile}`);
					if (!(laid.item.count -= some.count)) from.scrap(laid);
					return () => adds(to, some);
				};
				takes(on.from, () => [...(mine ? [gives(pack, mine, on)] : []), ...(theirs ? [gives(on, theirs, pack)] : [])].forEach((lands) => lands()), '', on.pile);
			},
			rises: () => {
				drops.push(...(spills() ?? []));
				body = null;
			},
		}),
		...(may.arrows && {
			breaks: () => {
				const one = drops.find(({ ref }) => ref === ARROW);
				if (one) one.ref = BROKEN;
			},
			fades: () => {
				const n = drops.findIndex(({ ref, pile }) => pile && (ref === ARROW || ref === BROKEN));
				if (n >= 0) drops.splice(n, 1);
				if (roll(2)) tally.tidies();
			},
		}),
		...(may.ends && {
			end: () => {
				const lie = drops.filter(({ pile }) => pile);
				if (!lie.length) return;
				// One that was reached for lies there a little longer than the rest of its pile.
				const one = any(lie);
				const some = any([[one], lie.filter(({ pile }) => pile === one.pile), lie]);
				drops = drops.filter((d) => !some.includes(d));
				due.all -= counts(some);
				for (const d of some) due.ended.add(d.pile!.split('.')[1], counts([d]));
				did.push(`ends ${some.map((d) => `${key(d)} ${d.pile}`)}`);
				if (roll(2)) tally.tidies();
			},
		}),
		...(may.trades && {
			trade: () => {
				if (!tally.tells || !things().length) return;
				weighs(Infinity);
				weighs(Infinity);
				if (tally.owes().some((d) => d.seq > (zone.acks.get(d.page) ?? 0)) || !things().length) return;
				const { item } = any(things());
				const gave: Some = { ref: item.item_ref as Ref, count: 1, ...own(item) };
				const got: Some = { ref: SWORD, count: 1, wear: 1 + roll(9) };
				const told = ({ ref, ...is }: Some) => ({ item: ref as string, ...is });
				const deal = { table: ++table, gave: [gave], got: [got] };
				pack.offered = fresh();
				pack.offered.grid.placed.push(...pack.grid.placed.splice(pack.grid.placed.findIndex((laid) => laid.item === item), 1));
				tally.trades(deal);
				did.push(`trade ${key(gave)} for ${key(got)}`);
				// The line goes, and it never came to that.
				if (!roll(5)) return void (tally.tells = null);
				(zone.deals ??= []).push({ table, gave: [told(gave)], got: [told(got)] });
				zone.have[gave.ref]--;
				if (!zone.have[gave.ref]) delete zone.have[gave.ref];
				zone.have[got.ref] = (zone.have[got.ref] ?? 0) + 1;
				zone.has.add(key(gave), -1);
				zone.has.add(key(got), 1);
				if (!roll(3)) return void (tally.tells = null);
				tally.trades({ ...deal, done: true });
				tally.hears({ page: PAGE, ack: zone.acks.get(PAGE) ?? 0, refused: [], kept: 0, kept_ms: 1, sheet: zone.sheet });
				pack.regains();
			},
		}),
	};
	const weighed = zone.weighs.bind(zone);
	zone.weighs = (deed) => {
		const no = weighed(deed);
		if (no) for (const [pile, ref, count] of deed.lain ?? []) due.refused.add(pile.split('.')[1], counts([{ ref: ref as Ref, count }]));
		return no;
	};
	zone.refuses = (deed) => {
		const no = !!((may.finds && deed.kind === 'found' && !deed.again && roll(2)) || (may.lays && deed.kind === 'laid' && !roll(3)));
		if (no) {
			did.push(`refused ${deed.seq} ${deed.kind}`);
			if (deed.kind === 'found') due.unfound += deed.changes.reduce((n, [, by]) => n + by, 0);
		}
		return no;
	};
	const names = [...Object.keys(ways), ...(may.body ? ['search', 'search', 'search', 'search', 'search'] : [])];
	for (let i = 0; i < steps; i++) {
		const way = any([...names, 'put', 'take', 'take', 'weigh', 'weigh']);
		did.push(way);
		ways[way]();
	}
	zone.refuses = () => false;
	if (!tally.tells) joins();
	for (let i = 0; i < 9; i++) weighs(Infinity);
	saves();
	for (let i = 0; i < 3; i++) weighs(Infinity);
	ways.rises?.();
	const [named, loose] = [true, false].map((is) => drops.filter(({ pile, from }) => !from && !!pile === is).map((d): Some => ({ ...own(d as Some), ref: d.ref, count: d.count ?? 1 })));
	const has = [...looks(pack).values()].filter(({ ref }) => start.some((s) => s.ref === ref) || ref === BROKEN);
	const sum = (all: Iterable<number>) => [...all].reduce((a, b) => a + b, 0);
	return { did, page: [bagged(has).list, whole(named).list], zone: [zone.has.list, whole([...zone.piles.values()].flat()).list], count: [sum(Object.values(zone.have)), sum(zone.has.values())], loose: loose.length, there: counts(has) + counts(drops), least: due.all - due.unfound, most: due.all + sum([...due.ended].map(([pile, n]) => Math.min(n, due.refused.get(pile) ?? 0))) };
}

afterEach(() => {
	tally.tells = null;
	tally.strays = () => [];
	tally.relays = () => {};
});

describe('whatever comes at once', () => {
	const ways: Record<string, Ways> = {
		'one save, refused or not': { lays: true, arrows: true },
		'what falls': { falls: true, lays: true },
		'what falls and is refused': { falls: true, lays: true, finds: true },
		'older saves': { old: true, arrows: true },
		'older saves and refusals': { old: true, lays: true },
		'another browser': { old: true, other: true, lays: true, arrows: true },
		'what falls, and older saves': { old: true, other: true, falls: true, lays: true },
		'one of the dead with the same on them': { body: true, arrows: true },
		'one of the dead with the same on them, and refusals': { body: true, lays: true, arrows: true },
		trades: { trades: true, lays: true },
		'what runs out': { ends: true, arrows: true },
		'what fell and runs out': { ends: true, falls: true },
		'what fell and runs out, and its laying is refused': { ends: true, falls: true, lays: true },
		'what runs out, and refusals': { ends: true, lays: true, arrows: true },
		'what fell and runs out, and is refused': { ends: true, falls: true, lays: true, finds: true },
		'what runs out, and one of the dead with the same': { ends: true, body: true, arrows: true },
		'what runs out, and trades': { ends: true, trades: true },
		'trades and older saves': { trades: true, lays: true, old: true, other: true },
	};
	it.each(Object.entries(ways))('is had once and as it was: %s', (_, may) => {
		for (let seed = 1; seed <= 300; seed++) {
			const { did, page, zone, count, loose, there, least, most } = plays(seed, may, 6 + (seed % 35));
			const why = `${seed}: ${did.join(' | ')}`;
			expect(page, why).toEqual(zone);
			expect(count[0], why).toBe(count[1]);
			// Only what was never laid is back after its time, and nothing is short but what was not to be found.
			if (!may.old && !may.body && !may.trades) expect(there >= least && there <= most, `${there} of ${least} to ${most}, ${why}`).toBe(true);
			// What was found and refused lies there, but nobody has count of it.
			if (!may.finds) expect(loose, why).toBe(0);
		}
	});
});
