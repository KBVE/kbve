import { afterEach, describe, expect, it, vi } from 'vitest';
import rules from '../zone/src/rules.json';
import { strips } from './ally';
import { BAGS, laidOut, within } from './bags';
import { dice } from './dungeon';
import { ARROW, BROKEN, Pack, SWORD, printed, type Ref } from './pack';
import { where } from './online/teller';
import { itemdb } from './rows';
import { DEED } from './saddle';
import { Skills } from './skill';
import { PAGE, SOURCES, Tally, mend, tally, type Deed, type Sheet, type Source } from './tally';
import { across, all, change, suits } from './trade';
import { Held, holds } from './zone.fixture';

const REFS = Object.keys(itemdb) as Ref[];
const empty = () => new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
const has = (kept: Pack['kept'], name: string) => Object.fromEntries([...within(kept, BAGS.indexOf(name))].filter(([, n]) => n).sort());
const every = (kept: Pack['kept']) => Object.fromEntries(BAGS.map((name) => [name, has(kept, name)]));
const sorted = (all: Record<string, Record<string, number>>) => Object.fromEntries(Object.entries(all).map(([k, v]) => [k, Object.fromEntries(Object.entries(v).sort())]));
const total = (pack: Pack) => Object.fromEntries([...pack.grid.placed.map(({ item }) => item), ...Object.values(pack.worn.by_slot), ...(pack.hand ? [pack.hand.item] : []), ...pack.thrown.map(({ ref, count }) => ({ item_ref: ref, count }))].reduce((n, i) => n.set(i.item_ref, (n.get(i.item_ref) ?? 0) + i.count), new Map<string, number>()));
const said = ({ kind, from, to, changes }: Deed) => [kind, from && `${from.kind} ${from.id}`, to && `${to.kind} ${to.id}`, Object.fromEntries(changes)];

/** A page and the zone that holds its character, each deed weighed as it is told. */
function played(...some: [Ref, number][]) {
	const [t, pack, skills] = [new Tally(), empty(), new Skills()];
	for (const [ref, count] of some) pack.add(ref, count);
	t.opens({ pack, skills });
	const zone = new Held(total(pack));
	const sent: Deed[] = [];
	t.tells = (d) => {
		sent.push(d);
		expect(zone.weighs(d), JSON.stringify(d)).toBeNull();
	};
	const agrees = () => {
		t.tick(1);
		expect([sorted({ '': zone.have }), sorted(zone.bags)]).toEqual([sorted({ '': total(pack) }), every(pack.kept)]);
	};
	const hears = (sheet: Sheet) => {
		t.tick(1);
		const ack = zone.acks.get(PAGE) ?? 0;
		return t.hears({ page: PAGE, ack, refused: [], kept: 0, kept_ms: 1, sheet: { ...sheet, pages: [[PAGE, ack]] } });
	};
	return { t, pack, zone, sent, agrees, hears, told: () => (t.tick(1), sent.splice(0).map(said)) };
}

afterEach(() => {
	tally.tells = null;
	tally.opens({ pack: empty(), skills: new Skills() });
	vi.restoreAllMocks();
});

