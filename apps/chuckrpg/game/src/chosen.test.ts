import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Game } from './game';
import type { Pack, Ref, Some } from './pack';
import type { Save } from './save';
import type { Deed, Own } from './tally';
import { Ground, Held } from './zone.fixture';

// Laid out once and not for each page, as that takes a second.
vi.mock('./folk', (real) => real());
vi.mock('./valley', (real) => real());
vi.mock('./account', () => ({ token: async () => 'x.y.z', holder: () => 'ann', known: null }));

const T = 1e12;
const SWORD = 'bronze-sword' as Ref;
const EDGE = 'sigil-of-the-edge' as Ref;
const flat = { struck: () => null, ground: () => 0, collide: () => {} } as never;
type Look = 'edged' | 'plain';
const lookOf = ({ sigil }: Pick<Some, 'sigil'>): Look => (sigil ? 'edged' : 'plain');
const one = (look: Look): Some => ({ ref: SWORD, count: 1, ...(look === 'edged' && { sigil: EDGE }) });

/** The server: what it was given to keep, and the zone's half of the character. */
class World {
	revision = 1;
	save!: Save;
	down = false;
	readonly ground = new Ground();
	readonly held: Held;
	readonly seats: number[] = [];
	readonly refused: Deed[] = [];

	constructor(have: Record<string, number>) {
		this.held = new Held(have, {}, this.ground);
	}

	readonly fetch = async (url: string, { method = 'GET', body }: { method?: string; body?: string } = {}): Promise<Response> => {
		if (this.down) throw new TypeError('no answer');
		const reply = (status: number, of: unknown) => new Response(JSON.stringify(of), { status });
		if (method === 'GET') return reply(200, { saves: [{ slot: 0, revision: this.revision, save: this.save, sheet: this.held.sheet, sheet_ms: 0 }] });
		const { revision, page } = Object.fromEntries(new URL(url, 'http://x').searchParams);
		const passed = this.seats.includes(Number(page)) && this.seats.at(-1) !== Number(page);
		if (passed || Number(revision) !== this.revision) return reply(409, { revision: this.revision });
		[this.save, this.revision] = [JSON.parse(body!), this.revision + 1];
		return reply(200, { revision: this.revision });
	};
}

