import { beforeEach, describe, expect, it, vi } from 'vitest';
import { BAGS, laidOut, stows } from '../bags';
import type { Game } from '../game';
import { Life } from '../health';
import { act } from '../menu';
import { ARROW, Pack, STARTS, SWORD, heldOf, own, type Ref, type Some } from '../pack';
import { righted } from '../roster';
import { keep, type Save } from '../save';
import { Skills } from '../skill';
import { strays } from '../strays';
import { PAGE, lays, tally, type Deed, type Sheet } from '../tally';
import { Held } from '../zone.fixture';
import { Barter, DOES, STANDS } from './barter';
import { pile, told as owned } from './teller';

vi.mock('../talk', () => ({ chat: { typing: null } }));
vi.mock('../account', () => ({ token: async () => '', holder: () => null, known: null }));

const DT = 1 / 60;
const sigil = 'sigil-of-the-edge' as Ref;
const plain: Some = { ref: STARTS, count: 1 };
const edged: Some = { ref: STARTS, count: 1, sigil };
const worn: Some = { ref: STARTS, count: 1, wear: 30 };
const print = (of: number): Some => ({ ref: 'old-polaroid' as Ref, count: 1, print: of });
const some = (ref: string, count: number): Some => ({ ref: ref as Ref, count });

/** All of it, each pile as the wire has it. */
const written = (all: readonly Some[]): string[] => all.map(pile).sort();
const piles = (pack: Pack): string[] =>
	written([...[...pack.grid.placed.map(({ item }) => item), ...Object.values(pack.worn.by_slot), ...(pack.offered?.grid.placed.map(({ item }) => item) ?? [])].map((item) => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) })), ...pack.thrown]);

const marked = (all: readonly Some[]) => all.filter((s) => s.wear || s.sigil || s.print !== undefined);
const told = (all: readonly Some[]) => all.map(({ ref: item, ...of }) => ({ item, wear: 0, ...of }));
type Deals = [table: number, gave: readonly Some[], got: readonly Some[]][];
/** What the zone tells of one who has all this, with the trades that were struck and what was taken off the ground. */
function sheet(all: readonly Some[], deals: Deals = [], taken: readonly Some[] = []): Sheet {
	const have: Record<string, number> = {};
	for (const { ref, count } of all) have[ref] = (have[ref] ?? 0) + count;
	return { have, skills: {}, ...(taken.length && { taken: told(marked(taken)) }), ...(deals.length && { deals: deals.map(([table, gave, got]) => ({ table, gave: told(gave), got: told(got) })) }) };
}

/** The only save there is, as the browser has it. */
let disk = '';
const saved = () => JSON.parse(disk) as Save;
/** The title puts it right by the list, as `rights` of src/roster.ts does, and a page plays it. */
const loads = (now: Sheet): Page => {
	disk = JSON.stringify(righted(saved(), now, [], 0));
	return page(saved());
};

