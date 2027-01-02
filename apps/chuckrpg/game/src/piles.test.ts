import { beforeEach, describe, expect, it } from 'vitest';
import { BAGS, laidOut, stows, within } from './bags';
import { BOW, Pack, own, type Ref, type Some } from './pack';
import { looks } from './piles';
import { Skills } from './skill';
import { listed, type Stray } from './strays';
import { PAGE, lays, lifted, mend, takes, tally, type Deed, type Sheet } from './tally';
import { Held } from './zone.fixture';

const empty = (all: Partial<Record<Ref, number>> = {}): Pack => {
	const pack = new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
	for (const [ref, count] of Object.entries(all)) pack.add(ref as Ref, count);
	return pack;
};
/** The piles of a test, by name, each with how many of what lie there. */
type Piles = Record<string, Some[]>;
const strays = (piles: Piles) => (): Stray[] =>
	Object.entries(piles).flatMap(([pile, all]) => all.map((one): Stray => ({ pile, some: one, frees: () => {}, be: (is) => void all.splice(all.indexOf(one), 1, ...(is ? [(one = is)] : [])) })));
const lying = (piles: Piles, ref: string): number => Object.values(piles).flat().reduce((n, s) => n + (s.ref === ref ? s.count : 0), 0);
const own_of = (kept: Pack['kept']) => new Pack(structuredClone(kept));
const potion = 'potion' as Ref;

beforeEach(() => {
	tally.tells = null;
	return () => {
		tally.tells = null;
		tally.strays = () => [];
		tally.relays = () => {};
	};
});

