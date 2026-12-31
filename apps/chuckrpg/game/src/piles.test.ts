import { beforeEach, describe, expect, it } from 'vitest';
import { Pack, own, type Ref, type Some } from './pack';
import { Skills } from './skill';
import type { Stray } from './strays';
import { PAGE, lays, lifted, mend, takes, tally, type Deed, type Sheet } from './tally';

const empty = (all: Partial<Record<Ref, number>> = {}): Pack => {
	const pack = new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
	for (const [ref, count] of Object.entries(all)) pack.add(ref as Ref, count);
	return pack;
};
/** The piles of a test, by name, each with how many of what lie there. */
type Piles = Record<string, Some[]>;
const strays = (piles: Piles) => (): Stray[] =>
	Object.entries(piles).flatMap(([pile, all]) => all.map((one): Stray => ({ pile, some: one, be: (is) => void all.splice(all.indexOf(one), 1, ...(is ? [(one = is)] : [])) })));
const lying = (piles: Piles, ref: string): number => Object.values(piles).flat().reduce((n, s) => n + (s.ref === ref ? s.count : 0), 0);
const own_of = (kept: Pack['kept']) => new Pack(structuredClone(kept));
const potion = 'potion' as Ref;

beforeEach(() => {
	tally.tells = null;
	return () => {
		tally.tells = null;
		tally.strays = () => [];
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

	it('is called something where it was put on a dead foe, who takes it off the player', () => {
		const pack = empty({ potion: 1 });
		tally.opens({ pack, skills: new Skills() });
		const piles: Piles = { a: [] };
		tally.strays = strays(piles);
		tally.tells = () => {};
		takes({ kind: 'foe', id: 'x', most: {} }, () => (pack.take(potion), piles.a.push({ ref: potion, count: 1 })), '', 'a');
		const [{ kind, lain, seq }] = tally.owes();
		expect([kind, lain]).toEqual(['laid', [['a', 'potion', 1]]]);
		tally.hears({ page: PAGE, ack: seq, refused: [seq], kept: 0, kept_ms: 1, sheet: { have: { potion: 1 }, skills: {} } });
		expect([pack.count(potion), piles.a]).toEqual([1, []]);
	});

	it.each(['nothing', 'what is refused', 'anything'] as const)('is once and no more, whatever is put, taken, refused and loaded anew in what order, where they sell %s', (sells) => {
		const refs = ['potion', 'bandage'] as Ref[];
		for (let seed = 1; seed <= 400; seed++) {
			let at = seed * 7919;
			const roll = (n: number) => (at = (Math.imul(at, 1103515245) + 12345) >>> 0, Math.floor((at / 2 ** 32) * n));
			let pack = empty({ potion: 10, bandage: 10 });
			const have: Record<string, number> = { potion: 10, bandage: 10 };
			let piles: Piles = { a: [], b: [] };
			let ack = 0;
			let wire: Deed[] = [];
			const did: string[] = [];
			let sold = false;
			const sheet = (): Sheet => structuredClone({ have, skills: {}, pages: [[PAGE, ack]] });
			const says = (refused: number[] = []) => tally.hears({ page: PAGE, ack, refused, kept: 0, kept_ms: 1, sheet: sheet() });
			const opens = (owes: Deed[] = []) => {
				tally.tells = null;
				tally.opens({ pack, skills: new Skills() }, owes);
				tally.strays = strays(piles);
				wire = [];
			};
			const joins = () => {
				wire = tally.owes();
				tally.tells = (deed) => void wire.push(deed);
				says();
			};
			const weighs = (all: number, no: (deed: Deed) => boolean) => {
				tally.hurries();
				for (const deed of wire.splice(0, all)) {
					if (deed.seq <= ack) continue;
					ack = deed.seq;
					const short = deed.changes.some(([ref, by]) => have[ref] + by < 0);
					expect(short && deed.kind === 'used', `what counts twice is there to be used up: ${did}`).toBe(false);
					if (short || (deed.kind === 'laid' && no(deed)) || (deed.kind === 'sold' && (sells === 'what is refused' || no(deed)))) says([deed.seq]);
					else {
						for (const [ref, by] of deed.changes) have[ref] += by;
						if (deed.kind === 'sold') sold = true;
						says();
					}
				}
			};
			tally.tells = null;
			ack = tally.told?.[1] ?? 0;
			opens();
			ack = tally.told![1];
			const all = () => refs.map((ref) => pack.count(ref) + lying(piles, ref));
			const parts = () => tally.owes().flatMap(({ again = [], changes, lain = [] }) => [...lain.map((p) => p[2]), ...again.map((p) => p[2]), ...changes.map(([, by]) => Math.abs(by))]);
			for (let i = 0; i < 40; i++) {
				const [ref, pile, n] = [refs[roll(2)], 'ab'[roll(2)], 1 + roll(4)];
				const ways = ['put', 'put', 'take', 'take', 'weigh', 'refuse', 'join', 'part', 'load', ...(sells === 'nothing' ? [] : ['sell', 'sell'])];
				const what = ways[roll(ways.length)];
				did.push(`${what} ${pile} ${ref} ${n}`);
				if (what === 'put' && pack.count(ref) >= n) {
					lays(() => Array.from({ length: n }, () => pack.take(ref)), pile);
					piles[pile].push({ ref, count: n });
				} else if (what === 'take') {
					const one = piles[pile].find((s) => s.ref === ref);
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
				else if (what === 'load') {
					const [owes, told] = [JSON.parse(JSON.stringify(tally.owes())), tally.told!];
					piles = structuredClone(piles);
					const right = mend(pack.kept, {}, sheet(), owes, [], { told }, strays(piles));
					pack = own_of(right.kept);
					opens(owes);
				}
				expect(Math.min(0, ...parts(), ...Object.values(have)), `nothing under nought: ${seed}: ${did}`).toBe(0);
			}
			if (!tally.tells) joins();
			for (let i = 0; i < 9; i++) weighs(Infinity, () => false);
			expect([all(), refs.map((ref) => have[ref])], `${seed}: ${did}`).toEqual([sold ? refs.map((ref) => have[ref] + lying(piles, ref)) : [10, 10], refs.map((ref) => pack.count(ref))]);
		}
	});
});

describe('a sheet that has more than the save, with a pile that may have been refused', () => {
	const laid = (seq: number, ref = 'potion'): Deed => ({ page: 7, seq, kind: 'laid', by: '', changes: [[ref, -1]], learnt: [], lain: [['a', ref, 1]] });
	const found = (seq: number, ref = 'potion'): Deed => ({ page: 7, seq, kind: 'found', by: '', changes: [[ref, 1]], learnt: [] });
	const goes = (owes: Deed[], ack: number, told: [number, number], { taken, ref = potion }: { taken?: Sheet['taken']; ref?: Ref } = {}) => {
		const piles: Piles = { a: [{ ref, count: 1 }] };
		const { kept } = mend(empty().kept, {}, { have: { [ref]: 1 }, skills: {}, pages: [[7, ack]], ...(taken && { taken }) }, owes, [], { told }, strays(piles));
		return [own_of(kept).grid.placed.map(({ item }) => own(item)), lying(piles, ref)];
	};

	it('leaves the pile where what was found since is known', () => {
		expect(goes([laid(1), found(2)], 2, [7, 1])).toEqual([[{}], 1]);
	});

	it('takes the pile where the save has what was found, or nobody can tell', () => {
		expect(goes([laid(1), found(2)], 2, [7, 2])).toEqual([[{}], 0]);
		expect(goes([laid(1)], 1, [7, 1])).toEqual([[{}], 0]);
		expect(goes([laid(1)], 2, [7, 1])).toEqual([[{}], 0]);
	});

	it('has what the sheet says was taken be as it was', () => {
		const sword = 'iron-sword' as Ref;
		const taken = [{ item: sword, count: 1, sigil: 'sigil-of-the-edge' }];
		expect(goes([laid(1, sword)], 2, [7, 1], { ref: sword, taken })).toEqual([[{ sigil: 'sigil-of-the-edge' }], 0]);
		expect(goes([laid(1, sword), found(2, sword)], 2, [7, 1], { ref: sword, taken })).toEqual([[{ sigil: 'sigil-of-the-edge' }], 1]);
	});

	it('is the same for a page that could not ask for the list', () => {
		for (const [told, left] of [[[7, 1], 1], [[7, 2], 0]] as const) {
			const pack = empty();
			const piles: Piles = { a: [{ ref: potion, count: 1 }] };
			tally.opens({ pack, skills: new Skills() }, [laid(1), found(2)], {}, { told });
			tally.strays = strays(piles);
			tally.tells = () => {};
			tally.hears({ page: 7, ack: 2, refused: [], kept: 0, kept_ms: 1 });
			tally.hears({ page: PAGE, ack: 0, refused: [], kept: 0, kept_ms: 1, sheet: { have: { potion: 1 }, skills: {} } });
			expect([pack.count(potion), lying(piles, 'potion')]).toEqual([1, left]);
		}
	});
});