/** A page that plays what is in a save, or one who has all this. */
function page(from: Save | readonly Some[]) {
	const save = Array.isArray(from) ? null : (from as Save);
	const pack = save ? new Pack(save.kept) : new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
	if (save) pack.thrown.push(...(save.over ?? []));
	else pack.holds((from as readonly Some[]).map(heldOf));
	if (!save) for (const { carried, worn } of BAGS.map((name) => laidOut(pack.kept, name))) for (const { grid } of [carried, ...worn.map((w) => w.pack)]) grid.placed = [];
	const life = new Life();
	const game = { pack, life, menu: null, map: null, book: null, awake: true, realm: { in: false }, keys: new Set(), aims: {}, hands: {}, blocking: false, photo: null, stage: { canvas: { width: 640, height: 480 } }, feet: {}, me: {}, lairs: [], warren: { start: {}, keep: () => ({}) }, outside: true, seed: 1, energy: { bolster() {} }, mana: { bolster() {} }, quick: [], tipped: { arrows: 0 }, skills: new Skills(), found: [], walked: {}, trod: {}, pins: {}, lies: { dungeon: { dropped: [], drops: { items: structuredClone(save?.drops ?? []), lain: () => 0 } }, valley: { dropped: [], drops: { items: [], lain: () => 0 } } } } as unknown as Game;
	Object.assign(game, { keeps: [(to: Save) => void to.drops.push(...structuredClone(game.lies.dungeon.drops.items))] });
	const corpse = new Pack({ grids: { pack: { width: 5, height: 4, placed: [] } }, worn: { by_slot: {} } });
	tally.strays = () => strays(game, [corpse]);
	tally.opens({ pack, skills: new Skills() }, [], {}, save ?? {});
	const deeds: Deed[] = [];
	tally.tells = (deed) => deeds.push(deed);
	const stores = vi.fn(() => ((disk = JSON.stringify(keep(game))), true));
	const does: number[] = [];
	let line = '';
	const zone = {
		trade: (what: number) => {
			if (what === DOES.agree) expect(saved().deal, 'it is saved before it is said').toBeDefined();
			does.push(what);
			return new Uint8Array(1);
		},
		table: () => line,
	};
	const barter = new Barter(game, zone, () => {}, tally, () => 'Bo', stores);
	const frame = (dt = DT) => {
		game.menu?.with?.table?.seen();
		tally.tick(dt);
		barter.run(dt);
		barter.tells();
	};
	return {
		barter, before: JSON.stringify(keep(game)), corpse, deeds, does, game, pack, stores, frame,
		hears(stands: keyof typeof STANDS, table = 0, mine: readonly Some[] = [], theirs: readonly Some[] = [], player = 7) {
			line = [STANDS[stands], player, table, 0, 0, mine.map(pile).join(';'), theirs.map(pile).join(';')].join('\t');
			barter.hears();
		},
		sheet(of: Sheet) {
			tally.hears({ page: PAGE, ack: 0, refused: [], kept: 0, kept_ms: 1, sheet: of });
			barter.settles();
		},
		/** Both have offered, and this one agrees. */
		agrees(gives: readonly Some[], gets: readonly Some[]) {
			barter.ask(7, 'Bo');
			this.hears('open', 1);
			for (const one of gives) {
				const laid = pack.grid.placed.find(({ item }) => pile({ ref: item.item_ref as Ref, count: item.count, ...own(item) }) === pile(one))!;
				pack.grid.placed.splice(pack.grid.placed.indexOf(laid), 1);
				pack.offered!.grid.placed.push(laid);
			}
			frame();
			this.hears('open', 2, gives, gets);
			frame(4);
			game.menu!.with!.table!.agrees();
			expect(does.at(-1)).toBe(DOES.agree);
		},
		parts() {
			barter.parts();
			tally.tells = null;
			tally.tells = (deed) => deeds.push(deed);
		},
	};
}

type Page = ReturnType<typeof page>;
/** How it goes on after the yes, by what the zone has then and had before. */
const ways: Record<string, (p: Page, now: Sheet, was: Sheet, struck: boolean) => Page> = {
	'a crash, and the list has it': (_, now) => {
		const next = loads(now);
		next.sheet(now);
		return next;
	},
	'a crash, and it was struck only after the list was read': (_, now, was) => {
		const next = loads(was);
		next.sheet(now);
		return next;
	},
	'a crash, and the list cannot be had': (_, now) => {
		const next = page(saved());
		next.sheet(now);
		return next;
	},
	'a page that is closed, which saves': (p, now) => {
		p.stores();
		const next = loads(now);
		next.sheet(now);
		return next;
	},
	'another device, with a save from before': (p, now, was) => {
		disk = p.before;
		const next = loads(was);
		next.sheet(now);
		return next;
	},
	'another device, with a save from before, and the list has it': (p, now) => {
		disk = p.before;
		const next = loads(now);
		next.sheet(now);
		return next;
	},
	'a line that is lost': (p, now) => {
		p.parts();
		p.sheet(now);
		return p;
	},
	'a line that is lost, and then a crash': (p, now) => {
		p.parts();
		const next = loads(now);
		next.sheet(now);
		return next;
	},
};