/** A page of a browser that has these things kept, with its game made of what is in the slot, as main.ts does it. `reads` is whether its title reached the server. */
async function page(world: World, all: Map<string, string>, reads = true) {
	const use = () => vi.stubGlobal('localStorage', { getItem: (k: string) => all.get(k) ?? null, setItem: (k: string, v: string) => void all.set(k, v), removeItem: (k: string) => void all.delete(k) });
	use();
	vi.stubGlobal('fetch', world.fetch);
	vi.resetModules();
	const [roster, saves, { tally, lays, lifted, PAGE }, { Pack, own }, { Skills }, { Drops }, { Lying, relays, strewn }, { strays }] = [await import('./roster'), await import('./save'), await import('./tally'), await import('./pack'), await import('./skill'), await import('./loot'), await import('./lying'), await import('./strays')];
	if (reads) await roster.sync();
	const save = saves.read(0)!;
	const pack = new Pack(structuredClone(save.kept));
	const none = { arrows: { list: [] }, brands: { all: [] }, dropped: [], ground: flat };
	const clock = { now: 0 };
	const valley = { ...none, drops: new Drops(flat, clock) };
	const bodies: Pack[] = [];
	const hunts = { taken: [] as string[], paid: [...((save.hunts as { paid?: string[] } | undefined)?.paid ?? [])] };
	const game = {
		...valley, awake: true, slot: 0, seed: 3, outside: true, hours: 1, north: 0, quick: [], tipped: { of: 'poison', arrows: 0 }, found: new Set(), pins: {}, lairs: new Map(), trades: [], dig: {}, smith: {}, led: null, rolls: null, others: [],
		pack, skills: new Skills(save.skills), life: { now: 80, most: 100, dead: null }, energy: { now: 50 }, mana: { now: 20 }, me: { yaw: 1 }, feet: { x: 7, y: 0, z: 8, grounded: true, level: flat }, realm: { in: false },
		warren: { start: { x: 3, z: 4 }, keep: () => ({}), open: () => true }, walked: { kept: {} }, trod: { kept: '' }, lies: { dungeon: { ...none, drops: new Drops(flat, clock) }, valley }, keeps: [] as ((s: Save) => void)[],
	} as unknown as Game;
	const lain = relays(valley as never, () => 0, () => true, structuredClone(save.outside?.drops));
	Object.assign(game.lies.valley, { lain: lain.waits, relays: lain.adds });
	game.keeps.push((s) => {
		s.outside!.drops.push(...strewn(valley as never, true), ...lain.left());
		s.hunts = structuredClone(hunts) as never;
	});
	game.lying = new Lying(game);
	pack.thrown.push(...(save.over ?? []));
	tally.strays = () => strays(game, bodies);
	tally.opens(game, roster.owing(0), save.drawn, save);
	const saving = roster.autosave(game, { played: save.played, told: save.told, when: save.when });
	const again = vi.fn();
	roster.kept.again = again;

	let wire: Deed[] = [];
	const says = (page: number, refused: number[] = [], sheet = false): Own => ({ page, ack: world.held.acks.get(page) ?? 0, refused, kept: world.held.acks.get(page) ?? 0, kept_ms: 1, ...(sheet && { sheet: world.held.sheet }) });
	/** What fell to the player's feet comes to lie there. */
	const falls = () => {
		for (const some of pack.thrown.splice(0)) {
			pack.aloft.push(some);
			const pile = tally.calls();
			lays(() => void pack.aloft.splice(pack.aloft.indexOf(some), 1), pile);
			valley.drops.lay(some.ref, game.feet, some.print, some.wear, some.sigil, undefined, some.count, pile);
		}
	};
	const hears = () => {
		use();
		for (let i = 0; i < 4; i++) {
			tally.hurries();
			const deeds = wire.splice(0);
			if (world.seats.at(-1) !== PAGE) return;
			const refused = deeds.filter((deed) => world.held.weighs(deed));
			world.refused.push(...refused);
			const pages = [...new Set(deeds.map((d) => d.page))];
			const whole = refused.length > 0 || pages.some((p) => p !== PAGE);
			for (const of of [...pages.filter((p) => p !== PAGE), ...(pages.includes(PAGE) || whole ? [PAGE] : [])]) tally.hears(says(of, refused.filter((d) => d.page === of).map((d) => d.seq), whole && of === PAGE));
			falls();
		}
	};
	const cut = () => void (tally.tells = null);
	/** Is given the seat, and hears the zone if it has that `tell`. */
	const joins = async (tell = true) => {
		use();
		world.seats.push(PAGE);
		roster.joined(0);
		if (tell) {
			world.held.acks.set(PAGE, world.held.acks.get(PAGE) ?? 0);
			const pages = [...world.held.acks.keys()].sort((a, b) => +(a === PAGE) - +(b === PAGE));
			expect(roster.overtaken(pages)).toBe(false);
			wire = tally.owes();
			tally.tells = (deed) => void wire.push(deed);
			for (const of of pages) tally.hears(says(of, [], of === PAGE));
			falls();
			hears();
		}
		await roster.sent();
	};
	const stores = async () => {
		use();
		vi.setSystemTime(Date.now() + 1000);
		const done = roster.stores(game);
		await roster.sent();
		return done;
	};
	const find = (look: Look) => pack.grid.placed.find(({ item }) => item.item_ref === SWORD && lookOf(own(item)) === look)!;
	const lies = () => valley.drops.items.filter(({ ref }) => ref === SWORD);
	const does = {
		lays: (look: Look) => {
			const pile = tally.calls();
			lays(() => pack.scrap(find(look)), pile);
			valley.drops.lay(SWORD, game.feet, undefined, undefined, one(look).sigil, undefined, 1, pile);
		},
		dresses: (look: Look) => {
			const body = Object.assign(new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } }), { pile: tally.calls() });
			bodies.push(body);
			lays(() => (pack.scrap(find(look)), body.add(SWORD, 1, undefined, undefined, one(look).sigil)), body.pile);
		},
		throws: (look: Look) => {
			const some = one(look);
			pack.scrap(find(look));
			pack.aloft.push(some);
			tally.heaps([some], [7, 0, 8], false);
		},
		sells: (look: Look) => tally.deed('sold', 'smith', () => (pack.scrap(find(look)), pack.add('coin', 9))),
		gives: (look: Look) => {
			hears();
			const deal = { table: 3, gave: [one(look)], got: [] };
			tally.trades(deal);
			world.held.have[SWORD]--;
			world.held.deals = [{ table: 3, gave: [{ item: SWORD, ...one(look) }], got: [] }];
			tally.trades({ ...deal, done: true });
			tally.hears(says(PAGE, [], true));
		},
		buys: () => tally.deed('bought', 'smith', () => (pack.pay(5), pack.add(SWORD, 1))),
		takes: () => {
			const [item] = lies();
			lifted(item.pile, () => pack.add(SWORD, 1, undefined, undefined, item.sigil));
			valley.drops.take(item);
		},
		waits: (seconds: number) => {
			for (let left = seconds; left > 0; left -= 60) valley.drops.update(Math.min(60, left), { x: 99, y: 0, z: 99 });
		},
	};
	const counts = () => {
		const count = (all: readonly Pick<Some, 'count' | 'sigil'>[]) => [all.filter(({ sigil }) => sigil), all.filter(({ sigil }) => !sigil)].map((some) => some.reduce((n, s) => n + s.count, 0));
		const has = (all: Pick<Some, 'ref' | 'count' | 'sigil'>[]) => count(all.filter(({ ref }) => ref === SWORD));
		const mine = [...pack.grid.placed.map(({ item }) => item), ...Object.values(pack.worn.by_slot)].map((item) => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) }));
		const worn = bodies.flatMap(({ grid }) => grid.placed.map(({ item }) => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) })));
		return { pack: has([...mine, ...pack.thrown, ...pack.aloft]), piles: has([...lies().filter(({ of }) => !of), ...worn]), ground: has(world.ground.all().flatMap(({ items }) => [...items.values()])) };
	};
	return { ...roster, again, counts, cut, does, game, hears, hunts, joins, lies, pack, saving, stores, tally, use };
}
type Page = Awaited<ReturnType<typeof page>>;