describe('a bag', () => {
	it.each(['ally 0', 'thrall'])('is empty once who had it falls, and all of it is on the body (%s)', (name) => {
		const { t, pack, agrees, told } = played();
		told();
		const had = has(pack.kept, name);
		const body = t.deed('laid', '', () => strips(pack.kept, name));
		const gone = Object.fromEntries(Object.entries(had).map(([ref, n]) => [ref, -n]));
		const all = told().map(([kind, from, to, changes]) => [kind, from, to, sorted({ a: changes as Record<string, number> }).a]);
		expect(all).toEqual([['moved', `bag ${name}`, undefined, had], ['laid', undefined, undefined, gone]]);
		expect(has(pack.kept, name)).toEqual({});
		body.give(body.grid.placed[0], pack);
		expect(told().map(([kind]) => kind)).toEqual(['found']);
		agrees();
	});

	it('is baked with what it holds and first has', () => {
		expect(Object.keys(rules.bags)).toEqual(BAGS);
		const { kept } = empty();
		for (const name of BAGS) {
			const { carried, worn } = laidOut(kept, name);
			const of = rules.bags[name as keyof typeof rules.bags];
			expect([of.cells, of.worn, of.first], name).toEqual([carried.grid.width * carried.grid.height, worn.length, has(kept, name)]);
			expect(holds(name, of.first), name).toBe(true);
		}
	});

	it('is told of nothing it first came with', () => {
		const { told, pack } = played(['coin', 3]);
		expect(told()).toEqual([]);
		expect(every(pack.kept)).toEqual(sorted(Object.fromEntries(Object.entries(rules.bags).map(([k, { first }]) => [k, first as Record<string, number>]))));
	});

	it.each(Array.from({ length: 10 }, (_, i) => i))('is as its deeds have it, whatever is done between it and the pack, and never more than the zone lets it hold (%i)', (seed) => {
		const roll = dice(seed * 7919 + 5);
		const any = <T>(of: readonly T[]): T => of[roll(of.length)];
		const { t, pack, agrees, zone, sent } = played(['coin', 60], [ARROW, 12], ['potion', 5]);
		const chest: Source = { kind: 'prop', id: '0,0,3', most: { potion: 3 } };
		const one = () => laidOut(pack.kept, any(BAGS));
		const does: (() => unknown)[] = [
			() => pack.add(any(REFS), 1 + roll(4)),
			() => pack.add(any(['potion', 'coin', ARROW, 'riding-saddle', 'vanguard-helm', 'crystal-sword'] as Ref[]), 1 + roll(9)),
			() => pack.click(roll(10) + 0.5, roll(6) + 0.5),
			() => pack.throw(),
			() => t.deed('laid', '', () => pack.thrown.splice(0)),
			() => t.deed('laid', '', () => across(pack, one().carried, roll(4) + 0.5, roll(3) + 0.5)),
			() => t.deed('laid', '', () => change(pack, { name: '', ...any(one().worn) })),
			() => all(one().carried, pack),
			() => {
				const { carried, worn } = one();
				const [laid] = pack.grid.placed;
				const on = laid && worn.find((w) => suits(laid.item.item_ref, { name: '', ...w }));
				if (laid) t.deed('laid', '', () => (on ? pack.swap(laid, on.pack) : pack.give(laid, carried)));
			},
			() => one().carried.add(any(['potion', ARROW, BROKEN, 'coin'] as Ref[])),
			() => t.deed('moved', '', () => one().carried.add('potion'), chest),
			() => t.deed('used', '', () => one().carried.take('potion')),
			() => t.deed('laid', '', () => {
				const { carried, worn } = one();
				for (const p of [carried, ...worn.map((w) => w.pack)]) p.grid.placed.length = 0;
			}),
			() => {
				const [a, b] = [one().carried, one().carried];
				if (a.grid !== b.grid) all(a, b);
			},
		];
		for (let n = 0; n < 600; n++) {
			any(does)();
			if (roll(2)) t.tick(roll(2) ? 1 : 0.05);
			pack.news.length = 0;
			if (n % 40 === 0) agrees();
		}
		agrees();
		// Again after a restart, none of it counts twice.
		const [have, bags] = [structuredClone(zone.have), structuredClone(zone.bags)];
		for (const d of [...sent, ...t.owes()]) zone.weighs(d);
		expect([zone.have, zone.bags]).toEqual([have, bags]);
	});

	it('is as its deeds have it where all of them wait for a line', () => {
		const roll = dice(77);
		const { t, pack, zone } = played(['coin', 60], ['potion', 9]);
		t.tells = null;
		const theirs = laidOut(pack.kept, 'ally 1').carried;
		for (let n = 0; n < 400; n++) {
			const [ref, does] = [(['coin', 'potion', ARROW] as Ref[])[roll(3)], roll(5)];
			if (does === 0) pack.add(ref);
			else if (does === 1) pack.take(ref);
			else if (does === 2 && pack.count(ref) && !theirs.add(ref)) pack.take(ref);
			else if (does === 3 && theirs.take(ref)) pack.add(ref);
			else if (does === 4) t.deed('used', '', () => theirs.take(ref));
			t.tick(1);
		}
		for (const d of t.owes()) expect(zone.weighs(d), JSON.stringify(d)).toBeNull();
		expect([sorted({ '': zone.have }), sorted(zone.bags)]).toEqual([sorted({ '': total(pack) }), every(pack.kept)]);
	});

	it('gives by one deed what it has lost and the pack come by, and is filled by way of the player', () => {
		const { t, pack, told } = played(['potion', 2]);
		const theirs = laidOut(pack.kept, 'ally 0').carried;
		t.deed('laid', '', () => pack.give(pack.grid.placed[0], theirs));
		expect(told()).toEqual([['moved', undefined, 'bag ally 0', { potion: 2 }]]);
		t.deed('used', '', () => theirs.take('potion'));
		expect(told()).toEqual([['used', 'bag ally 0', undefined, { potion: -1 }]]);
		t.deed('laid', '', () => (theirs.grid.placed.length = 0));
		expect(told()).toEqual([['moved', 'bag ally 0', undefined, { potion: 1 }], ['laid', undefined, undefined, { potion: -1 }]]);
		theirs.add(ARROW);
		expect(told()).toEqual([['found', undefined, undefined, { arrow: 1 }], ['moved', undefined, 'bag ally 0', { arrow: 1 }]]);
		t.deed('moved', '', () => theirs.add('coin', 2), { kind: 'prop', id: '0,0,3', most: { coin: 2 } });
		expect(told()).toEqual([['moved', 'prop 0,0,3', undefined, { coin: 2 }], ['moved', undefined, 'bag ally 0', { coin: 2 }]]);
	});

	it('has what is sold out of it leave it first', () => {
		const { t, pack, told } = played();
		const theirs = laidOut(pack.kept, 'saddle:1').carried;
		theirs.add('potion', 2);
		told();
		t.deed('sold', 'smith', () => {
			theirs.take('potion');
			pack.add('coin', 4);
		});
		expect(told()).toEqual([['moved', 'bag saddle:1', undefined, { potion: 1 }], ['sold', undefined, undefined, { potion: -1, coin: 4 }]]);
	});
});