const coins = some('coin', 20);
const trades: Record<string, [had: Some[], gives: Some[], gets: Some[], taken?: Some[]]> = {
	'the better of two swords for arrows': [[plain, edged, coins], [edged], [some(ARROW, 5)]],
	'the plain one of two swords for arrows': [[plain, edged, coins], [plain], [some(ARROW, 5)]],
	'one of two prints for coins': [[print(3), print(5)], [print(5)], [coins]],
	'the first print for coins': [[print(0), print(5)], [print(0)], [coins]],
	'a print for another': [[print(3), print(5)], [print(5)], [print(4)]],
	'a print for one like that taken off the ground before': [[print(4), print(5)], [print(5)], [print(4)], [print(4)]],
	'a print that was taken off the ground': [[print(3), print(5)], [print(5)], [print(4)], [print(3), print(5)]],
	'a sword with a sigil for a plain one': [[worn, edged], [edged], [plain]],
	'a sword with a sigil for a plain one, with another like each': [[plain, edged, edged], [edged], [plain]],
	'a sword with a sigil for a worn one': [[plain, edged], [edged], [worn]],
	'two swords for one and coins': [[plain, worn, edged], [plain, edged], [worn, coins]],
};
/** What was had, less what went and with what came. */
function after(had: readonly Some[], gives: readonly Some[], gets: readonly Some[]): Some[] {
	const left = [...had];
	for (const one of gives) left.splice(left.findIndex((s) => pile(s) === pile(one)), 1);
	return [...left, ...gets];
}
const nicked: Some = { ref: STARTS, count: 1, wear: 44 };