describe('what lies in a body or about', () => {
	for (const [puts, count] of [[[1, 1], 1], [[1, 1, 1], 1], [[5, 3], 4], [[2], 1], [[1, 1], 2]] as const)
		it(`is owed for as much as is there still, with ${puts.join(' and ')} put and ${count} taken`, () => {
			const pack = empty({ potion: 10 });
			tally.opens({ pack, skills: new Skills() });
			const pile = tally.calls();
			for (const n of puts) lays(() => Array.from({ length: n }, () => pack.take(potion)), pile);
			lifted(pile, () => pack.add(potion, count));
			const owes = tally.owes();
			const left = puts.reduce((a: number, b) => a + b, 0) - count;
			expect(owes.flatMap(({ changes }) => changes)).toEqual(left ? [['potion', -left]] : []);
			expect(owes.flatMap(({ again = [], lain = [] }) => [...lain, ...again])).toEqual(left ? [[pile, 'potion', left]] : []);
			expect(own_of(mend(pack.kept, {}, { have: { potion: 10 }, skills: {} }, owes).kept).count(potion)).toBe(10 - left);
		});

	it('is owed for as the one that is left there, whichever of two was taken up', () => {
		const two: Omit<Some, 'ref' | 'count'>[] = [{ wear: 4 }, { wear: 9, sigil: 'sigil-of-the-edge' }];
		for (const n of [0, 1]) {
			const pack = empty();
			for (const { wear, sigil } of two) pack.add('iron-sword', 1, undefined, wear, sigil);
			tally.opens({ pack, skills: new Skills() });
			const pile = tally.calls();
			lays(() => [...pack.grid.placed].forEach((laid) => pack.scrap(laid)), pile);
			lifted(pile, () => pack.add('iron-sword', 1, undefined, two[n].wear, two[n].sigil));
			expect(tally.owes().map(({ again, changes, kind, lain }) => ({ again, changes, kind, lain })), `${n}`).toEqual([{ again: undefined, changes: [['iron-sword', -1]], kind: 'laid', lain: [[pile, 'iron-sword', 1, two[1 - n]]] }]);
		}
	});

	it('is called something where it was put on a dead foe, who takes it off the player', () => {
		const pack = empty({ potion: 1 });
		tally.opens({ pack, skills: new Skills() });
		const piles: Piles = { '7.1': [] };
		tally.strays = strays(piles);
		tally.tells = () => {};
		takes({ kind: 'foe', id: 'x', most: {} }, () => (pack.take(potion), piles['7.1'].push({ ref: potion, count: 1 })), '', '7.1');
		const [{ kind, lain, seq }] = tally.owes();
		expect([kind, lain]).toEqual(['laid', [['7.1', 'potion', 1]]]);
		tally.hears({ page: PAGE, ack: seq, refused: [seq], kept: 0, kept_ms: 1, sheet: { have: { potion: 1 }, skills: {}, piles: [] } });
		expect([pack.count(potion), piles['7.1']]).toEqual([1, []]);
	});

	it.each(['nothing', 'what is refused', 'anything'] as const)('is once and no more, whatever is put, taken, refused and loaded anew in what order, where they sell %s', (sells) => {
		const refs = ['potion', 'bandage'] as Ref[];
		for (let seed = 1; seed <= 400; seed++) {
			let at = seed * 7919;
			const roll = (n: number) => (at = (Math.imul(at, 1103515245) + 12345) >>> 0, Math.floor((at / 2 ** 32) * n));
			let pack = empty({ potion: 10, bandage: 10 });
			const zone = new Held({ potion: 10, bandage: 10 });
			const have = (ref: Ref) => zone.have[ref] ?? 0;
			tally.opens({ pack, skills: new Skills() });
			let names = [tally.calls(), tally.calls()];
			let piles: Piles = Object.fromEntries(names.map((name) => [name, []]));
			tally.relays = (all) => all.forEach(({ pile, some }) => (piles[pile] ??= []).push({ ...some }));
			let wire: Deed[] = [];
			const did: string[] = [];
			let sold = false;
			const saves = () => JSON.stringify({ kept: pack.kept, piles, told: tally.told, sold });
			let save = saves();
			/** Another page, with the save as it is or was: this one is called something else from here on. */
			const loads = () => {
				const page = roll(2) ? String(1 + roll(1e6)) : null;
				const as = <T,>(of: T): T => (page ? JSON.parse(JSON.stringify(of).replaceAll(String(PAGE), page)) : structuredClone(of));
				const [owes, was] = [as(tally.owes()), as(JSON.parse(save))];
				const [acks, lies] = [as([...zone.acks]), as([...zone.piles])];
				zone.acks.clear();
				for (const [of, n] of acks) zone.acks.set(of, n);
				zone.piles = new Map(lies);
				names = as(names);
				if (page) names = names.map((name) => (roll(2) ? name : (tally.calls())));
				piles = Object.fromEntries([...Object.keys(was.piles), ...names].map((name) => [name, was.piles[name] ?? []]));
				const from = { told: was.told };
				pack = own_of(mend(was.kept, {}, zone.sheet, owes, [], from, strays(piles)).kept);
				opens(owes, from);
			};
			const says = (page = PAGE, refused: number[] = []) => {
				if (page !== PAGE) tally.hears({ page, ack: zone.acks.get(page) ?? 0, refused, kept: 0, kept_ms: 1 });
				tally.hears({ page: PAGE, ack: zone.acks.get(PAGE) ?? 0, refused: page === PAGE ? refused : [], kept: 0, kept_ms: 1, sheet: zone.sheet });
			};
			const opens = (owes: Deed[] = [], from = {}) => {
				tally.tells = null;
				tally.strays = strays(piles);
				tally.opens({ pack, skills: new Skills() }, owes, {}, from);
				wire = [];
			};
			const joins = () => {
				wire = tally.owes();
				tally.tells = (deed) => void wire.push(deed);
				for (const own of zone.meets()) tally.hears(own);
			};
			const weighs = (all: number, no: (deed: Deed) => boolean) => {
				tally.hurries();
				for (const deed of wire.splice(0, all)) {
					if (deed.seq <= (zone.acks.get(deed.page) ?? 0)) continue;
					if ((deed.kind === 'laid' && no(deed)) || (deed.kind === 'sold' && (sells === 'what is refused' || no(deed)))) {
						zone.acks.set(deed.page, deed.seq);
						says(deed.page, [deed.seq]);
						continue;
					}
					const why = zone.weighs(deed);
					expect(why && deed.kind === 'used' && deed.changes.length, `what counts twice is there to be used up: ${did}`).toBeFalsy();
					says(deed.page, why ? [deed.seq] : []);
					if (!why && deed.kind === 'sold') sold = true;
				}
			};
			tally.tells = null;
			zone.acks.set(PAGE, tally.told?.[1] ?? 0);
			opens();
			const all = () => refs.map((ref) => pack.count(ref) + lying(piles, ref));
			const parts = () => tally.owes().flatMap(({ again = [], changes, lain = [] }) => [...lain.map((p) => p[2]), ...again.map((p) => p[2]), ...changes.map(([, by]) => Math.abs(by))]);
			for (let i = 0; i < 40; i++) {
				const [ref, pile, n] = [refs[roll(2)], names[roll(2)], 1 + roll(4)];
				const ways = ['put', 'put', 'take', 'take', 'weigh', 'refuse', 'join', 'part', 'save', 'load', 'old', ...(sells === 'nothing' ? [] : ['sell', 'sell'])];
				const what = ways[roll(ways.length)];
				did.push(`${what} ${pile} ${ref} ${n}`);
				if (what === 'put' && pack.count(ref) >= n) {
					lays(() => Array.from({ length: n }, () => pack.take(ref)), pile);
					(piles[pile] ??= []).push({ ref, count: n });
				} else if (what === 'take') {
					const one = piles[pile]?.find((s) => s.ref === ref);
					const some = Math.min(n, one?.count ?? 0);
					if (some) lifted(pile, () => pack.add(ref, some));
					if (some && !(one!.count -= some)) piles[pile].splice(piles[pile].indexOf(one!), 1);
				} else if (what === 'sell') {
					const all = Math.min(pack.count(ref), n * 3);
					if (all) tally.deed('sold', 'smith', () => {
						for (let k = 0; k < all; k++) pack.take(ref);
					});
				} else if (what === 'weigh' && tally.tells) weighs(n, () => false);
				else if (what === 'refuse' && tally.tells) weighs(n, () => roll(2) > 0);
				else if (what === 'join' && !tally.tells) joins();
				else if (what === 'part') tally.tells = null;
				else if (what === 'save') save = saves();
				else if (what === 'load') {
					save = saves();
					loads();
				} else if (what === 'old') loads();
				expect(Math.min(0, ...parts(), ...Object.values(zone.have)), `nothing under nought: ${seed}: ${did}`).toBe(0);
			}
			if (!tally.tells) joins();
			for (let i = 0; i < 9; i++) weighs(Infinity, () => false);
			expect([all(), refs.map(have)], `${seed}: ${did}`).toEqual([sold ? refs.map((ref) => have(ref) + lying(piles, ref)) : [10, 10], refs.map((ref) => pack.count(ref))]);
			const lie = [...zone.piles.values()].flat();
			expect(refs.map((ref) => lie.reduce((n, s) => n + (s.ref === ref ? s.count : 0), 0)), `the zone has as much lying there: ${seed}: ${did}`).toEqual(refs.map((ref) => lying(piles, ref)));
		}
	});
});