describe('the zone', () => {
	const deed = (seq: number, of: Partial<Deed>): Deed => ({ page: 5, seq, kind: 'moved', by: '', changes: [['potion', 1]], learnt: [], ...of });
	const ally = { kind: 'bag', id: 'ally 0' } as const;

	it('refuses more than there is, a bag that is not, what a bag cannot hold, and a thing put in and sold as well', () => {
		const z = new Held({ potion: 1, 'vanguard-breastplate': 40 });
		const was = z.sheet;
		expect(z.weighs(deed(1, { from: ally }))).not.toBeNull();
		expect(z.weighs(deed(2, { to: { kind: 'bag', id: 'ally 7' } }))).not.toBeNull();
		expect(z.weighs(deed(3, { to: { kind: 'bag', id: 'constructor' } }))).not.toBeNull();
		expect(z.weighs(deed(4, { to: ally, changes: [['vanguard-breastplate', 40]] }))).not.toBeNull();
		expect(z.weighs(deed(5, { to: ally, changes: [['potion', -1]] }))).not.toBeNull();
		expect([z.have, z.bags]).toEqual([was.have, was.bags]);
		expect(z.weighs(deed(6, { to: ally }))).toBeNull();
		expect(z.weighs(deed(6, { to: ally })), 'sent again').toBeNull();
		expect(z.weighs(deed(7, { kind: 'sold', by: 'smith', changes: [['potion', -1], ['coin', 5]] }))).not.toBeNull();
		expect([z.have.potion, z.bags['ally 0'].potion]).toEqual([undefined, 1]);
	});
});