describe('a trade whose end is not heard', () => {
	beforeEach(() => void (disk = ''));
	for (const [what, [hers, gave, got, lifted = []]] of Object.entries(trades))
		for (const [side, had, gives, gets, taken] of [['one', hers, gave, got, lifted], ['the other', [...got, nicked, print(1)], got, gave, []]] as const)
			for (const [way, goes] of Object.entries(ways))
				for (const struck of [true, false])
					it(`of ${what}, for ${side}, ${struck ? '' : 'not '}struck: ${way}`, () => {
						const p = page(had);
						p.agrees(gives, gets);
						const due = struck ? after(had, gives, gets) : had;
						const now = sheet(due, struck ? [[2, gives, gets]] : [], taken);
						const next = goes(p, now, sheet(had, [], taken), struck);
						expect(piles(next.pack)).toEqual(written(due));
						expect([saved().deal, next.deeds], 'it is settled, and saved').toEqual([undefined, []]);
						next.sheet(now);
						next.sheet(now);
						expect(piles(next.pack), 'on the same page').toEqual(written(due));
						const last = loads(now);
						last.sheet(now);
						expect(piles(last.pack), 'and once').toEqual(written(due));
					});

	it('is saved as done before the sheet comes, and once more after', () => {
		const [had, gives, gets] = trades['a print for another'];
		const p = page(had);
		p.agrees(gives, gets);
		p.hears('done', 2, gives, gets);
		expect(saved().deal).toEqual({ table: 2, gave: gives, got: gets, name: 'Bo', done: true });
		const due = [print(3), print(4)];
		// Even a sheet that does not say what the things are like.
		const next = loads(sheet(due));
		expect(piles(next.pack)).toEqual(written(due));
		disk = '';
		page(had);
		const q = page(had);
		q.agrees(gives, gets);
		q.hears('done', 2, gives, gets);
		q.sheet(sheet(due));
		expect([piles(q.pack), saved().deal]).toEqual([written(due), undefined]);
	});

	const told: Record<string, [now: Sheet, has: Some[]]> = {
		'that it was struck': [sheet([plain, coins], [[2, [edged], [coins]]]), [plain, coins]],
		'of no trade': [{ ...sheet([plain, edged]), deals: [] }, [plain, edged]],
		'of another, by a zone that was started anew': [sheet([plain, edged], [[1, [], []]]), [plain, edged]],
		'nothing of trades, by an older zone': [sheet([plain, edged]), [plain, edged]],
	};
	for (const [what, [now, has]] of Object.entries(told))
		it.each(['on the same page', 'on the next', 'on the one after that'])(`is out of reach from the yes until a sheet tells ${what}, %s`, (on) => {
			let p = page([plain, edged]);
			p.agrees([edged], [coins]);
			tally.tells = null;
			p.barter.parts();
			for (let i = ['on the same page', 'on the next', 'on the one after that'].indexOf(on); i > 0; i--) {
				p.stores();
				p = page(saved());
				tally.tells = null;
			}
			p.frame(9);
			const free = () => written(p.pack.grid.placed.map(({ item }) => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) })));
			expect([free(), piles(p.pack), p.pack.news.filter((one) => !one.startsWith('You ask'))]).toEqual([[pile(plain)], written([plain, edged]), ['What you agreed to give Bo stays aside until it is settled']]);
			expect(lays(() => [p.pack.take(STARTS), p.pack.take(STARTS)]), 'the other one is free').toEqual([true, false]);
			p.pack.holds([heldOf(plain)]);
			tally.tells = () => {};
			p.sheet(now);
			expect([p.pack.offered, tally.dealt, free()]).toEqual([null, null, written(has)]);
		});

	it('is in no save once it is off', () => {
		for (const off of [(p: Page) => p.hears('ended'), (p: Page) => p.hears('open', 3, [edged], []), (p: Page) => p.hears('no_room', 2, [edged], [coins])]) {
			const p = page([plain, edged]);
			p.agrees([edged], [coins]);
			expect(saved().deal).toBeDefined();
			off(p);
			expect(saved().deal).toBeUndefined();
		}
	});

	it('is not settled by a sheet that comes on the same line before the zone has said how it ended', () => {
		const had = [plain, edged];
		const p = page(had);
		p.agrees([edged], [coins]);
		p.sheet(sheet(had));
		expect(tally.dealt).not.toBeNull();
		p.parts();
		p.sheet(sheet([plain, coins], [[2, [edged], [coins]]]));
		expect(piles(p.pack)).toEqual(written([plain, coins]));
	});

	it('is not agreed to where it cannot be saved', () => {
		const p = page([plain, edged]);
		p.stores.mockReturnValue(false);
		expect(() => p.agrees([edged], [coins])).toThrow();
		expect([p.does.includes(DOES.agree), tally.dealt, p.game.menu!.with!.table!.notice?.bad]).toEqual([false, null, true]);
	});

	it('is known where something was found since', () => {
		const p = page([plain, edged, coins]);
		p.agrees([coins], [some(ARROW, 5)]);
		const now = sheet([plain, edged, some('coin', 2), some(ARROW, 5)], [[2, [coins], [some(ARROW, 5)]]]);
		const next = loads(now);
		expect(piles(next.pack)).toEqual(written([plain, edged, some('coin', 2), some(ARROW, 5)]));
	});

	it('is not told of as over by the answer to who is asked meanwhile', () => {
		const p = page([plain, edged]);
		p.agrees([edged], [coins]);
		act(p.game);
		p.game.awake = false;
		p.frame();
		p.game.awake = true;
		p.pack.news.length = 0;
		p.does.length = 0;
		p.barter.ask(8, 'Cy');
		p.barter.ask(7, 'Bo');
		expect([p.does, p.barter.asked, p.pack.news]).toEqual([[], null, []]);
		p.hears('done', 2, [edged], [coins]);
		p.sheet(sheet([plain, coins]));
		expect([piles(p.pack), p.pack.news]).toEqual([written([plain, coins]), ['The trade is done']]);
		p.barter.ask(8, 'Cy');
		expect(p.does).toEqual([DOES.ask]);
	});

	const old = (had: readonly Some[]) => {
		disk = page(had).before;
	};
	const has = (now: Sheet) => {
		const next = loads(now);
		next.sheet(now);
		return piles(next.pack);
	};

	it('has the nearest go where what was given is not there as it was', () => {
		old([{ ...edged, wear: 12 }, worn]);
		expect(has(sheet([worn, plain], [[2, [{ ...edged, wear: 9 }], [plain]]]))).toEqual(written([worn, plain]));
	});

	it('takes nothing for what was come by and given since the save', () => {
		old([print(3)]);
		expect(has(sheet([print(3), coins], [[2, [print(5)], [coins]]], [print(5)]))).toEqual(written([print(3), coins]));
		old([print(3)]);
		expect(has(sheet([print(3), coins], [[2, [print(5)], [coins]]])), 'nor if nothing tells of that').toEqual(written([print(3), coins]));
	});

	it('brings nothing that has gone again', () => {
		old([plain, coins]);
		expect(has(sheet([plain], [[2, [coins], [edged]]]))).toEqual([pile(plain)]);
	});

	it('is one of many, in the order they were struck', () => {
		old([print(3), coins]);
		expect(has(sheet([print(3), some(ARROW, 5)], [[2, [coins], [print(5)]], [9, [print(5)], [print(4)]], [4, [print(4)], [some(ARROW, 5)]]]))).toEqual(written([print(3), some(ARROW, 5)]));
		expect(saved().settled).toEqual([2, 9, 4]);
	});

	it('is known as settled for longer than the zone tells of it', () => {
		const deals: Deals = Array.from({ length: 100 }, (_, i) => [i + 1, [], []]);
		old([plain]);
		for (let i = 0; i + 16 <= deals.length; i++) loads(sheet([plain], deals.slice(i, i + 16)));
		expect([saved().settled!.length, saved().settled!.at(-1), saved().settled![0]]).toEqual([64, 100, 37]);
	});

	it('is read off the line as the zone writes it', () => {
		const line = (...more: string[]) => ['5', '1', '', '1', '9', 'coin:3', '', '', '', ...more].join('\t');
		const gave = [{ item: STARTS, count: 1, wear: 9, sigil }, { item: 'coin', count: 5, wear: 0 }];
		expect(owned(line('', `7>${pile({ ...edged, wear: 9 })};coin:5:0::>old-polaroid:1:0:0:|8>>`)).sheet!.deals).toEqual([{ table: 7, gave, got: [{ item: 'old-polaroid', count: 1, wear: 0, print: 0 }] }, { table: 8, gave: [], got: [] }]);
		for (const none of [line(''), line('', '')]) expect(owned(none).sheet!.deals).toBeUndefined();
	});
});