const browser = () => new Map([['psx.owner', 'ann']]);
/** An account that has these swords and some coins. */
async function begun(...looks: Look[]) {
	const { Pack } = await import('./pack');
	const world = new World({ coin: 50, ...(looks.length && { [SWORD]: looks.length }) });
	const pack = new Pack();
	pack.add('coin', 50);
	for (const look of looks) pack.add(SWORD, 1, undefined, undefined, one(look).sigil);
	world.save = JSON.parse(JSON.stringify({ version: 1, seed: 3, when: T - 1e6, at: { x: 0, z: 0 }, yaw: 0, health: 80, energy: 50, mana: 20, skills: {}, allies: [], drops: [], outside: { drops: [], at: { x: 1, y: 0, z: 1, yaw: 0 } }, kept: pack.kept }));
	return world;
}
/** A page that plays, and has saved. */
async function plays(world: World, all: Map<string, string>) {
	const on = await page(world, all);
	await on.joins();
	expect([on.kept.halted, on.begins(), on.again.mock.calls.length]).toEqual([null, true, 0]);
	await on.stores();
	return on;
}
/** The first page saves something of its own that never reaches the server, and is gone. */
async function parted(one: Page, world: World) {
	one.use();
	one.cut();
	one.hunts.paid.push('mine');
	world.down = true;
	expect(await one.stores()).toBe(true);
	world.down = false;
}
/** Another device plays on from what the server has. */
async function elsewhere(world: World, does: (two: Page) => void) {
	const two = await plays(world, browser());
	two.hunts.paid.push('theirs');
	does(two);
	two.hears();
	expect(await two.stores()).toBe(true);
	return two;
}
/** The page is loaded anew twice: what is had, and where, is the same each time and as the zone has it. */
async function stays(world: World, all: Map<string, string>) {
	const seen = [];
	for (let i = 0; i < 2; i++) {
		const on = await page(world, all);
		await on.joins();
		expect([on.kept.halted, on.begins()], 'plays on').toEqual([null, true]);
		on.hears();
		const { pack, piles, ground } = on.counts();
		expect(pack[0] + pack[1], 'as many as the zone has').toBe(world.held.have[SWORD] ?? 0);
		const named = [...world.held.piles.values()].flat().filter(({ ref }) => ref === SWORD);
		expect(piles, 'as lies there by the zone').toEqual([named.filter((s) => s.sigil).length, named.filter((s) => !s.sigil).length]);
		expect(on.tally.owes()).toEqual([]);
		seen.push({ pack, piles, ground, coins: on.pack.count('coin'), paid: on.hunts.paid, lain: on.lies().map(on.game.lies.valley.drops.lain) });
		expect(await on.stores()).toBe(true);
	}
	expect(seen[1], 'and after a reload').toEqual(seen[0]);
	return seen[0];
}

