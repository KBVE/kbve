import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Game } from './game';
import { Pack, own } from './pack';
import type { Save } from './save';
import type { Deed, Sheet } from './tally';

vi.mock('./account', () => ({ token: async () => 'x.y.z', holder: () => who.is ?? localStorage.getItem('psx.owner'), known: null }));
/** Who the browser's token is for, if not whose characters are played. */
const who = vi.hoisted(() => ({ is: null as string | null }));

const save = (when: number, seed = 1) => ({ version: 1, seed, when }) as Save;
const none = { revision: 0, save: null };

/** What the zone's characters.rs does, for one account. */
const zone = { slots: new Map<number, { revision: number; save: Save | null; sheet?: Sheet; sheet_ms?: number }>(), down: false, asked: [] as string[], did: null as ((method: string) => void) | null, seats: [] as number[] };
const reply = (status: number, of: unknown) => new Response(JSON.stringify(of), { status });
async function fetched(url: string, { method = 'GET', body }: { method?: string; body?: string } = {}): Promise<Response> {
	if (zone.down) throw new TypeError('no answer');
	zone.asked.push(`${method} ${url.replace(/&page=[1-9]\d*/, '')}`);
	if (method === 'GET') return reply(200, { saves: [...zone.slots].map(([slot, of]) => ({ slot, ...of })) });
	const [, slot, seen] = /saves\/(\d)\?revision=(\d+)&page=[1-9]/.exec(url)!.map(Number);
	const { revision, ...of } = zone.slots.get(slot) ?? none;
	const page = Number(/page=(\d+)/.exec(url)![1]);
	const passed = method === 'PUT' && zone.seats.includes(page) && zone.seats.at(-1) !== page;
	if (passed || seen !== revision) return reply(409, { revision });
	zone.slots.set(slot, { ...(method === 'PUT' && of), revision: revision + 1, save: body ? JSON.parse(body) : null });
	zone.did?.(method);
	return reply(200, { revision: revision + 1 });
}

/** A browser of its own, with its own storage. */
async function browser(had: Record<string, string> | Map<string, string> = {}) {
	const all = had instanceof Map ? had : new Map(Object.entries(had));
	const storage = { getItem: (k: string) => all.get(k) ?? null, setItem: (k: string, v: string) => void all.set(k, v), removeItem: (k: string) => void all.delete(k) };
	const use = () => vi.stubGlobal('localStorage', storage);
	use();
	vi.resetModules();
	const [roster, kept, { tally, PAGE }] = [await import('./roster'), await import('./save'), await import('./tally')];
	return { ...roster, ...kept, all, tally, PAGE, use, when: () => [0, 1, 2].map((n) => kept.read(n)?.when ?? null) };
}
const there = () => [0, 1, 2].map((n) => zone.slots.get(n)?.save?.when ?? null);

beforeEach(() => {
	zone.slots.clear();
	[zone.down, zone.asked, zone.did, zone.seats, who.is] = [false, [], null, [], null];
	vi.stubGlobal('fetch', fetched);
});

describe('the characters of an account', () => {
	it('are those of a guest who signs in for the first time, who keeps theirs, and of nobody after', async () => {
		const b = await browser({ 'psx.save': JSON.stringify(save(5)), 'psx.save.2': JSON.stringify(save(7)) });
		b.belongs('ann');
		await b.sync();
		expect([b.when(), there()]).toEqual([[5, null, 7], [5, null, 7]]);
		expect(zone.asked.filter((a) => a.startsWith('PUT'))).toEqual(['PUT ./saves/0?revision=0&adopts=1', 'PUT ./saves/2?revision=0&adopts=1']);
		b.write(save(9), 0);
		await b.sync();
		expect(zone.asked.at(-1), 'only once').toBe('PUT ./saves/0?revision=1');
		b.belongs(null);
		expect(b.when()).toEqual([5, null, 7]);
		zone.slots.clear();
		b.belongs('bob');
		await b.sync();
		expect([b.when(), there()]).toEqual([[null, null, null], [null, null, null]]);
	});

	it('go on in another browser from where they were left, and come back', async () => {
		const one = await browser();
		one.belongs('ann');
		await one.sync();
		one.write(save(10), 1);
		one.sends(1);
		await one.sync();
		const two = await browser({ 'psx.save': JSON.stringify(save(99)) });
		two.belongs('ann');
		await two.sync();
		expect(two.when(), 'and not the guest there').toEqual([null, 10, null]);
		two.write(save(20), 1);
		await two.sync();
		one.use();
		await one.sync();
		expect([one.when(), there()]).toEqual([[null, 20, null], [null, 20, null]]);
	});

	it('are erased everywhere, and can be begun anew in the same slot', async () => {
		const one = await browser();
		one.belongs('ann');
		one.write(save(10), 0);
		await one.sync();
		const two = await browser();
		two.belongs('ann');
		await two.sync();
		two.erases(0);
		await two.sync();
		expect(there()).toEqual([null, null, null]);
		one.use();
		await one.sync();
		expect(one.when()).toEqual([null, null, null]);
		one.write(save(30), 0);
		await one.sync();
		expect(there()).toEqual([30, null, null]);
	});

	it('are played on while the server is away, which is told of once, and sent later', async () => {
		const b = await browser();
		b.belongs('ann');
		expect(b.heard()).toBe(false);
		zone.down = true;
		await expect(b.sync()).rejects.toThrow();
		expect(b.heard()).toBe(false);
		zone.down = false;
		await b.sync();
		expect(b.heard()).toBe(true);
		zone.down = true;
		b.lost.tell = vi.fn();
		for (const when of [40, 41]) {
			b.write(save(when), 0);
			b.sends(0);
		}
		await expect(b.sync()).rejects.toThrow();
		expect(b.lost.tell).toHaveBeenCalledTimes(1);
		zone.down = false;
		await b.sync();
		expect(there()).toEqual([41, null, null]);
	});

	it('are never put back by a page that was away while they were played elsewhere', async () => {
		const one = await browser();
		one.belongs('ann');
		one.write(save(10), 0);
		await one.sync();
		one.write(save(11), 0);
		zone.slots.set(0, { revision: 9, save: save(50) });
		one.sends(0);
		await one.sync();
		expect([one.when()[0], there()[0]]).toEqual([50, 50]);
		// But who plays there now goes on from here.
		zone.slots.set(0, { revision: 12, save: save(55) });
		one.write(save(60), 0);
		one.sends(0);
		await one.sync();
		expect([one.when()[0], there()[0], zone.slots.get(0)!.revision]).toEqual([60, 60, 13]);
	});

	it('are asked for no more than need be', async () => {
		const b = await browser();
		b.belongs('ann');
		b.write(save(10), 0);
		await b.sync();
		zone.asked = [];
		await b.sync();
		expect(zone.asked).toEqual(['GET ./saves']);
		b.belongs(null);
		await b.sync();
		b.sends(0);
		await b.sync();
		expect(zone.asked).toHaveLength(1);
	});

	it('are not lost with a save that is spoiled here', async () => {
		const b = await browser();
		b.belongs('ann');
		for (const when of [10, 11]) b.write(save(when), 0);
		await b.sync();
		localStorage.setItem('psx.save.ann.0', '{half');
		expect(b.when()[0]).toBe(10);
		await b.sync();
		expect([b.when()[0], there()[0]]).toEqual([11, 11]);
	});
});