describe('a save that has a pile, and a sheet that says how much is on it', () => {
	it.each(['loaded', 'played'] as const)('has none of it go for one like it that was traded away (%s)', (how) => {
		const piles: Piles = { '7.1': [{ ref: potion, count: 1 }] };
		const deal = { table: 3, gave: [{ ref: potion, count: 1 }], got: [], done: true as const };
		const sheet: Sheet = { have: {}, skills: {}, piles: [{ page: 7, number: 1, items: [{ item: potion, count: 1 }] }] };
		if (how === 'loaded') mend(empty().kept, {}, sheet, [], [], { deal }, strays(piles));
		else {
			tally.strays = strays(piles);
			tally.opens({ pack: empty(), skills: new Skills() }, [], {}, { deal });
			tally.tells = () => {};
			tally.hears({ page: PAGE, ack: 0, refused: [], kept: 0, kept_ms: 1, sheet });
		}
		expect(lying(piles, potion)).toBe(1);
	});

	it('is told by itself, and an arrow that broke there not before it was laid', () => {
		const pack = empty({ arrow: 2, coin: 1 });
		const piles: Piles = { '7.1': [{ ref: potion, count: 2 }] };
		tally.strays = strays(piles);
		tally.opens({ pack, skills: new Skills() });
		tally.deed('found', '', () => pack.add('coin', 1));
		lifted('7.1', () => pack.add(potion, 1));
		const pile = tally.calls();
		lays(() => (pack.take('arrow'), pack.take('arrow')), pile);
		lifted(pile, () => pack.add('broken-arrow' as Ref, 1));
		expect(tally.owes().map(({ kind, changes }) => [kind, ...changes])).toEqual([['found', ['coin', 1]], ['found', ['potion', 1]], ['laid', ['arrow', -2]], ['found', ['broken-arrow', 1]]]);
	});

	it('has a bow or arrows of an archer whom the zone does not know be taken away where the sheet has them, and nothing else', () => {
		const at = { x: 1, z: 1 };
		const one = (ref: string) => ({ ref: ref as Ref, print: undefined, wear: undefined, sigil: undefined, from: undefined, at });
		const drops = [one('arrow'), one('arrow'), one(BOW), one('bread')];
		const { kept } = mend(empty().kept, {}, { have: { arrow: 1, [BOW]: 1, bread: 1 }, skills: {}, piles: [] }, [], [], {}, () => listed(drops));
		expect([own_of(kept).count('arrow'), own_of(kept).count('bread' as Ref), drops.map(({ ref }) => ref)]).toEqual([1, 1, ['arrow', 'bread']]);
	});

	const sword: Some = { ref: 'iron-sword' as Ref, count: 1, wear: 4, sigil: 'sigil-of-the-edge' as Ref };
	const goes = (some: Some, have: number, left: number, how: 'loaded' | 'played') => {
		const { ref, count, ...look } = some;
		const piles: Piles = { '7.1': [{ ...some }] };
		const sheet: Sheet = { have: { [ref]: have }, skills: {}, pages: [[7, 2]], piles: left ? [{ page: 7, number: 1, items: [{ item: ref, count: left, ...look }] }] : [] };
		const pack = how === 'loaded' ? own_of(mend(empty().kept, {}, sheet, [], [], { told: [7, 1] }, strays(piles)).kept) : empty();
		if (how === 'played') {
			tally.strays = strays(piles);
			tally.opens({ pack, skills: new Skills() }, [], {}, { told: [7, 1] });
			tally.tells = () => {};
			tally.hears({ page: PAGE, ack: 0, refused: [], kept: 0, kept_ms: 1, sheet });
		}
		return [pack.grid.placed.map(({ item }) => [item.count, own(item)]), lying(piles, ref)];
	};

	it.each(['loaded', 'played'] as const)('has as much lie there as the sheet says, and what was taken up be as it was (%s)', (how) => {
		expect(goes({ ref: potion, count: 3 }, 0, 3, how)).toEqual([[], 3]);
		expect(goes({ ref: potion, count: 3 }, 2, 1, how)).toEqual([[[2, {}]], 1]);
		expect(goes({ ref: potion, count: 1 }, 1, 1, how), 'another was found since').toEqual([[[1, {}]], 1]);
		expect(goes(sword, 1, 0, how)).toEqual([[[1, { wear: 4, sigil: 'sigil-of-the-edge' }]], 0]);
	});

	type Look = Omit<Some, 'ref' | 'count'>;
	const sorted = (...looks: Look[]) => looks.sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b)));
	/** What is had, and what lies there, once a save has met a sheet. */
	const meets = (how: 'loaded' | 'played', ref: Ref, was: Pack, sheet: Sheet, piles: Piles = {}) => {
		const { kept, over, settled } = how === 'loaded' ? mend(was.kept, {}, sheet, [], [], {}, strays(piles)) : { kept: was.kept, over: [], settled: [] };
		const pack = own_of(kept);
		pack.thrown.push(...over);
		tally.strays = strays(piles);
		tally.opens({ pack, skills: new Skills() }, [], {}, { settled });
		tally.relays = (all) => all.forEach(({ pile, some }) => (piles[pile] ??= []).push({ ...some }));
		tally.tells = () => {};
		tally.hears({ page: PAGE, ack: 0, refused: [], kept: 0, kept_ms: 1, sheet });
		const all = (of: Iterable<Some>) => sorted(...[...of].filter((some) => some.ref === ref).flatMap((some) => Array.from({ length: some.count }, () => own(some))));
		return { has: all(looks(pack).values()), lies: all(Object.values(piles).flat()) };
	};
	const EDGE = 'sigil-of-the-edge' as Ref;
	const kinds: [by: string, ref: Ref, worse: Look, better: Look][] = [
		['wear', 'bronze-sword', { wear: 20 }, { wear: 2 }],
		['print', 'old-polaroid', { print: 1 }, { print: 2 }],
		['sigil', 'bronze-sword', {}, { sigil: EDGE }],
	];
	const packed = (ref: Ref, ...all: Look[]) => {
		const pack = empty();
		for (const { print, wear, sigil } of all) pack.add(ref, 1, print, wear, sigil);
		return pack;
	};

	it.each((['loaded', 'played'] as const).flatMap((how) => kinds.map((kind) => [...kind, how] as const)))('is never two of the better one that a save from before has, by %s of %s (%j, %j, %s)', (_, ref, worse, better, how) => {
		const told = (look: object) => ({ item: ref as string, count: 1, ...look });
		const at = (look: object) => [{ page: 7, number: 1, items: [told(look)] }];
		const both = () => packed(ref, worse, better);
		const skills = {};
		expect(meets(how, ref, both(), { have: { [ref]: 2 }, skills, piles: [] }), 'nothing was done').toEqual({ has: sorted(worse, better), lies: [] });
		expect(meets(how, ref, both(), { have: { [ref]: 1 }, skills, piles: at(better) }), 'laid down').toEqual({ has: [worse], lies: [better] });
		expect(meets(how, ref, both(), { have: { [ref]: 1 }, skills, piles: at(worse) }), 'the worse laid down').toEqual({ has: [better], lies: [worse] });
		expect(meets(how, ref, packed(ref, worse), { have: { [ref]: 2 }, skills, piles: [] }, { '7.1': [{ ref, count: 1, ...better }] }), 'taken up').toEqual({ has: sorted(worse, better), lies: [] });
		expect(meets(how, ref, both(), { have: { [ref]: 1 }, skills, piles: [], deals: [{ table: 3, gave: [told(better)], got: [] }] }), 'traded away').toEqual({ has: [worse], lies: [] });
	});

	it.each(['loaded', 'played'] as const)('goes from wherever the save has one like it, and only that (%s)', (how) => {
		const ref = 'bronze-sword' as Ref;
		const skills = {};
		const piled = (...looks: object[]) => looks.map((look, i) => ({ page: 7, number: i + 1, items: [{ item: ref as string, count: 1, ...look }] }));
		const edged = { sigil: EDGE };
		const worn = packed(ref, edged);
		worn.wear(worn.grid.placed[0]);
		worn.add(ref);
		expect(worn.worn.by_slot.main_hand).toMatchObject(edged);
		expect(meets(how, ref, worn, { have: { [ref]: 1 }, skills, piles: piled(edged) }), 'worn').toEqual({ has: [{}], lies: [edged] });

		if (how === 'played') {
			const held = packed(ref, {}, edged);
			const [, laid] = held.grid.placed;
			held.scrap(laid);
			held.hand = { item: laid.item, turned: false };
			tally.strays = strays({});
			tally.opens({ pack: held, skills: new Skills() });
			tally.tells = () => {};
			tally.hears({ page: PAGE, ack: 0, refused: [], kept: 0, kept_ms: 1, sheet: { have: { [ref]: 1 }, skills, piles: piled(edged) } });
			expect([held.hand, held.grid.placed.map(({ item }) => own(item))], 'in hand').toEqual([null, [{}]]);
		}

		const full = packed(ref, edged);
		const sheet: Sheet = { have: { [ref]: 1 }, skills, piles: piled(edged) };
		const { kept, over } = mend(full.kept, {}, sheet, [], [{ ref, count: 1 }]);
		expect([own_of(kept).grid.placed.map(({ item }) => own(item)), over], 'where the plain one had no room').toEqual([[{}], []]);

		const sums = (kept: Pack['kept']) => Object.fromEntries(BAGS.map((name, i) => (laidOut(kept, name), [name, Object.fromEntries(within(kept, i))])));
		for (const [where, mine, theirs] of [['a bag that has fewer', {}, edged], ['the pack, where the plain one came out of a bag', edged, {}]] as const) {
			const pack = packed(ref, mine);
			const bags = sums(pack.kept);
			stows(laidOut(pack.kept, BAGS[0]), BAGS[0], { ref, count: 1, ...theirs });
			expect(meets(how, ref, pack, { have: { [ref]: 1 }, bags, skills, piles: piled(edged) }), where).toEqual({ has: [{}], lies: [edged] });
		}

		const wears = packed(ref, edged);
		wears.wear(wears.grid.placed[0]);
		const bags = sums(wears.kept);
		stows(laidOut(wears.kept, BAGS[0]), BAGS[0], { ref, count: 1, ...edged });
		expect(own_of(mend(wears.kept, {}, { ...sheet, bags }, []).kept).worn.by_slot.main_hand, 'what is worn stays on where a bag has too many').toMatchObject(edged);

		const three = [{ wear: 3 }, edged, { wear: 5, ...edged }];
		expect(meets(how, ref, packed(ref, {}, ...three), { have: { [ref]: 1 }, skills, piles: piled(...three) }), 'several').toEqual({ has: [{}], lies: sorted(...three) });
		expect(meets(how, ref, packed(ref, {}, edged), { have: { [ref]: 1 }, skills, piles: piled({ wear: 6, ...edged }) }), 'worn on since').toEqual({ has: [{}], lies: [{ wear: 6, ...edged }] });
		expect(meets(how, ref, packed(ref, { wear: 2 }, { wear: 7 }), { have: { [ref]: 1 }, skills, piles: piled({ wear: 6 }, { wear: 2 }) }), 'the very same first').toEqual({ has: [{ wear: 7 }], lies: sorted({ wear: 6 }, { wear: 2 }) });
		const ward = { sigil: 'sigil-of-the-ward' as Ref };
		expect(meets(how, ref, packed(ref, {}, edged), { have: { [ref]: 1 }, skills, piles: piled(ward) }), 'none like it').toEqual({ has: [edged], lies: [ward] });
	});
});