beforeEach(() => {
	vi.useFakeTimers({ toFake: ['Date'], now: T });
	return () => void vi.useRealTimers();
});

type Went = 'lays' | 'dresses' | 'throws' | 'sells' | 'gives';
const nowhere = { pack: [0, 0], piles: [0, 0], ground: [0, 0] };
const ends: Record<Went, Partial<typeof nowhere>> = { lays: { piles: [1, 0] }, dresses: { piles: [1, 0] }, throws: { ground: [1, 0] }, sells: {}, gives: {} };
const all = Object.keys(ends) as Went[];

/** The question, on a page with a save of before `did` was done with the good sword elsewhere. */
async function asked(looks: Look[], did: (two: Page) => void, hears = true) {
	const world = await begun(...looks);
	const mine = browser();
	await parted(await plays(world, mine), world);
	await elsewhere(world, did);
	const on = await page(world, mine, false);
	const [revision, slot] = [world.revision, mine.get('psx.save.ann.0')];
	await on.joins(hears);
	expect([on.kept.halted, world.revision, mine.get('psx.save.ann.0') === slot], 'nothing is written before the answer').toEqual(['both', revision, true]);
	return { mine, on, world };
}

describe('a sword with a sigil, once the player chose of two saves', () => {
	it.each(all.flatMap((went) => [true, false].map((heard) => [went, heard] as const)))('is not had again with the older one, where the other page %s it (the sheet was heard: %s)', async (went, heard) => {
		const { mine, on, world } = await asked(['edged'], (two) => two.does[went]('edged'), heard);
		await on.chooses(true);
		expect(await stays(world, mine)).toMatchObject({ ...nowhere, ...ends[went], paid: ['mine'], coins: went === 'sells' ? 59 : 50 });
		expect(world.refused).toEqual([]);
	});

	it.each((['lays', 'dresses', 'gives'] as const).flatMap((went) => [true, false].map((heard) => [went, heard] as const)))('is told from a plain one that was there all along, where the other page %s it (%s)', async (went, heard) => {
		const { mine, on, world } = await asked(['edged', 'plain'], (two) => two.does[went]('edged'), heard);
		await on.chooses(true);
		expect(await stays(world, mine)).toMatchObject({ ...nowhere, ...ends[went], pack: [0, 1], paid: ['mine'] });
	});

	it.each(all.flatMap((went) => [true, false].map((bought) => [went, bought] as const)))('is as the other page left it with the newer one, which %s it (and bought a plain one: %s)', async (went, bought) => {
		const { mine, on, world } = await asked(['edged'], (two) => {
			two.does[went]('edged');
			if (bought) two.does.buys();
		});
		await on.chooses(false);
		expect(await stays(world, mine)).toMatchObject({ ...nowhere, ...ends[went], pack: [0, Number(bought)], paid: ['theirs'] });
	});
});