describe('a game that is played', () => {
	const playing = (more: object = {}) => ({ awake: true, slot: 0, life: { dead: null }, realm: { in: false }, led: null, rolls: null, me: { yaw: 0 }, feet: { grounded: true, x: 5, z: 5 }, pack: { hand: null }, dig: { out: false }, smith: { out: false }, trades: [{ out: false }], outside: true, warren: { open: () => false }, ...more }) as unknown as Game;

	it('is saved only as it can be gone on with', async () => {
		const { settled } = await browser();
		expect(settled(playing())).toBe(true);
		for (const bad of [{ slot: null }, { life: { dead: 1 } }, { realm: { in: true } }, { led: { x: 0, z: 0 } }, { rolls: {} }, { feet: { grounded: false, x: 5, z: 5 } }, { pack: { hand: {} } }, { trades: [{ out: true }] }, { outside: false }]) expect(settled(playing(bad)), JSON.stringify(bad)).toBe(false);
		expect(settled(playing({ outside: false, warren: { open: () => true } }))).toBe(true);
	});

	it('is saved twice a minute and before it waits, and no more once it goes on elsewhere', async () => {
		vi.useFakeTimers({ toFake: ['Date'], now: 1e12 });
		try {
			const b = await browser();
			const kept = await import('./save');
			const keep = vi.spyOn(kept, 'keep').mockImplementation(() => save(Date.now()));
			b.belongs('ann');
			const game = playing();
			const { tick, now } = b.autosave(game);
			b.joined(0);
			tick();
			expect(keep).not.toHaveBeenCalled();
			vi.setSystemTime(1e12 + 30_000);
			for (let i = 0; i < 3; i++) tick();
			await b.sent();
			expect([b.when()[0], there()[0], b.kept.here, b.kept.there]).toEqual(Array(4).fill(1e12 + 30_000));
			vi.setSystemTime(1e12 + 40_000);
			now();
			await b.sent();
			expect([keep.mock.calls.length, there()[0]]).toEqual([2, 1e12 + 40_000]);
			b.kept.ended = true;
			vi.setSystemTime(1e12 + 90_000);
			tick();
			now();
			await b.sent();
			expect(there()[0]).toBe(1e12 + 40_000);
		} finally {
			vi.useRealTimers();
		}
	});
});