/** Where one may go before it is known whose it is. */
type Moves = (p: Page, one: Some) => void;
const takes = ({ pack }: Page, one: Some) => {
	for (const { grid } of [pack, ...(pack.offered ? [pack.offered] : [])]) {
		const n = grid.placed.findIndex(({ item }) => pile({ ref: item.item_ref as Ref, count: 1, ...own(item) }) === pile(one));
		if (n >= 0) return void grid.placed.splice(n, 1);
	}
	throw new Error(`there is no ${pile(one)}`);
};
const into = (name: string, worn: boolean): Moves => (p, one) => {
	takes(p, one);
	const bag = laidOut(p.pack.kept, name);
	expect(worn ? stows(bag, name, one) : bag.carried.add(one.ref, 1, one.print, one.wear, one.sigil)).toBe(0);
	expect(bag.worn.some(({ pack }) => pack.grid.placed.length)).toBe(worn);
};
const moves: Record<string, Moves> = {
	'the pack': () => {},
	'the bag of an ally': into(BAGS[0], false),
	'the hand of an ally': into(BAGS[0], true),
	'the bag of a horse': into(BAGS.at(-1)!, false),
	'the player’s own hand': (p, one) => {
		takes(p, one);
		p.pack.worn.by_slot[SWORD] = heldOf(one);
	},
	'the pointer': (p, one) => {
		takes(p, one);
		p.pack.hand = { item: heldOf(one) } as Pack['hand'];
	},
	'its way to the ground': (p, one) => {
		takes(p, one);
		p.pack.aloft.push({ ...one });
	},
	'the ground': (p, one) => {
		lays(() => takes(p, one));
		p.game.lies.dungeon.drops.items.push({ ...one, at: { x: 1, z: 2 } } as never);
	},
	'the floor, let go of': (p, one) => {
		lays(() => takes(p, one));
		p.game.lies.valley.dropped.push({ item: heldOf(one), body: { points: [{ at: { x: 1, y: 0, z: 2 } }] }, mesh: { removeFromParent() {}, material: { dispose() {} } } } as never);
	},
	'where no floor is known yet': (p, one) => {
		lays(() => takes(p, one));
		const lain = [{ ...one, at: { x: 1, y: 9, z: 2 } }];
		p.game.lies.valley.lain = () => lain;
	},
	'a dead one’s things': (p, one) => {
		lays(() => takes(p, one));
		p.corpse.holds([heldOf(one)]);
	},
	'a shelf': (p, one) => {
		takes(p, one);
		p.pack.grid.placed.unshift({ item: heldOf(one), x: 0, y: 0 } as never);
		tally.shelves({ house: 'h', put: { into: 'chest', slot: 0 } } as never, one.ref, () => {});
	},
	'a shop': (p, one) => void tally.deed('sold', 'smith', () => takes(p, one)),
};
const bagsOf = (p: Page) => BAGS.map((name) => laidOut(p.pack.kept, name)).flatMap(({ carried, worn }) => [carried, ...worn.map(({ pack }) => pack)]);
/** All the player has anywhere, but for what no more than a count is left of. */
const everywhere = (p: Page): string[] => {
	const { hand } = p.pack;
	const lies = Object.values(p.game.lies).flatMap(({ dropped, drops, lain }) => [...drops.items, ...dropped.map(({ item }) => ({ ...item, ref: item.item_ref as Ref })), ...(lain?.() ?? [])].map((item) => pile({ ref: item.ref, count: item.count ?? 1, ...own(item as Some) })));
	return [...piles(p.pack), ...(hand ? [pile({ ref: hand.item.item_ref as Ref, count: hand.item.count, ...own(hand.item) })] : []), ...written(p.pack.aloft), ...[...bagsOf(p), p.corpse].flatMap(piles), ...lies].sort();
};
const count = (all: readonly Some[]) => all.reduce<Record<string, number>>((n, { ref, count }) => ({ ...n, [ref]: (n[ref] ?? 0) + count }), {});