describe('what the page before did to a pile, for the one that goes on from another save', () => {
	const runs = (on: Page) => {
		on.does.waits(1800);
		on.tally.tidies();
	};
	const lays = (on: Page) => on.does.lays('edged');
	const takes = (on: Page) => on.does.takes();
	const none = () => {};
	const [pile, pack] = [{ ...nowhere, piles: [1, 0] }, { ...nowhere, pack: [1, 0] }];
	type Does = (on: Page) => void;

	it.each<[string, Does, Does, object]>([
		['laid and saved', lays, none, pile],
		['laid after its last save', none, lays, pile],
		['taken up after its last save', lays, takes, pack],
		['run out after its last save', lays, runs, nowhere],
		['laid and run out after its last save', none, (on) => (lays(on), runs(on)), nowhere],
		['taken up and saved', (on) => (lays(on), on.hears(), takes(on)), none, pack],
		['taken up and laid anew after its last save', lays, (on) => (takes(on), on.hears(), lays(on)), pile],
	])('has it once where the save is loaded by itself: %s', async (_, before, after, is) => {
		for (const same of [false, true]) {
			const world = await begun('edged');
			const [mine, its] = [browser(), browser()];
			const first = await plays(world, mine);
			const two = await page(world, same ? mine : its);
			first.use();
			first.hunts.paid.push('first');
			before(first);
			first.hears();
			expect(await first.stores()).toBe(true);
			after(first);
			first.hears();
			await two.joins();
			await vi.waitFor(() => expect(two.again).toHaveBeenCalledTimes(1));
			expect(await two.stores(), 'nothing of its older game').toBe(false);
			expect(await stays(world, same ? mine : its)).toMatchObject({ ...is, paid: ['first'] });
			expect(world.refused).toEqual([]);
		}
	});

	const sells = (on: Page) => on.does.sells('edged');
	it.each<[string, Does, Does, Does, object, number]>([
		['laid', none, lays, none, pile, 0],
		['laid, and sold by the other', none, lays, sells, nowhere, 1],
		['laid, and laid by the other', none, lays, lays, pile, 1],
		['taken up', lays, takes, none, pack, 0],
		['taken up, and by the other too', lays, takes, takes, pack, 1],
		['taken up, and run out for the other', lays, takes, runs, nowhere, 1],
		['run out', lays, runs, none, nowhere, 0],
		['run out, and for the other too', lays, runs, runs, nowhere, 1],
	])('is weighed once, however late it is told: %s', async (_, before, owes, does, is, refused) => {
		for (const how of ['unasked', 'paused', 'mine', 'theirs'] as const) {
			const world = await begun('edged');
			const mine = browser();
			const first = await plays(world, mine);
			before(first);
			first.hears();
			await first.stores();
			first.cut();
			owes(first);
			if (how === 'unasked') {
				vi.setSystemTime(Date.now() + 1000);
				first.saving.tick();
			} else {
				if (how === 'paused') first.saving.tick();
				await parted(first, world);
			}
			expect(first.owing(0).length, how).toBeGreaterThan(0);
			await elsewhere(world, does);
			if (how === 'paused') {
				first.kept.parts = 'long';
				world.down = true;
				expect(await first.stores(), 'as it does when it is hidden').toBe(true);
				world.down = false;
				first.halts();
				await first.sync();
			} else if (how !== 'unasked') {
				const on = await page(world, mine, false);
				await on.joins(false);
				expect(on.kept.halted).toBe('both');
				await on.chooses(how === 'mine');
			}
			const got = await stays(world, mine);
			expect(got.paid).toEqual([how === 'mine' ? 'mine' : 'theirs']);
			expect(got, how).toMatchObject(is);
			expect(world.refused.length, how).toBe(refused);
		}
	});

	it('is as old as in the save that is gone on from, and new where that did not have it', async () => {
		for (const [chosen, laid, age] of [[true, true, 300], [false, true, 700], [true, false, 0], [false, false, 600]] as const) {
			const world = await begun('edged');
			const mine = browser();
			const first = await plays(world, mine);
			if (laid) {
				lays(first);
				first.does.waits(100);
				first.hears();
				await first.stores();
				first.does.waits(200);
			}
			await parted(first, world);
			await elsewhere(world, (two) => {
				if (!laid) lays(two);
				two.does.waits(600);
			});
			const on = await page(world, mine, false);
			await on.joins();
			await on.chooses(chosen);
			const { lain, piles } = await stays(world, mine);
			expect([piles, lain], `${chosen} ${laid}`).toEqual([[1, 0], [age]]);
		}
	});

	it('is gone for good where it ran out between the last save and the answer', async () => {
		const world = await begun('edged');
		const mine = browser();
		const first = await plays(world, mine);
		lays(first);
		first.does.waits(1790);
		first.hears();
		await first.stores();
		await parted(first, world);
		await elsewhere(world, none);
		const on = await page(world, mine, false);
		on.does.waits(20);
		await on.joins();
		expect(on.kept.halted).toBe('both');
		await on.chooses(true);
		expect(await stays(world, mine)).toMatchObject({ ...nowhere, paid: ['mine'] });
	});
});
