import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { BAGS, laidOut } from './bags';
import { STARTER, kit } from './belongings';
import { CLERK, SELLS } from './clerk';
import { gives, teaches } from './craft';
import { FOLK } from './folk';
import { haul } from './loot';
import { cost } from './machinery';
import { ARROW, BOW, Pack, type Ref } from './pack';
import { HUNG } from './painting';
import { PRINTS } from './polaroid';
import { itemdb, professiondb } from './rows';
import { ARROWS, hung, rules } from './rules';
import { PURSE, buy, sell, shopOf, stock, type Keeper } from './shop';
import { isSigil } from './sigil';
import { actions, level, needs, type Skill } from './skill';
import { Warren } from './warren';

const HINT = 'run node bake/rules.mjs in apps/chuckrpg/game, then the zone has to be built again';
const had = readFileSync(new URL('../zone/src/rules.json', import.meta.url)).toString();
type Counts = Record<string, number>;
const now = rules();
const { items, levels, shops, starter, works } = JSON.parse(now) as {
	items: Record<string, { stack: number; cells: number; worth: number; prints?: number; sigil?: boolean; opens?: [ref: string, count: number] }>;
	shops: Record<string, { wares: Counts; pays: Counts }>;
	works: Record<string, { skill: Skill; level: number; takes: Counts; makes: Counts; xp: number }>;
	levels: Record<Skill, number[]>;
	starter: Counts;
};
const skills = Object.keys(professiondb) as Skill[];
const all = skills.flatMap((skill) => actions(skill).map((a) => ({ skill, a })));
const purse = (coin: number) => {
	const pack = new Pack({ grids: { pack: { width: 10, height: 40, placed: [] } }, worn: { by_slot: {} } });
	pack.add('coin', coin);
	return pack;
};