describe('what was agreed to and is elsewhere by the time it is known to be another’s', () => {
	const swords: Record<string, [had: Some[], gives: Some[], gets: Some[]]> = {
		'the better of two swords for arrows': [[plain, edged], [edged], [some(ARROW, 5)]],
		'the plain one of two swords for arrows': [[plain, edged], [plain], [some(ARROW, 5)]],
		'the only sword for arrows': [[edged], [edged], [some(ARROW, 5)]],
		'the better of two swords for nothing': [[worn, edged], [edged], []],
		'a sword for a sword': [[edged], [edged], [plain]],
		'a sword for a better one, by who has a worn one too': [[plain, worn], [plain], [edged]],
	};
	/** How it goes on once it has gone there. */
	const ends: Record<string, (p: Page, zone: Held, now: Sheet) => Page> = {
		'on a new line': (p) => p,
		'after a crash': (p, zone, now) => {
			const owes = tally.owes();
			p.stores();
			disk = JSON.stringify(righted(saved(), { ...now, bags: zone.sheet.bags }, owes, 0));
			const next = page(saved());
			tally.opens({ pack: next.pack, skills: new Skills() }, owes, {}, saved());
			return next;
		},
	};
	const empty = Object.fromEntries(BAGS.map((name) => [name, {}]));
	for (const [what, [had, gives, gets]] of Object.entries(swords))
		for (const [to, move] of Object.entries(moves))
			for (const when of ['the line was lost', 'the line was lost, worn on', 'it was taken off the table'])
				for (const [end, goes] of Object.entries(ends)) {
					const [one] = gives;
					const wears = when.endsWith('worn on');
					// What is worn on is only known by how near it is, so it is a sword nothing else is like.
					if (wears && what.includes('worn one')) continue;
					if (end !== 'on a new line' && (when.startsWith('it was') || ['a dead one’s things', 'the pointer', 'the floor, let go of', 'where no floor is known yet'].includes(to))) continue;
					if (to === 'a shelf' && one === plain) continue;
					it(`${what}: ${to}, after ${when}, ${end}`, () => {
						const p = page(had);
						p.agrees(gives, gets);
						let is = one;
						if (!when.startsWith('it was')) {
							tally.tells = null;
							p.barter.parts();
						}
						if (wears) {
							const { item } = [p.pack, p.pack.offered!].flatMap(({ grid }) => grid.placed).find(({ item }) => pile({ ref: item.item_ref as Ref, count: 1, ...own(item) }) === pile(one))!;
							item.wear += 7;
							is = { ...one, wear: item.wear };
						}
						move(p, is);
						const due = after(had, gives, gets);
						const zone = new Held(count(due), empty);
						const now = { ...sheet(due, [[2, gives, gets]]), bags: empty };
						const next = goes(p, zone, now);
						if (when.startsWith('it was')) next.hears('done', 2, gives, gets);
						tally.tells = () => {};
						next.sheet(now);
						const gone = ['a shop', 'a shelf'].includes(to);
						const refused = tally.owes().filter((deed) => zone.weighs(deed));
						// None is left to sell, or to lay down, by who had but the one and got none.
						expect(refused.length).toBe(!count(due)[STARTS] && ['the ground', 'the floor, let go of', 'where no floor is known yet', 'a dead one’s things', 'a shop', 'a shelf', 'the bag of an ally', 'the hand of an ally', 'the bag of a horse'].includes(to) ? 1 : 0);
						const left = gone && count(due)[STARTS] ? 1 : 0;
						const has = everywhere(next);
						expect(has.length, 'as many as are left').toBe(due.length - left);
						expect(written(due)).toEqual(expect.arrayContaining(has));
						expect(new Set(has).size).toBe(has.length);
						if (!gone) expect(has).toEqual(written(due));
						expect(has.concat(written(gives)).filter((s) => s === pile(edged)).length, 'and with the other').toBeLessThanOrEqual(1);
						// What the zone says to all that was done since changes nothing of that.
						next.sheet({ ...sheet([]), have: zone.sheet.have, bags: zone.sheet.bags, pages: [[PAGE, 1e6]], deals: now.deals });
						expect(everywhere(next), 'and once').toEqual(has);
					});
				}

	it('is there still where it lies as a save has it', () => {
		for (const at of ['drops', 'outside', 'aside'] as const) {
			const p = page([plain, edged]);
			p.agrees([edged], [some(ARROW, 5)]);
			tally.tells = null;
			p.barter.parts();
			moves['the ground'](p, edged);
			const owes = tally.owes();
			p.stores();
			const { drops, ...save } = saved();
			const from = { ...drops[0], ref: STARTS, from: { kind: 'prop', id: 'x' } } as (typeof drops)[number];
			const lies = [from, ...drops];
			const was = { ...save, drops: at === 'drops' ? lies : [], ...(at !== 'drops' && { [at]: { ...save[at], drops: lies } }) } as Save;
			const now = righted(was, { ...sheet([plain, some(ARROW, 5)], [[2, [edged], [some(ARROW, 5)]]]), bags: empty }, owes, 0);
			const all = at === 'drops' ? now.drops : now[at]!.drops;
			expect(all).toEqual([from, { ref: STARTS, count: 1, at: { x: 1, z: 2 } }]);
			expect([piles(new Pack(now.kept)), was[at]]).toEqual([written([some(ARROW, 5)]), at === 'drops' ? lies : { ...save[at], drops: lies }]);
		}
	});
});