describe('what an account has done', () => {
	const deed = (page: number, seq: number, ref = 'coin', by = 5): Deed => ({ page, seq, kind: 'found', by: '', changes: [[ref, by]], learnt: [] });
	const full = (when: number, coins: number, more: object = {}) => {
		const pack = new Pack();
		pack.add('coin', coins);
		return { ...save(when), at: { x: 1, z: 2 }, altar: { x: 3, z: 4 }, health: 50, energy: 40, mana: 30, kept: pack.kept, skills: { mining: 10 }, outside: { drops: [], at: { x: 20, z: 30, yaw: 1 } }, ...more } as unknown as Save;
	};
	const coins = (s: Save | null) => new Pack(structuredClone(s!.kept)).count('coin');
	const sheet = (coin: number, more: Partial<Sheet> = {}): Sheet => ({ have: { 'iron-sword': 1, coin }, skills: { mining: 10 }, vitals: null, place: null, pages: [], ...more });
	const owed = (...all: [number, Deed[]][]) => ({ 'psx.owner': 'ann', 'psx.owes.ann.0': JSON.stringify(all) });

	it('is sent on by the next page until it is written, and the save is mended by what the zone has not weighed', async () => {
		const b = await browser({ ...owed([7, [deed(7, 1), deed(7, 2)]], [9, [deed(9, 1)]]), 'psx.save.ann.0': JSON.stringify(full(10, 3)) });
		zone.slots.set(0, { revision: 1, save: full(10, 3), sheet: sheet(8, { pages: [[7, 1]] }), sheet_ms: 0 });
		await b.sync();
		expect(b.owing(0).map(({ page, seq }) => [page, seq])).toEqual([[7, 1], [7, 2], [9, 1]]);
		expect([coins(b.read(0)), coins(zone.slots.get(0)!.save)]).toEqual([18, 18]);
		expect(b.read(0)!.when).toBeGreaterThan(10);
		zone.asked = [];
		await b.sync();
		expect(zone.asked, 'once mended it is left').toEqual(['GET ./saves']);
	});

	it('is known of a trade that was agreed to, whichever save the server has, until a sheet has it', async () => {
		const deal = { table: 4, gave: [{ ref: 'coin' as const, count: 3 }], got: [{ ref: 'old-polaroid' as const, count: 1, print: 5 }] };
		const have = { 'iron-sword': 1, 'old-polaroid': 1 };
		const prints = (s: Save | null) => new Pack(structuredClone(s!.kept)).grid.placed.filter(({ item }) => item.item_ref === 'old-polaroid').map(({ item }) => own(item).print);
		const seen = { 'psx.owner': 'ann', 'psx.seen.ann': JSON.stringify({ 0: { revision: 1, when: 10 } }) };
		// What was saved as it was agreed to never reached the server.
		const b = await browser({ ...seen, 'psx.save.ann.0': JSON.stringify(full(20, 3, { deal })) });
		zone.slots.set(0, { revision: 1, save: full(10, 3), sheet: sheet(3), sheet_ms: 0 });
		await b.sync();
		expect([b.read(0)!.deal, zone.slots.get(0)!.save!.deal], 'not struck yet').toEqual([deal, deal]);
		zone.slots.set(0, { ...zone.slots.get(0)!, sheet: { ...sheet(0), have, deals: [{ table: 4, gave: [{ item: 'coin', count: 3 }], got: [{ item: 'old-polaroid', count: 1, print: 5 }] }] } });
		// Another browser has it from there.
		const c = await browser({ 'psx.owner': 'ann' });
		await c.sync();
		for (const s of [c.read(0), zone.slots.get(0)!.save]) expect([coins(s), prints(s), s!.deal, s!.settled]).toEqual([0, [5], undefined, [4]]);
	});

	it('gets a trade again where a later save from before it wins, for what was given and what was got', async () => {
		const [edge, worn] = [{ sigil: 'sigil-of-the-edge' }, { wear: 9 }];
		const holding = (when: number, all: object[], more: object = {}) => {
			const pack = new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
			pack.holds(all.map((of) => ({ item_ref: 'iron-sword', count: 1, wear: 0, tier: 0, ...of })) as never);
			return full(when, 0, { kept: pack.kept, ...more });
		};
		const swords = (s: Save | null) => new Pack(structuredClone(s!.kept)).grid.placed.map(({ item }) => JSON.stringify(own(item))).sort();
		const told = (of: object) => [{ item: 'iron-sword', count: 1, wear: 0, ...of }];
		for (const [gave, got] of [[edge, worn], [worn, edge]]) {
			const deals = [...Array.from({ length: 16 }, (_, i) => ({ table: 50 + i, gave: [], got: [] })), { table: 4, gave: told(gave), got: told(got) }];
			zone.slots.set(0, { revision: 2, save: holding(20, [{}, got], { settled: deals.map(({ table }) => table) }), sheet: sheet(0, { have: { 'iron-sword': 2 }, deals }), sheet_ms: 0 });
			const b = await browser({ 'psx.owner': 'ann', 'psx.seen.ann': JSON.stringify({ 0: { revision: 1, when: 10 } }), 'psx.save.ann.0': JSON.stringify(holding(30, [{}, gave])) });
			await b.sync();
			await b.sync();
			for (const s of [b.read(0), zone.slots.get(0)!.save]) expect([swords(s), s!.settled]).toEqual([swords(holding(0, [{}, got])), deals.map(({ table }) => table)]);
		}
	});

	it('goes with the character when that is erased, and is nobody else\'s', async () => {
		const b = await browser(owed([7, [deed(7, 1)]]));
		expect(b.owing(0)).toHaveLength(1);
		b.belongs(null);
		expect(b.owing(0)).toEqual([]);
		b.belongs('ann');
		b.write(full(10, 3), 0);
		b.erases(0);
		await b.sync();
		expect([b.owing(0), b.all.has('psx.owes.ann.0')]).toEqual([[], false]);
	});

	it('leads on from where the zone last had them, once the save is older than that', async () => {
		const { righted } = await browser();
		const was = full(1000, 3);
		const later = sheet(3, { vitals: { health: 20, energy: 5, mana: 6 }, place: { foot: [90, 1, 80], yaw: Math.PI, below: false } });
		expect(righted(was, later, [], 3000), 'the zone is told a moment after').toBe(was);
		const now = righted(was, later, [], 60_000);
		expect([now.health, now.energy, now.mana, now.outside!.at, now.at]).toEqual([20, 5, 6, { x: 90, y: 1, z: 80, yaw: 0 }, was.at]);
		expect(righted(was, sheet(3, { vitals: { health: 50, energy: 40, mana: 30 }, place: { foot: [20, 0, 30.2], yaw: 0, below: false } }), [], 60_000)).toEqual({ ...was, outside: { ...was.outside, at: { x: 20, y: 0, z: 30, yaw: 1 } } });
		// A save that does not say how high they were has it from there, however old that is, but nothing else and from nowhere else.
		expect(righted(was, sheet(3, { place: { foot: [20.5, 6.6, 30], yaw: 0, below: false } }), [], 0).outside!.at).toEqual({ x: 20, y: 6.6, z: 30, yaw: 1 });
		expect(righted(was, sheet(3, { place: { foot: [20, 6.6, 32], yaw: 0, below: false } }), [], 0)).toBe(was);
		expect(righted(was, sheet(3, { place: { foot: [20, 6.6, 30], yaw: 0, below: true } }), [], 0)).toBe(was);
		// One who went upstairs since is over where the save has them.
		const below = full(1000, 3, { outside: { drops: [], at: { x: 20, y: 3, z: 30, yaw: 1 } } });
		const over = (y: number) => righted(below, sheet(3, { place: { foot: [20, y, 30], yaw: Math.PI, below: false } }), [], 60_000);
		expect(over(3.2)).toBe(below);
		expect(over(6.6).outside!.at).toEqual({ x: 20, y: 6.6, z: 30, yaw: 0 });
		// A save of before traits that was full does not hide what was felt since, however near.
		const near = sheet(3, { vitals: { health: 50 - 1 / 64, energy: 40, mana: 30 } });
		expect(righted(was, near, [], 60_000).health).toBe(50 - 1 / 64);
		const since = { ...was, health: 50 - 1 / 64 };
		expect(righted(since, near, [], 60_000)).toBe(since);
		// Whoever died goes on from the altar, and one from below comes out of it.
		expect(righted(was, { ...later, vitals: { health: 0, energy: 0, mana: 0 } }, [], 60_000)).toBe(was);
		expect(righted({ ...was, outside: { drops: [] } }, later, [], 60_000)).toMatchObject({ at: { x: 3, z: 4 }, outside: { at: { x: 90, z: 80 } } });
	});

	it('leads on below only to where one can stand', async () => {
		const { righted, SHARED } = await browser();
		const { Warren } = await import('./warren');
		const { CELL } = await import('./dungeon');
		const { start } = new Warren(SHARED);
		const was = full(1000, 3, { seed: SHARED });
		const at = (x: number, z: number) => righted(was, sheet(3, { place: { foot: [x, 0, z], yaw: 0, below: true } }), [], 60_000);
		expect(at(start.x, start.z)).toMatchObject({ at: { x: start.x, z: start.z }, outside: { drops: [] } });
		expect(at(start.x, start.z).outside!.at).toBeUndefined();
		const wall = { x: -0.5 * CELL, z: -0.5 * CELL };
		while (new Warren(SHARED).open(Math.floor(wall.x / CELL), Math.floor(wall.z / CELL))) wall.x -= CELL;
		expect(at(wall.x, wall.z)).toBe(was);
	});

	it('is not lost for want of room: what does not fit lies at their feet', async () => {
		const { righted } = await browser();
		const now = righted(full(10, 3), { ...sheet(3), have: { 'iron-sword': 1, coin: 3, 'vanguard-breastplate': 40 } }, [], 0);
		expect(now.over!.every(({ ref }) => ref === 'vanguard-breastplate')).toBe(true);
		const lies = now.over!.reduce((n, { count }) => n + count, 0);
		expect(new Pack(structuredClone(now.kept)).count('vanguard-breastplate') + lies).toBe(40);
		expect(righted(now, { ...sheet(3), have: { 'iron-sword': 1, coin: 3, 'vanguard-breastplate': 40 } }, [], 0)).toBe(now);
	});

	it('is not taken to the account of someone else who has signed in since', async () => {
		const b = await browser({ 'psx.owner': 'ann' });
		b.write(full(10, 3), 0);
		who.is = 'bob';
		await expect(b.sync()).rejects.toThrow();
		expect(zone.asked).toEqual([]);
	});

	it('is kept in the browser as it is done, beside that of other pages, and saved soon after', async () => {
		vi.useFakeTimers({ toFake: ['Date'], now: 1e12 });
		try {
			const b = await browser(owed([7, [deed(7, 1)]]));
			const { Skills } = await import('./skill');
			const pack = new (await import('./pack')).Pack();
			const keep = vi.spyOn(await import('./save'), 'keep').mockImplementation(() => save(Date.now()));
			const game = { awake: true, slot: 0, life: { dead: null }, realm: { in: false }, me: { yaw: 0 }, feet: { grounded: true }, pack, skills: new Skills(), dig: {}, smith: {}, trades: [], outside: true } as unknown as Game;
			b.tally.opens(game);
			const { tick } = b.autosave(game);
			const wait = (ms: number) => {
				vi.setSystemTime(Date.now() + ms);
				tick();
			};
			wait(0);
			pack.add('coin', 5);
			b.tally.tick(1);
			wait(1000);
			expect(b.owing(0).map(({ page, seq }) => [page, seq])).toEqual([[7, 1], [b.PAGE, 1]]);
			wait(1000);
			expect(keep).not.toHaveBeenCalled();
			wait(2000);
			expect(keep).toHaveBeenCalledTimes(1);
			wait(5000);
			expect(keep, 'and then twice a minute').toHaveBeenCalledTimes(1);
			b.tally.hears({ page: b.PAGE, ack: 1, refused: [], kept: 0, kept_ms: 1 });
			wait(1000);
			expect(b.owing(0).map(({ page }) => page), 'heard, but not written').toEqual([7, b.PAGE]);
			b.tally.hears({ page: b.PAGE, ack: 1, refused: [], kept: 1, kept_ms: 2 });
			wait(1000);
			expect(b.owing(0).map(({ page }) => page)).toEqual([7]);
		} finally {
			vi.useRealTimers();
		}
	});

	it('is saved without a hitch', async () => {
		const b = await browser({ 'psx.owner': 'ann' });
		const { Walked } = await import('./walked');
		const { Trod } = await import('./trod');
		const { BLOCK } = await import('./dungeon');
		const pack = new (await import('./pack')).Pack();
		for (let i = 0; i < 60; i++) pack.add('coin', 100);
		for (const [i, grid] of ['a', 'b', 'c', 'd', 'e'].entries()) pack.kept.grids[grid] = { width: 10, height: 6, placed: Array.from({ length: 60 }, (_, n) => ({ item: { item_ref: 'coin', count: i + n, wear: 0, tier: 0 }, x: n % 10, y: Math.floor(n / 10), turned: false })) } as never;
		const walked = new Walked({ blocks: Object.fromEntries(Array.from({ length: 1500 }, (_, i) => [`${i},0`, '1'.repeat(BLOCK * BLOCK)])), signs: [] });
		const marks = Array.from({ length: 4000 }, (_, i) => [`${i},0,${i % 9}`, 3] as [string, number]);
		const none = { dropped: [] };
		const game = { pack, feet: { x: 1, z: 1 }, life: { now: 5, most: 45 }, energy: { now: 5 }, mana: { now: 5 }, quick: [], tipped: { of: 'poison', arrows: 0 }, skills: { xp: {} }, me: { yaw: 0 }, lairs: new Map(), seed: 3, outside: true, slot: 0, warren: { start: { x: 0, z: 0 }, keep: () => ({ blows: [...marks] }) }, found: new Set(), walked, trod: new Trod(), pins: {}, lies: { dungeon: none, valley: none }, keeps: [(s: Save) => void (s.haunts = { dead: marks.map(([id]) => id), changed: [] })] } as unknown as Game;
		expect(b.keep(game).health, 'never whole').toBe(5 - 1 / 64);
		b.laid(3);
		const took = Array.from({ length: 9 }, () => {
			const from = performance.now();
			b.write(b.keep(game), 0);
			return performance.now() - from;
		}).sort((x, y) => x - y);
		const size = b.all.get('psx.save.ann.0')!.length;
		console.info(`a save of ${Math.round(size / 1024)} KB is made and kept in ${took[4].toFixed(1)} ms, at most ${took[8].toFixed(1)}`);
		expect(size).toBeGreaterThan(300_000);
		// The quickest of the nine, which a busy machine disturbs least; it takes about 10 ms.
		expect(took[0]).toBeLessThan(100);
	});
});