describe('a bag that is put right', () => {
	it('loses what is over and is given what is short, in the window it is open in, and nothing is told of it', () => {
		const { t, pack, zone, hears, told } = played(['potion', 2]);
		const open = laidOut(pack.kept, 'ally 0');
		open.carried.add('coin', 9);
		t.deed('laid', '', () => pack.give(pack.grid.placed[0], open.carried));
		told();
		const sheet = zone.sheet;
		sheet.bags!['ally 0'] = { coin: 4, 'iron-sword': 1, 'vanguard-helm': 1, apple: 3 };
		sheet.have = { diamond: 1 };
		expect(hears(sheet)).toBe(true);
		expect(has(pack.kept, 'ally 0')).toEqual({ apple: 3, coin: 4, 'iron-sword': 1, 'vanguard-helm': 1 });
		expect(open.carried.count('coin')).toBe(4);
		expect(open.worn.map(({ on, pack: p }) => [on, p.grid.placed[0]?.item.item_ref]).filter(([, r]) => r)).toEqual([[SWORD, 'iron-sword'], ['head', 'vanguard-helm']]);
		expect([total(pack), told()]).toEqual([{ diamond: 1 }, []]);
		expect(hears(sheet)).toBe(false);
	});

	it('is left alone by a zone that has filled none, and by one that does not name it', () => {
		const { pack, hears, zone } = played(['coin', 1]);
		laidOut(pack.kept, 'ally 0').carried.add('coin', 9);
		const was = every(pack.kept);
		const { bags, ...bare } = zone.sheet;
		expect(hears({ ...bare, have: { coin: 1 } })).toBe(false);
		expect(hears({ ...bare, have: { coin: 1 }, bags: { 'ally 1': bags!['ally 1'], 'dog 0': { coin: 4 } } })).toBe(false);
		expect(every(pack.kept)).toEqual(was);
	});

	it('has what it has no room for thrown to the feet of the player, and told as gone from it', () => {
		const { t, pack, zone, hears, agrees, told } = played();
		zone.bags['saddle:0'] = { 'horse-deed': 1, 'riding-saddle': 1, 'iron-sword': 9 };
		expect(hears(zone.sheet)).toBe(true);
		const over = pack.thrown.reduce((n, s) => n + s.count, 0);
		expect(over).toBeGreaterThan(0);
		expect(over + has(pack.kept, 'saddle:0')['iron-sword']).toBe(9);
		t.deed('laid', '', () => pack.thrown.splice(0));
		agrees();
		expect(told()).toEqual([['moved', 'bag saddle:0', undefined, { 'iron-sword': over }], ['laid', undefined, undefined, { 'iron-sword': -over }]]);
	});

	it('goes by what the zone is still to hear of', () => {
		const { t, pack, zone, hears } = played(['potion', 3]);
		const before = zone.sheet;
		t.tells = () => {};
		const theirs = laidOut(pack.kept, 'ally 0').carried;
		t.deed('laid', '', () => pack.give(pack.grid.placed[0], theirs));
		t.deed('used', '', () => theirs.take('potion'));
		expect(hears(before)).toBe(false);
		expect([has(pack.kept, 'ally 0').potion, total(pack)]).toEqual([2, {}]);
	});

	it('has the very thing back that a refused deed had put elsewhere, with its wear, its sigil and its print', () => {
		const { t, pack, hears, zone } = played();
		pack.add('leather-vest', 1, undefined, 7, 'sigil-of-the-ward');
		const { carried } = laidOut(pack.kept, 'saddle:2');
		t.tick(1);
		const sheet = zone.sheet;
		t.tells = () => {};
		t.deed('laid', '', () => pack.give(pack.grid.placed[0], carried));
		t.deed('laid', '', () => pack.add(DEED, 1, 2) || carried.take(DEED));
		expect(t.hears({ page: PAGE, ack: 9, refused: [2, 3], kept: 0, kept_ms: 1, sheet })).toBe(true);
		expect(pack.grid.placed.map(({ item }) => [item.item_ref, item.wear])).toEqual([['leather-vest', 7]]);
		expect(carried.grid.placed.map(({ item }) => [item.item_ref, printed(item)])).toEqual([[DEED, 2]]);
	});
});

describe('a save', () => {
	it('has each bag put right by the sheet and by what is owed to it, as the pack is', () => {
		const pack = empty();
		pack.add('coin', 5);
		const zone = new Held({ coin: 5, potion: 1 });
		const owes: Deed[] = [{ page: 3, seq: 1, kind: 'moved', by: '', changes: [['potion', 1]], learnt: [], to: { kind: 'bag', id: 'thrall' } }, { page: 3, seq: 2, kind: 'used', by: '', changes: [['chain-coif', -1]], learnt: [], from: { kind: 'bag', id: 'thrall' } }];
		const { kept, over } = mend(pack.kept, {}, zone.sheet, owes);
		expect([total(new Pack(kept)), over]).toEqual([{ coin: 5 }, []]);
		const { 'chain-coif': _, ...rest } = rules.bags.thrall.first;
		expect(has(kept, 'thrall')).toEqual(sorted({ a: { ...rest, potion: 1 } }).a);
	});

	it('of the version before has each bag filled once, and one of this has nothing in it that one trips over', () => {
		const { t, pack } = played(['potion', 2]);
		t.tells = null;
		const { carried } = laidOut(pack.kept, 'ally 0');
		t.deed('laid', '', () => pack.give(pack.grid.placed[0], carried));
		t.shelves({ house: 'inn@98', take: 7 }, 'apple', () => {});
		const owes: Deed[] = JSON.parse(JSON.stringify(t.owes()));
		// The version before has the number of a source's kind, or none, and its id.
		expect(owes.map(({ from }) => [from ? ((SOURCES as Record<string, number>)[from.kind] ?? 0) | 0 : 0, from?.id ?? ''])).toEqual([[0, ''], [0, 'inn@98']]);
		const next = new Tally();
		const again = new Pack(JSON.parse(JSON.stringify(pack.kept)));
		next.opens({ pack: again, skills: new Skills() }, owes);
		expect([next.owes(), every(again.kept)]).toEqual([owes, every(pack.kept)]);
	});
});