describe('a save from another device, from before the trade, that wins', () => {
	const settledDeals: Deals = Array.from({ length: 16 }, (_, i) => [100 + i, [], []]);
	for (const [what, [had, gives, gets]] of Object.entries(trades))
		for (const [side, all, gave, got] of [['one', had, gives, gets], ['the other', [...gets, nicked, print(1)], gets, gives]] as const)
			it(`gets ${what} again, for ${side}, among others told of again`, () => {
				const due = after(all, gave, got);
				// The zone tells of those that are settled first, and then of those that no save has.
				const now = sheet(due, [...settledDeals, [2, gave, got]]);
				const old = page(all).before;
				const first = page(all);
				first.agrees(gave, got);
				first.hears('done', 2, gave, got);
				first.sheet(now);
				expect(piles(first.pack)).toEqual(written(due));
				disk = old;
				const second = loads(now);
				second.sheet(now);
				expect(piles(second.pack)).toEqual(written(due));
				expect(saved().settled).toContain(2);
				const again = loads(now);
				again.sheet({ ...now, deals: [...now.deals!].reverse() });
				expect(piles(again.pack), 'and once, in any order').toEqual(written(due));
			});

	it('never forgets one that is still told of', () => {
		disk = page([plain]).before;
		const old: Deals[number] = [7, [], [edged]];
		loads(sheet([plain, edged], [old]));
		for (let i = 0; i < 100; i++) loads(sheet([plain, edged], [old, [1000 + i, [], []]]));
		expect([saved().settled!.length, saved().settled![0], saved().settled!.at(-1)]).toEqual([64, 7, 1099]);
	});
});