describe('what the zone holds characters to', () => {
	it('is as the game has it', () => {
		expect(now === had, HINT).toBe(true);
		expect(hung() === readFileSync(new URL('../zone/src/posted.json', import.meta.url)).toString(), HINT).toBe(true);
	});

	it('knows every item, and counts none for nothing', () => {
		expect(Object.keys(items)).toEqual(Object.keys(itemdb));
		for (const [ref, { stack, cells, worth }] of Object.entries(items)) expect(Math.min(stack, cells, worth), ref).toBeGreaterThan(0);
	});

	it('knows how many prints there are of what has them, which are all that are ever found, and what is a sigil', () => {
		const prints = Object.fromEntries(Object.entries(items).flatMap(([ref, { prints }]) => (prints === undefined ? [] : [[ref, prints]])));
		expect(prints).toEqual({ 'horse-deed': 3, 'old-polaroid': PRINTS.length, 'old-portrait': HUNG });
		expect(Object.keys(items).filter((ref) => items[ref].sigil)).toEqual(Object.keys(itemdb).filter(isSigil));
		expect(items['sigil-of-the-edge'].sigil).toBe(true);
		for (const name of BAGS) {
			const { carried } = laidOut(new Pack().kept, name);
			for (const { item } of carried.grid.placed) if ('print' in item) expect(item.print).toBeLessThan(prints[item.item_ref]);
		}
		for (let seed = 0; seed < 5; seed++) {
			const warren = new Warren(seed);
			const all = [[0, 0], [1, 0], [0, 1]].flatMap(([x, z]) => warren.block(x, z).props);
			for (const p of all) {
				if (p.kind === 'painting') expect(p.which).toBeLessThan(prints['old-portrait']);
				for (const { ref, print } of haul(p)) if (print !== undefined) expect(print, ref).toBeLessThan(prints[ref]);
			}
		}
	});

	it('has every keeper sell and buy at the prices the page does', () => {
		const keepers = [...new Set(FOLK.filter((v) => v.sells).map((v) => v.row as Keeper))];
		expect(Object.keys(shops).sort()).toEqual([...keepers, CLERK].sort());
		for (const row of keepers) {
			const [shop, { pays, wares }] = [shopOf(row), shops[row]];
			for (const laid of stock(shop).grid.placed) {
				const mine = purse(5000);
				buy(mine, laid);
				const { item_ref, count } = laid.item;
				expect(mine.count(item_ref as Ref), `${row} ${item_ref}`).toBe(count);
				expect(5000 - mine.count('coin'), `${row} ${item_ref}`).toBe(wares[item_ref] * count);
			}
			for (const ref of Object.keys(itemdb) as Ref[]) {
				const mine = purse(0);
				const { sold } = sell(shop, mine, { item_ref: ref, count: 1, wear: 0, tier: 0 });
				expect(sold, `${row} ${ref}`).toBe(ref in pays);
				if (sold) expect(mine.count('coin'), `${row} ${ref}`).toBe(pays[ref]);
			}
		}
		expect(shops[CLERK].wares).toEqual(Object.fromEntries(Object.values(SELLS).map((ref) => [ref, cost(ref)])));
	});

	it('has nobody pay more for a thing than it counts for, or than another asks', () => {
		for (const { wares } of Object.values(shops)) for (const [ref, asked] of Object.entries(wares)) for (const { pays } of Object.values(shops)) expect(pays[ref] ?? 0, ref).toBeLessThanOrEqual(asked);
		for (const { pays, wares } of Object.values(shops)) {
			for (const [ref, paid] of Object.entries(pays)) expect(paid, ref).toBeLessThanOrEqual(items[ref].worth);
			for (const [ref, asked] of Object.entries(wares)) expect(items[ref].worth, ref).toBeLessThanOrEqual(asked);
		}
	});

	it('lets every action give and teach all that it can', () => {
		expect(Object.keys(works).sort()).toEqual(all.map(({ a }) => a.ref).sort());
		for (const { skill, a } of all) {
			const work = works[a.ref];
			expect([work.skill, work.level], a.ref).toEqual([skill, a.required_level]);
			for (const { item_ref, quantity } of a.inputs ?? []) if (item_ref in itemdb) expect(work.takes[item_ref], a.ref).toBe(quantity);
			for (const at of [a.required_level, a.required_level + 1, professiondb[skill].max_level])
				for (const roll of [0, 0.02, 0.5, 0.999]) {
					const got: Counts = {};
					for (const { ref, count } of gives(a, at, () => roll)) got[ref] = (got[ref] ?? 0) + count;
					for (const [ref, count] of Object.entries(got)) if (ref in itemdb && !(ref in work.takes)) expect(work.makes[ref], `${a.ref} ${ref}`).toBeGreaterThanOrEqual(count);
					expect(work.xp, a.ref).toBeGreaterThanOrEqual(teaches(a, at, true));
				}
		}
	});

	it('gives back what it takes only by the lectern, which leaves it bound', () => {
		const back = all.filter(({ a }) => a.outputs?.some((o) => a.inputs?.some((i) => i.item_ref === o.item_ref))).map(({ a }) => a.ref);
		expect(back.filter((ref) => !ref.startsWith('bind-sigil-'))).toEqual([]);
	});

	/** Each work whose inputs can be had from the shops, straight or by other works, for less than is paid for all it may make: what is asked, and what is paid. The zone holds what comes of these to what may be found; a new one is to be meant. */
	it('knows what can be bought, made into more and sold', () => {
		const cost: Counts = { coin: 1 };
		const pays: Counts = { coin: 1 };
		for (const shop of Object.values(shops)) {
			for (const [ref, asked] of Object.entries(shop.wares)) cost[ref] = Math.min(asked, cost[ref] ?? Infinity);
			for (const [ref, paid] of Object.entries(shop.pays)) pays[ref] = Math.max(paid, pays[ref] ?? 0);
		}
		const made = [
			...Object.entries(works).filter(([, w]) => Object.keys(w.takes).length),
			...Object.entries(items).flatMap(([ref, { opens }]) => (opens ? [[`open-${ref}`, { takes: { [ref]: 1 }, makes: { [opens[0]]: opens[1] } }] as const] : [])),
		].map(([by, { takes, makes }]) => ({ by, takes: Object.entries(takes), makes: Object.entries(makes) }));
		const asks = (takes: [string, number][]) => takes.reduce((n, [ref, count]) => n + count * (cost[ref] ?? Infinity), 0);
		for (let cheaper = true, n = 0; cheaper && n < 50; n++) {
			cheaper = false;
			for (const { takes, makes } of made)
				for (const [ref, count] of makes)
					if (asks(takes) / count < (cost[ref] ?? Infinity) - 1e-9) {
						cost[ref] = asks(takes) / count;
						cheaper = true;
					}
		}
		const gains = made.map(({ by, takes, makes }) => [by, asks(takes), makes.reduce((n, [ref, count]) => n + count * (pays[ref] ?? 0), 0)] as const).filter(([, asked, paid]) => paid > asked);
		expect(Object.fromEntries(gains.map(([by, asked, paid]) => [by, `${Math.round(asked * 100) / 100} > ${paid}`]))).toEqual({
			'bake-bread': '1 > 6',
			'burn-charcoal': '10 > 14',
			// As if every melting came out as well as it can: salvage.test.ts has it by its chances.
			'forge-iron-pickaxe': '81 > 160',
			'forge-iron-sword': '76 > 80',
			'compress-cooked-egg': '150 > 250',
			'fry-egg': '3 > 8',
			'mill-flour': '2 > 4',
			'roast-meat': '4 > 10',
			'simmer-stew': '11 > 26',
			'tend-charcoal-clamp': '15 > 35',
		});
	});

	it('has the levels of every profession', () => {
		for (const skill of skills) {
			expect(levels[skill].length).toBe(professiondb[skill].max_level);
			for (const n of [1, 2, 40, professiondb[skill].max_level]) {
				expect(levels[skill][n - 1]).toBe(needs(skill, n));
				expect(level(skill, levels[skill][n - 1])).toBe(n);
			}
		}
	});

	it('begins with what a new game does', () => {
		expect(readFileSync(new URL('./game.ts', import.meta.url)).toString()).toContain(`const QUIVER = ${ARROWS};`);
		const pack = new Pack();
		kit(pack);
		const worn = Object.values(pack.worn.by_slot).map((i) => [i.item_ref, i.count]);
		expect(starter).toEqual({ ...Object.fromEntries(worn), [BOW]: 1, [ARROW]: ARROWS, coin: PURSE });
		for (const ref of STARTER) expect(starter[ref]).toBe(1);
	});
});