describe('a shelf', () => {
	const take = { house: 'inn@98', take: 7 };
	const put = { house: 'inn@98', put: { into: 9, slot: 1, ref: 'apple' as Ref } };
	const own = (ack: number, refused: number[] = [], sheet?: Sheet) => ({ page: PAGE, ack, refused, kept: 0, kept_ms: 1, ...(sheet && { sheet }) });

	it('gives on the word of the zone alone, once, and is told at once', () => {
		const { t, pack } = played();
		const [sent, heard]: [Deed[], boolean[]] = [[], []];
		t.tells = (d) => sent.push(d);
		t.shelves(take, 'apple', (made) => heard.push(made));
		expect(sent.map(({ kind, from, changes }) => [kind, from, changes])).toEqual([['moved', { kind: 'shelf', id: 'inn@98', take: 7 }, [['apple', 1]]]]);
		t.tick(1);
		expect([pack.count('apple'), heard]).toEqual([0, []]);
		t.hears(own(1));
		t.hears(own(1));
		t.tick(1);
		expect([pack.count('apple'), heard, sent.length]).toEqual([1, [true], 1]);
	});

	it('takes at once what is put there, and gives it back once if it may not be', () => {
		const { t, pack } = played(['apple', 1]);
		const [sent, heard]: [Deed[], boolean[]] = [[], []];
		t.tells = (d) => sent.push(d);
		expect(t.shelves(put, 'apple', (made) => heard.push(made))).toBe(true);
		expect(t.shelves(put, 'apple', () => {})).toBe(false);
		expect(pack.count('apple')).toBe(0);
		expect(t.hears(own(1, [1], { have: { apple: 1 }, skills: {} })), 'it was no surprise').toBe(false);
		t.tick(1);
		expect([pack.count('apple'), heard, sent.length]).toEqual([1, [false], 1]);
	});

	it('gives nothing for no, whatever the sheet before said', () => {
		const { t, pack } = played();
		t.tells = () => {};
		const heard: boolean[] = [];
		t.shelves(take, 'apple', (made) => heard.push(made));
		t.hears(own(0, [], { have: {}, skills: {} }));
		expect([pack.count('apple'), heard]).toEqual([0, []]);
		t.hears(own(1, [1], { have: {}, skills: {} }));
		expect([pack.count('apple'), heard]).toEqual([0, [false]]);
	});

	it('has what it gave go on being theirs over a zone that was stopped before that was on its disk', () => {
		const { t, pack } = played();
		t.tells = () => {};
		t.shelves(take, 'apple', () => {});
		t.hears(own(1));
		t.tells = null;
		t.tells = () => {};
		expect(t.hears(own(0, [], { have: {}, skills: {} }))).toBe(false);
		expect(pack.count('apple')).toBe(1);
		// Another had it meanwhile.
		expect(t.hears(own(1, [1], { have: {}, skills: {} }))).toBe(true);
		expect(pack.count('apple')).toBe(0);
	});

	it('gives by the sheet to a page that was loaded again before it heard', () => {
		const { t, pack } = played();
		t.tells = null;
		t.shelves(take, 'apple', () => {});
		const owes = t.owes().map((d) => ({ ...d, page: 3 }));
		const next = new Tally();
		next.opens({ pack, skills: new Skills() }, owes);
		next.tells = () => {};
		next.hears({ page: 3, ack: 1, refused: [], kept: 0, kept_ms: 1 });
		expect(pack.count('apple')).toBe(0);
		next.hears({ page: PAGE, ack: 0, refused: [], kept: 0, kept_ms: 1, sheet: { have: { apple: 1 }, skills: {} } });
		expect(pack.count('apple')).toBe(1);
	});

	it('is one thing for whoever is first', () => {
		const z = new Held();
		z.shelves.set('inn@98 7', 'apple');
		const deed = (page: number): Deed => ({ page, seq: 1, kind: 'moved', by: '', changes: [['apple', 1]], learnt: [], from: { kind: 'shelf', id: 'inn@98', take: 7 } });
		expect([z.weighs(deed(1)), z.weighs(deed(1)), z.weighs(deed(2)) === null, z.have]).toEqual([null, null, false, { apple: 1 }]);
	});
});

it('is named on the wire as the client reads it', () => {
	expect([where(undefined), where({ kind: 'foe', id: '1,2,0' }), where({ kind: 'bag', id: 'ally 0' }), where({ kind: 'shelf', id: 'inn@98', take: 7 }), where({ kind: 'shelf', id: 'inn@98', put: { into: 9, slot: 1 } }, 'apple')]).toEqual(['', 'source\t2\t1,2,0', 'bag\tally 0', 'take\tinn@98\t7', 'put\tinn@98\t9\t1\tapple']);
});