describe('a new character in the slot of one that was erased', () => {
	const sheet: Sheet = { have: { coin: 99 }, skills: {}, pages: [] };
	const owes = [[7, [{ page: 7, seq: 1, kind: 'found', by: '', changes: [['coin', 5]], learnt: [] }]]];
	const old = { ...save(10), kept: new Pack().kept } as Save;
	const fresh = { ...save(20), kept: new Pack().kept } as Save;
	const writes = () => zone.asked.filter((a) => !a.startsWith('GET'));
	const begun = async () => {
		zone.slots.set(0, { revision: 3, save: old, sheet });
		const b = await browser({ 'psx.owner': 'ann', 'psx.save.ann.0': JSON.stringify(old), 'psx.seen.ann': JSON.stringify({ 0: { revision: 3, when: 10 } }), 'psx.owes.ann.0': JSON.stringify(owes) });
		zone.asked = [];
		return b;
	};
	const clean = (b: Awaited<ReturnType<typeof begun>>) => {
		expect(writes()).toEqual(['DELETE ./saves/0?revision=3', 'PUT ./saves/0?revision=4']);
		expect([zone.slots.get(0), b.when()[0], b.lingers(0), b.owing(0)]).toEqual([{ revision: 5, save: fresh }, 20, false, []]);
	};

	it('goes after that is erased, however quickly it is made', async () => {
		const b = await begun();
		b.erases(0);
		b.write(fresh, 0);
		b.sends(0);
		expect(b.lingers(0)).toBe(true);
		await b.sent();
		clean(b);
	});

	it('goes after that is erased, if it is made while the server is asked to', async () => {
		const b = await begun();
		zone.did = (method) => method === 'DELETE' && b.write(fresh, 0);
		b.erases(0);
		await b.sent();
		clean(b);
	});

	it('goes after that is erased, once the server is there again, and is not mended by the old sheet', async () => {
		const b = await begun();
		zone.down = true;
		b.erases(0);
		b.write(fresh, 0);
		b.sends(0);
		await b.sent();
		expect([writes(), b.lingers(0)]).toEqual([[], true]);
		zone.down = false;
		await b.sync();
		clean(b);
	});

	it('goes after that is erased, though the old one was still being saved', async () => {
		const b = await begun();
		b.write({ ...old, when: 11 }, 0);
		zone.did = () => {
			zone.did = null;
			b.erases(0);
			b.write(fresh, 0);
		};
		b.sends(0);
		await b.sent();
		await b.sync();
		expect(writes()).toEqual(['PUT ./saves/0?revision=3', 'DELETE ./saves/0?revision=4', 'PUT ./saves/0?revision=5']);
		expect([zone.slots.get(0), b.lingers(0)]).toEqual([{ revision: 6, save: fresh }, false]);
	});

	it('has nothing put to it by a page that still plays the old one', async () => {
		const b = await begun();
		vi.spyOn(await import('./save'), 'keep').mockImplementation(() => save(99));
		const pack = new (await import('./pack')).Pack();
		const { Skills } = await import('./skill');
		const game = { awake: true, slot: 0, life: { dead: null }, realm: {}, me: { yaw: 0 }, feet: { grounded: true }, pack, dig: {}, smith: {}, trades: [], outside: true } as unknown as Game;
		b.tally.opens({ pack, skills: new Skills() });
		const { now } = b.autosave(game);
		b.erases(0);
		b.write(fresh, 0);
		pack.add('coin', 5);
		now();
		await b.sync();
		expect([b.when()[0], b.owing(0)]).toEqual([20, []]);
	});
});

describe('a second page of the same character', () => {
	const T = 1e12;
	const full = (when: number, coins: number, more: object = {}) => {
		const pack = new Pack();
		pack.add('coin', coins);
		return { ...save(when), at: { x: 1, z: 2 }, health: 50, kept: pack.kept, skills: {}, allies: [], outside: { drops: [], at: { x: 20, z: 30, yaw: 1 } }, ...more } as unknown as Save;
	};
	const holds = (s: Save | null) => [new Pack(structuredClone(s!.kept)).count('coin'), s!.hunts];
	const quests = (...paid: string[]) => ({ hunts: { taken: [], paid } });
	const later = (ms: number) => vi.setSystemTime(Date.now() + ms);

	/** A page that has the game made, of what is in the slot. */
	async function page(had: Map<string, string>, sync = true) {
		const b = await browser(had);
		if (sync) await b.sync();
		const made = b.read(0)!;
		const pack = new (await import('./pack')).Pack(structuredClone(made.kept));
		const { Skills } = await import('./skill');
		const own = { hunts: made.hunts };
		vi.spyOn(await import('./save'), 'keep').mockImplementation(() => full(Date.now(), pack.count('coin'), { ...own, told: b.tally.told ?? undefined }));
		const game = { awake: true, slot: 0, life: { dead: null }, realm: { in: false }, me: { yaw: 0 }, feet: { grounded: true, x: 5, z: 5 }, pack, skills: new Skills(), dig: {}, smith: {}, trades: [], outside: true } as unknown as Game;
		const again = vi.fn();
		b.kept.again = again;
		const chosen = (from: Pick<Save, 'played' | 'told' | 'when'> = made) => {
			b.use();
			b.tally.opens(game, b.owing(0));
			return b.autosave(game, from);
		};
		/** The zone gives it the seat, and sends off whoever had it. */
		const joins = () => {
			b.use();
			zone.seats = [...zone.seats.filter((p) => p !== b.PAGE), b.PAGE];
			b.joined(0);
		};
		const saves = async () => {
			b.use();
			later(1000);
			const done = b.stores(game);
			await b.sent();
			return done;
		};
		return { ...b, again, chosen, game, joins, own, pack, saves };
	}
	const owner = () => new Map([['psx.owner', 'ann']]);
	const first = async (had: Map<string, string>) => {
		zone.slots.set(0, { revision: 7, save: full(T, 3, quests()), sheet: { have: { coin: 3, 'iron-sword': 1 }, skills: {}, bags: {}, pages: [] }, sheet_ms: 0 });
		const one = await page(had);
		one.chosen();
		one.joins();
		await one.sent();
		one.overtaken([one.PAGE]);
		expect([one.begins(), one.again.mock.calls.length]).toEqual([true, 0]);
		return one;
	};
	const twice = [['in a browser of its own', false], ['in the same browser', true]] as const;

	beforeEach(() => void vi.useFakeTimers({ toFake: ['Date'], now: T + 1000 }));
	afterEach(() => void vi.useRealTimers());

	it.each(twice)('plays on with what the first saved while it was made, %s', async (_, same) => {
		const [mine, its] = [owner(), owner()];
		const one = await first(mine);
		const two = await page(same ? mine : its);
		one.own.hunts = quests('wolves').hunts as never;
		expect(await one.saves()).toBe(true);
		expect(zone.slots.get(0)!.revision).toBe(8);

		two.chosen();
		two.joins();
		expect([two.pends(), two.begins()]).toEqual([true, false]);
		// It did something at once, and heard of the pages before it.
		two.pack.add('coin', 5);
		two.tally.tick(1);
		expect(two.overtaken([one.PAGE, two.PAGE])).toBe(false);
		await vi.waitFor(() => expect(two.again).toHaveBeenCalledTimes(1));
		expect([two.kept.halted, two.kept.ended, two.pends()]).toEqual([null, false, true]);
		expect(await two.saves(), 'nothing more of its older game').toBe(false);
		expect(holds(zone.slots.get(0)!.save)[1]).toEqual(quests('wolves').hunts);

		const on = await page(same ? mine : its, false);
		expect(holds(on.read(0))).toEqual([8, quests('wolves').hunts]);
		on.chosen();
		on.joins();
		await on.sent();
		expect([on.begins(), on.kept.halted, on.again.mock.calls.length]).toEqual([true, null, 0]);
		on.own.hunts = quests('wolves', 'bears').hunts as never;
		expect([await on.saves(), on.kept.halted]).toEqual([true, null]);
		expect(holds(zone.slots.get(0)!.save)).toEqual([8, quests('wolves', 'bears').hunts]);
	});

	it.each(twice)('has the first write no more once it has the seat, %s', async (_, same) => {
		const [mine, its] = [owner(), owner()];
		const one = await first(mine);
		const two = await page(same ? mine : its);
		two.chosen();
		two.joins();
		await two.sent();
		expect([two.begins(), two.again.mock.calls.length], 'nothing was saved meanwhile').toEqual([true, 0]);
		const was = [zone.slots.get(0)!.revision, two.read(0)!.when];
		// It has not heard of that yet.
		await one.saves();
		expect([one.kept.halted, one.kept.ended]).toEqual(['elsewhere', true]);
		later(60_000);
		expect(await one.saves()).toBe(false);
		two.use();
		expect([zone.slots.get(0)!.revision, two.read(0)!.when]).toEqual(was);
		two.overtaken([one.PAGE, two.PAGE]);
		expect([await two.saves(), two.kept.halted, zone.slots.get(0)!.revision]).toEqual([true, null, was[0]! + 1]);
	});

	it('stops at a refused save, or another page the zone tells of, where that truly plays', async () => {
		for (const how of ['refused', 'told'] as const) {
			zone.seats = [];
			const one = await first(owner());
			const two = await page(owner());
			two.chosen();
			two.joins();
			await two.sent();
			await two.saves();
			one.use();
			if (how === 'told') expect(one.overtaken([two.PAGE])).toBe(true);
			else await one.saves();
			expect([one.kept.halted, one.again.mock.calls.length], how).toEqual(['elsewhere', 0]);
		}
	});

	it.each(twice)('stops as well without the seat, if the first saved, %s', async (_, same) => {
		const [mine, its] = [owner(), owner()];
		const one = await first(mine);
		const two = await page(same ? mine : its);
		await one.saves();
		two.use();
		two.chosen();
		await two.saves();
		expect([two.kept.halted, two.again.mock.calls.length, two.pends()]).toEqual(['both', 0, false]);
		expect(zone.slots.get(0)!.revision).toBe(8);
	});

	const HOUR = 3_600_000;
	/** A browser that was at revision 7, and what it saved since that the server never got. */
	const away = (when: number, more: object = {}) => new Map([...owner(), ['psx.seen.ann', JSON.stringify({ 0: { revision: 7, when: T } })], ['psx.save.ann.0', JSON.stringify(full(when, 3, more))]]);
	const other = (when: number, more: object = {}) => zone.slots.set(0, { revision: 8, save: full(when, 3, { ...quests('wolves'), ...more }), sheet: { have: { coin: 3, 'iron-sword': 1 }, skills: {}, bags: {}, pages: [] }, sheet_ms: 0 });
	const puts = () => zone.asked.filter((a) => a.startsWith('PUT'));

	it.each([['before', -HOUR], ['after', HOUR]])('asks where both have something, though the other saved %s it by the clock', async (_, off) => {
		for (const mine of [true, false]) {
			vi.setSystemTime(T + 3 * HOUR);
			[zone.asked, zone.seats] = [[], []];
			other(T + 2 * HOUR + off);
			const had = away(T + 2 * HOUR, quests('bears'));
			const b = await page(had, false);
			b.chosen();
			b.joins();
			await b.sent();
			expect([b.kept.halted, b.begins(), b.again.mock.calls.length, puts()]).toEqual(['both', true, 0, []]);
			expect([holds(b.read(0))[1], await b.saves(), puts()], 'both are as they were').toEqual([quests('bears').hunts, false, []]);
			await b.chooses(mine);
			const on = await page(had, false);
			on.chosen();
			on.joins();
			await on.sent();
			const stands = quests(mine ? 'bears' : 'wolves').hunts;
			expect([on.kept.halted, on.begins(), on.again.mock.calls.length, holds(on.read(0))[1]]).toEqual([null, true, 0, stands]);
			await on.saves();
			expect(holds(zone.slots.get(0)!.save)[1]).toEqual(stands);
		}
	});

	it('asks anew if the other saved again before what this one has could stand', async () => {
		vi.setSystemTime(T + 3 * HOUR);
		other(T + HOUR);
		const had = away(T + 2 * HOUR, quests('bears'));
		const b = await page(had, false);
		b.chosen();
		b.joins();
		await b.sent();
		await b.chooses(true);
		zone.slots.set(0, { ...zone.slots.get(0)!, revision: 9, save: full(T + 3 * HOUR + 7, 3, quests('wolves', 'rats')) });
		const on = await page(had, false);
		on.chosen();
		on.joins();
		await on.sent();
		expect([on.kept.halted, zone.slots.get(0)!.revision]).toEqual(['both', 9]);
	});

	it.each([['before', -HOUR], ['after', HOUR]])('has the choice outlast the title, though the other saved again %s it by the clock', async (_, off) => {
		for (const answered of [true, false]) {
			vi.setSystemTime(T + 3 * HOUR);
			[zone.asked, zone.seats] = [[], []];
			other(T + HOUR);
			const had = away(T + 2 * HOUR, quests('bears'));
			const b = await page(had, false);
			b.chosen();
			b.joins();
			await b.sent();
			if (answered) await b.chooses(true);
			const was = b.read(0)!.when;
			const { sheet } = zone.slots.get(0)!;
			zone.slots.set(0, { revision: 9, save: full(T + 3 * HOUR + off + 7, 3, quests('wolves', 'rats')), sheet: { ...sheet!, have: { coin: 8, 'iron-sword': 1 } }, sheet_ms: 0 });
			const on = await page(had);
			expect([on.read(0)!.when, puts(), zone.slots.get(0)!.revision], 'the title leaves both').toEqual([was, [], 9]);
			on.chosen();
			on.joins();
			await on.sent();
			expect([on.kept.halted, puts()]).toEqual(['both', []]);
			await on.chooses(true);
			const last = await page(had);
			last.chosen();
			last.joins();
			await last.sent();
			expect([last.kept.halted, last.begins(), holds(last.read(0)), holds(zone.slots.get(0)!.save)]).toEqual([null, true, [8, quests('bears').hunts], [8, quests('bears').hunts]]);
			expect(JSON.parse(had.get('psx.seen.ann')!)[0].asked, 'and is done with').toBeUndefined();
		}
	});

	it.each(twice)('knows the save of another page of the same millisecond, %s', async (_, same) => {
		const [mine, its] = [owner(), owner()];
		const one = await first(mine);
		one.own.hunts = quests('wolves').hunts as never;
		expect(await one.saves()).toBe(true);
		const at = one.read(0)!;
		// The other's, made as this one was, and then what it made after that.
		const theirs = (hunts: object) => ({ ...at, ...hunts, told: [77, 1] }) as unknown as Save;
		zone.slots.set(0, { ...zone.slots.get(0)!, revision: 9, save: theirs(quests('rats')) });
		if (same) one.write(theirs(quests('rats')), 0);
		expect(await one.saves()).toBe(!same);
		expect([one.kept.halted, zone.slots.get(0)!.revision, holds(zone.slots.get(0)!.save)[1]]).toEqual(['elsewhere', 9, quests('rats').hunts]);

		const two = await page(its);
		two.chosen({ when: two.read(0)!.when, told: [78, 1] });
		two.joins();
		await vi.waitFor(() => expect(two.again).toHaveBeenCalledTimes(1));
		const on = await page(its, false);
		on.chosen();
		on.joins();
		await on.sent();
		expect([on.begins(), on.again.mock.calls.length, holds(on.read(0))[1]]).toEqual([true, 0, quests('rats').hunts]);
	});

	it.each([['weighs', true], ['refuses', false]])('goes on from a save that was refused, with what it paid and was paid still owed, if the zone then %s that', async (_, yes) => {
		const had = owner();
		const one = await first(had);
		one.pack.add('coin', 97);
		one.tally.tick(1);
		await one.saves();
		one.tally.hears({ page: one.PAGE, ack: 1, refused: [], kept: 1, kept_ms: 1 });
		const two = await page(owner());
		two.chosen();
		two.joins();
		await two.sent();
		const { revision } = zone.slots.get(0)!;
		// It has not heard that its seat is gone, and nor has the zone of what it does.
		one.use();
		one.tally.deed('moved', '', () => one.pack.add('coin', 40), { kind: 'bounty', id: '1:2:3', most: { coin: 40 } });
		one.pack.pay(60);
		one.own.hunts = quests('wolves').hunts as never;
		await one.saves();
		expect([one.kept.halted, zone.slots.get(0)!.revision]).toEqual(['elsewhere', revision]);
		zone.slots.set(0, { ...zone.slots.get(0)!, sheet: { have: { coin: 100, 'iron-sword': 1 }, skills: {}, bags: {}, pages: [[one.PAGE, 1]] }, sheet_ms: 0 });

		one.use();
		await one.sync();
		const on = await page(had, false);
		expect(holds(on.read(0))).toEqual([80, quests('wolves').hunts]);
		on.chosen();
		on.joins();
		await on.sent();
		const owes = on.tally.owes();
		expect(owes.map(({ page, seq, kind, changes }) => [page, seq, kind, changes])).toEqual([[one.PAGE, 2, 'moved', [['coin', 40]]], [one.PAGE, 3, 'used', [['coin', -60]]]]);
		const coin = yes ? 80 : 100;
		on.tally.hears({ page: one.PAGE, ack: 3, refused: yes ? [] : [2, 3], kept: 3, kept_ms: 2, sheet: { have: { coin, 'iron-sword': 1 }, skills: {}, bags: {}, pages: [[one.PAGE, 3]] } });
		expect([on.pack.count('coin'), on.tally.owes()]).toEqual([coin, []]);
		await on.saves();
		expect([holds(zone.slots.get(0)!.save), on.owing(0)]).toEqual([[coin, quests('wolves').hunts], []]);
	});

	it('gives way with a save that was refused to the first one the other page makes, though its clock is behind', async () => {
		const had = owner();
		const one = await first(had);
		const two = await page(owner());
		two.chosen();
		two.joins();
		await two.sent();
		one.own.hunts = quests('wolves').hunts as never;
		later(HOUR);
		await one.saves();
		expect(one.kept.halted).toBe('elsewhere');
		later(-HOUR);
		two.own.hunts = quests('rats').hunts as never;
		expect(await two.saves()).toBe(true);
		one.use();
		await one.sync();
		expect(holds(one.read(0))[1]).toEqual(quests('rats').hunts);
	});

	it('asks again of two saves of the same millisecond that different pages made, once it has asked', async () => {
		const { settle } = await import('./roster');
		const [here, there] = [7, 8].map((by) => ({ ...save(20), told: [by, 1] }) as unknown as Save);
		const was = { revision: 1, when: 10, asked: true };
		expect([settle(here, was, { revision: 2, save: there }), settle(here, was, { revision: 2, save: { ...here } })]).toEqual(['ask', 'take']);
	});

	it('takes the save of a device whose clock is behind, where it has nothing of its own', async () => {
		other(T - HOUR);
		const had = away(T);
		const b = await page(had, false);
		b.chosen();
		b.joins();
		await vi.waitFor(() => expect(b.again).toHaveBeenCalledTimes(1));
		expect([b.kept.halted, holds(b.read(0))[1], puts()]).toEqual([null, quests('wolves').hunts, []]);
	});

	it('goes on from its own later save, if the one there is of the same page', async () => {
		vi.setSystemTime(T + 3 * HOUR);
		other(T + HOUR, { told: [9, 1] });
		const b = await page(away(T + 2 * HOUR, { ...quests('wolves', 'bears'), told: [9, 2] }), false);
		b.chosen();
		b.joins();
		await b.sent();
		expect([b.kept.halted, b.begins(), b.again.mock.calls.length]).toEqual([null, true, 0]);
		expect(holds(zone.slots.get(0)!.save)[1]).toEqual(quests('wolves', 'bears').hunts);
	});

	it('plays on after it was named at the title', async () => {
		const { renamed } = await import('./title');
		await first(owner());
		const b = await page(owner());
		const made = b.read(0)!;
		later(5000);
		const now = renamed(made, 'Zoe', Date.now());
		expect([now.name, now.when, b.madeAt(now)]).toEqual(['Zoe', Date.now(), b.madeAt(made)]);
		b.use();
		b.write(now, 0);
		b.sends(0);
		await b.sent();
		for (const from of [made, { ...made, when: now.when, played: now.played }]) {
			b.chosen(from);
			b.joins();
			await b.sent();
			expect([b.begins(), b.kept.halted, b.again.mock.calls.length]).toEqual([true, null, 0]);
		}
		expect(zone.slots.get(0)!.save!.name).toBe('Zoe');
	});

	it('saves nothing while it waits for its first seat, and all it has while it waits for the next', async () => {
		await first(owner());
		const b = await page(owner());
		const { tick } = b.chosen();
		b.kept.parts = 'joins';
		expect([b.pends(), b.begins(), await b.saves()]).toEqual([true, false, false]);
		b.joins();
		await b.sent();
		b.kept.parts = null;
		expect([b.pends(), b.begins()]).toEqual([false, true]);
		b.kept.parts = 'blink';
		expect(await b.saves(), 'nor before anything was played').toBe(false);
		b.kept.parts = null;
		tick();
		b.kept.parts = 'blink';
		expect([b.pends(), await b.saves(), b.kept.halted]).toEqual([true, true, null]);
	});

	it('stands still only a short while for a server that does not answer, and asks if it then tells of a newer save', async () => {
		const one = await first(owner());
		const two = await page(owner());
		await one.saves();
		two.use();
		vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'], now: Date.now() });
		let answers = () => {};
		vi.stubGlobal('fetch', async (...of: Parameters<typeof fetched>) => {
			await new Promise<void>((go) => (answers = go));
			return fetched(...of);
		});
		const { tick } = two.chosen();
		zone.asked = [];
		two.joins();
		await vi.advanceTimersByTimeAsync(2900);
		expect(two.pends()).toBe(true);
		await vi.advanceTimersByTimeAsync(200);
		expect([two.pends(), two.kept.halted]).toEqual([false, null]);
		tick();
		expect(two.stores(two.game), 'it is kept here meanwhile').toBe(true);
		await vi.advanceTimersByTimeAsync(1000);
		expect(puts()).toEqual([]);
		answers();
		await vi.advanceTimersByTimeAsync(10);
		expect([two.kept.halted, two.again.mock.calls.length, puts(), zone.slots.get(0)!.revision]).toEqual(['both', 0, [], 8]);
	});

	it('asks again where the server did not say what was saved, and writes nothing until then', async () => {
		const one = await first(owner());
		const two = await page(owner());
		await one.saves();
		two.use();
		two.chosen();
		zone.down = true;
		two.joins();
		await two.sent();
		expect([two.pends(), two.kept.halted]).toEqual([false, null]);
		zone.down = false;
		zone.asked = [];
		await two.saves();
		expect([two.kept.halted, two.again.mock.calls.length], 'it has something of its own by then').toEqual(['both', 0]);
		expect(zone.asked.filter((a) => a.startsWith('PUT'))).toEqual([]);
	});

	/** Has other pages save right after the server has said what it has, once for each of `all`. */
	const between = (...all: (() => void)[]) =>
		vi.stubGlobal('fetch', async (...of: Parameters<typeof fetched>) => {
			const reply = await fetched(...of);
			if (!of[1]?.method || of[1].method === 'GET') all.shift()?.();
			return reply;
		});
	/** What the server has at first, whose sheet has five coins more than the save. */
	const behind = () => zone.slots.set(0, { revision: 7, save: full(T, 3, quests()), sheet: { have: { coin: 8, 'iron-sword': 1 }, skills: {}, bags: {}, pages: [] }, sheet_ms: 0 });
	const goesOn = (revision: number, when: number, ...paid: string[]) => () => void zone.slots.set(0, { ...zone.slots.get(0)!, revision, save: full(when, 8, quests(...paid)) });
	const seenOf = (had: Map<string, string>) => JSON.parse(had.get('psx.seen.ann')!)[0];
	/** A browser whose save was put right by the sheet, and whose page was closed before the server had it. */
	const closed = async () => {
		const had = owner();
		behind();
		between(() => (zone.down = true));
		await expect((await browser(had)).sync()).rejects.toThrow();
		zone.down = false;
		vi.stubGlobal('fetch', fetched);
		expect([holds(JSON.parse(had.get('psx.save.ann.0')!)), zone.slots.get(0)!.revision]).toEqual([[8, quests().hunts], 7]);
		later(1000);
		return had;
	};
	const plays = async (had: Map<string, string>, sync = true) => {
		const b = await page(had, sync);
		b.chosen();
		b.joins();
		await b.sent();
		if (b.pends()) await vi.waitFor(() => expect(b.again).toHaveBeenCalledTimes(1));
		return b;
	};

	it.each([['before', 500], ['after', HOUR]])('goes on from what another page saved while the sheet was heard, made %s that, and asks nothing', async (_, off) => {
		behind();
		between(goesOn(8, T + off, 'wolves'));
		const b = await plays(owner());
		expect([b.kept.halted, b.begins(), b.again.mock.calls.length]).toEqual([null, true, 0]);
		for (const s of [b.read(0), zone.slots.get(0)!.save]) expect(holds(s)).toEqual([8, quests('wolves').hunts]);
		expect([puts(), zone.slots.get(0)!.revision]).toEqual([['PUT ./saves/0?revision=7'], 8]);
	});

	it('goes on from what the first page saves after the sheet was heard, and asks nothing', async () => {
		const one = await first(owner());
		behind();
		const had = owner();
		const two = await page(had);
		expect([puts().at(-1), zone.slots.get(0)!.revision]).toEqual(['PUT ./saves/0?revision=7', 8]);
		one.own.hunts = quests('wolves').hunts as never;
		await one.saves();
		expect([one.kept.halted, zone.slots.get(0)!.revision]).toEqual([null, 9]);
		two.use();
		two.chosen();
		two.joins();
		await vi.waitFor(() => expect(two.again).toHaveBeenCalledTimes(1));
		expect([two.kept.halted, holds(two.read(0))[1]]).toEqual([null, quests('wolves').hunts]);
	});

	it('asks where the player did something here, though the sheet put that right as well', async () => {
		behind();
		between(goesOn(8, T + 2 * HOUR, 'wolves'));
		const b = await plays(away(T + 500, quests('bears')));
		expect([b.kept.halted, b.again.mock.calls.length, holds(b.read(0)), holds(zone.slots.get(0)!.save)]).toEqual(['both', 0, [8, quests('bears').hunts], [8, quests('wolves').hunts]]);
	});

	it('asks where the save here has what the one on the server had not, though both are of the same time', async () => {
		behind();
		between(goesOn(8, T + 2 * HOUR, 'wolves'));
		const b = await plays(away(T, quests('bears')));
		expect([b.kept.halted, holds(b.read(0)), holds(zone.slots.get(0)!.save)]).toEqual(['both', [8, quests('bears').hunts], [8, quests('wolves').hunts]]);
	});

	it('has what the player did here stand, where that is at the server first', async () => {
		const one = await first(owner());
		behind();
		const b = await plays(away(T + 500, quests('bears')));
		expect([b.kept.halted, b.begins(), b.again.mock.calls.length, holds(zone.slots.get(0)!.save)]).toEqual([null, true, 0, [8, quests('bears').hunts]]);
		await one.saves();
		expect([one.kept.halted, holds(zone.slots.get(0)!.save)[1]]).toEqual(['elsewhere', quests('bears').hunts]);
	});

	it('goes round again for each page that saves meanwhile, but not for ever', async () => {
		behind();
		between(goesOn(8, T + 1, 'wolves'), goesOn(9, T + 2, 'wolves', 'rats'));
		const b = await plays(owner());
		expect([b.kept.halted, b.again.mock.calls.length, holds(b.read(0))[1]]).toEqual([null, 0, quests('wolves', 'rats').hunts]);

		[zone.asked, zone.seats] = [[], []];
		behind();
		let n = 7;
		const more = () => {
			n++;
			goesOn(n, T + n, `wolf ${n}`)();
			zone.slots.get(0)!.sheet = { ...zone.slots.get(0)!.sheet!, have: { coin: n + 2, 'iron-sword': 1 } };
		};
		between(...Array.from({ length: 9 }, () => more));
		const c = await page(owner());
		const stands = quests(`wolf ${n}`).hunts;
		expect([puts().length, holds(zone.slots.get(0)!.save)[1]], 'nothing goes over what they saved').toEqual([3, stands]);
		vi.stubGlobal('fetch', fetched);
		c.chosen();
		c.joins();
		await vi.waitFor(() => expect(c.again).toHaveBeenCalledTimes(1));
		expect([c.kept.halted, holds(c.read(0))[1], holds(zone.slots.get(0)!.save)[1]]).toEqual([null, stands, stands]);
	});

	it.each([['something of the player\'s', true], ['nothing of the player\'s', false]])('leaves the later save of another page on the server while the sheet is fresh, with %s here', async (_, mine) => {
		const had = mine ? away(T + 500, quests('bears')) : await closed();
		behind();
		Object.assign(zone.slots.get(0)!, { fresh: true });
		between(goesOn(8, T + 2 * HOUR, 'wolves'));
		const b = await page(had);
		for (const s of [b.read(0), zone.slots.get(0)!.save]) expect(holds(s)).toEqual([8, quests('wolves').hunts]);
		expect(zone.slots.get(0)!.revision).toBe(8);
	});

	it('sends what the sheet put right the next time, if the browser was closed before', async () => {
		const had = await closed();
		zone.asked = [];
		const b = await plays(had);
		expect([b.kept.halted, b.again.mock.calls.length, puts(), holds(zone.slots.get(0)!.save)]).toEqual([null, 0, ['PUT ./saves/0?revision=7'], [8, quests().hunts]]);
		expect(seenOf(had).mended, 'the server has it').toBeUndefined();
	});

	it.each([['at the title', true], ['in the game', false]])('takes what was saved elsewhere since the browser was closed, %s, and asks nothing', async (_, sync) => {
		const had = await closed();
		goesOn(8, T + 500, 'wolves')();
		const b = await plays(had, sync);
		expect([b.kept.halted, b.again.mock.calls.length, holds(b.read(0))[1], zone.slots.get(0)!.revision]).toEqual([null, sync ? 0 : 1, quests('wolves').hunts, 8]);
	});

	it('takes a save for played where the browser was closed before it was noted that it was only put right', async () => {
		const had = await closed();
		const { mended, ...was } = seenOf(had);
		expect(mended).toBe(JSON.parse(had.get('psx.save.ann.0')!).when);
		had.set('psx.seen.ann', JSON.stringify({ 0: was }));
		goesOn(8, T + 2 * HOUR, 'wolves')();
		expect((await plays(had, false)).kept.halted).toBe('both');
	});

	it('puts a save right before it is noted that it was', async () => {
		behind();
		const had = owner();
		const b = await browser(had);
		const order: string[] = [];
		const { setItem } = localStorage;
		localStorage.setItem = (k: string, v: string) => {
			if (k === 'psx.save.ann.0' && holds(JSON.parse(v))[0] === 8) order.push('save');
			if (k === 'psx.seen.ann' && JSON.parse(v)[0]?.mended) order.push('note');
			setItem(k, v);
		};
		await b.sync();
		expect(order).toEqual(['save', 'note']);
	});

	it.each(['played', 'named'] as const)('asks where the character was %s after the sheet put the save right', async (how) => {
		const { renamed } = await import('./title');
		const had = await closed();
		const { played: _, ...made } = JSON.parse(had.get('psx.save.ann.0')!) as Save;
		const now = how === 'named' ? renamed(made as Save, 'Zoe', Date.now()) : { ...made, ...quests('bears'), when: Date.now() };
		had.set('psx.save.ann.0', JSON.stringify(now));
		goesOn(8, T + 2 * HOUR, 'wolves')();
		const b = await plays(had, false);
		expect([b.kept.halted, b.again.mock.calls.length, b.read(0)!.when, holds(zone.slots.get(0)!.save)[1]]).toEqual(['both', 0, now.when, quests('wolves').hunts]);
	});

	it('asks of what another page of the browser saved in the very millisecond the sheet put the save right', async () => {
		const had = await closed();
		const { played: _, ...made } = JSON.parse(had.get('psx.save.ann.0')!) as Save;
		had.set('psx.save.ann.0', JSON.stringify({ ...made, ...quests('bears') }));
		expect(seenOf(had).mended).toBe(made.when);
		goesOn(8, T + 2 * HOUR, 'wolves')();
		const b = await plays(had, false);
		expect([b.kept.halted, holds(b.read(0))[1]]).toEqual(['both', quests('bears').hunts]);
	});

	it('takes nothing another page of the browser saved for put right, while the server has yet to get it', async () => {
		const had = owner();
		const one = await first(had);
		zone.down = true;
		one.own.hunts = quests('bears').hunts as never;
		expect(await one.saves()).toBe(true);
		zone.down = false;
		behind();
		between(goesOn(8, T + 2 * HOUR, 'wolves'));
		const two = await plays(had);
		expect([two.kept.halted, holds(two.read(0)), holds(zone.slots.get(0)!.save)[1]]).toEqual(['both', [8, quests('bears').hunts], quests('wolves').hunts]);
	});

	it('asks of a save that was refused and that the sheet then put right', async () => {
		const had = owner();
		const one = await first(had);
		const two = await page(owner());
		two.chosen();
		two.joins();
		await two.sent();
		one.own.hunts = quests('bears').hunts as never;
		await one.saves();
		expect(one.kept.halted).toBe('elsewhere');
		later(1000);
		behind();
		between(goesOn(8, T + 2 * HOUR, 'wolves'));
		expect((await plays(had)).kept.halted).toBe('both');
	});

	it('has what the player chose stand as played until the server has it', async () => {
		vi.setSystemTime(T + 3 * HOUR);
		other(T + HOUR);
		const had = away(T + 2 * HOUR, quests('bears'));
		await (await plays(had, false)).chooses(true);
		zone.slots.get(0)!.sheet!.have.coin = 9;
		between(goesOn(9, T + 4 * HOUR, 'wolves', 'rats'));
		const b = await page(had);
		expect([seenOf(had).asked, seenOf(had).mended, holds(b.read(0))]).toEqual([true, undefined, [9, quests('bears').hunts]]);
		b.chosen();
		b.joins();
		await b.sent();
		expect([b.kept.halted, holds(zone.slots.get(0)!.save)[1]]).toEqual(['both', quests('wolves', 'rats').hunts]);
		await b.chooses(true);
		vi.stubGlobal('fetch', fetched);
		const on = await plays(had);
		expect([on.kept.halted, holds(zone.slots.get(0)!.save)[1], seenOf(had).asked]).toEqual([null, quests('bears').hunts, undefined]);
	});

	it('has a save that was only put right give way, unless the player was asked of it', async () => {
		const { settle } = await import('./roster');
		const [here, there] = [{ ...save(40), played: 10 }, { revision: 2, save: save(30) }];
		const was = { revision: 1, when: 10, mended: 40 };
		expect([settle(here, was, there), settle(here, { ...was, asked: true }, there), settle(here, was, { ...there, revision: 1 }), settle(save(41), was, there)]).toEqual(['take', 'ask', 'send', 'send']);
	});

	it('owes the zone what it did, each deed once, when a save that was put right gives way', async () => {
		const deed: Deed = { page: 7, seq: 1, kind: 'found', by: '', changes: [['coin', 5]], learnt: [] };
		const had = new Map([...owner(), ['psx.owes.ann.0', JSON.stringify([[7, [deed]]])]]);
		behind();
		between(goesOn(8, T + 1, 'wolves'));
		const b = await plays(had);
		expect([b.kept.halted, holds(b.read(0)), holds(zone.slots.get(0)!.save)]).toEqual([null, [13, quests('wolves').hunts], [13, quests('wolves').hunts]]);
		expect([b.owing(0), b.tally.owes().map(({ page, seq }) => [page, seq])]).toEqual([[deed], [[7, 1]]]);
		b.tally.hears({ page: 7, ack: 1, refused: [], kept: 1, kept_ms: 2, sheet: { have: { coin: 13, 'iron-sword': 1 }, skills: {}, bags: {}, pages: [[7, 1]] } });
		await b.saves();
		expect([b.owing(0), holds(zone.slots.get(0)!.save)[0]]).toEqual([[], 13]);
	});

	it('leaves a character erased that was erased elsewhere, or here, after the sheet put its save right', async () => {
		const b = await browser(await closed());
		zone.slots.set(0, { revision: 8, save: null });
		await b.sync();
		expect([b.when()[0], there()[0]]).toEqual([null, null]);

		const c = await browser(await closed());
		c.erases(0);
		c.write(full(Date.now(), 1), 0);
		await c.sent();
		await c.sync();
		expect([holds(c.read(0))[0], holds(zone.slots.get(0)!.save)[0], zone.slots.get(0)!.revision]).toEqual([1, 1, 9]);
	});

	it('takes nothing of a guest whose character the account is given for put right', async () => {
		const had = new Map([['psx.save', JSON.stringify(full(T + 500, 3, quests('bears')))]]);
		const b = await browser(had);
		b.belongs('ann');
		between(() => {
			behind();
			goesOn(1, T + 2 * HOUR, 'wolves')();
		});
		await b.sync();
		expect([seenOf(had).mended, seenOf(had).adopts, holds(b.read(0))[1]]).toEqual([undefined, true, quests('bears').hunts]);
		expect((await plays(had, false)).kept.halted).toBe('both');
	});
});
