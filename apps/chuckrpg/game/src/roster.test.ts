import { beforeEach, describe, expect, it, vi } from 'vitest';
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
const zone = { slots: new Map<number, { revision: number; save: Save | null; sheet?: Sheet; sheet_ms?: number }>(), down: false, asked: [] as string[], did: null as ((method: string) => void) | null };
const reply = (status: number, of: unknown) => new Response(JSON.stringify(of), { status });
async function fetched(url: string, { method = 'GET', body }: { method?: string; body?: string } = {}): Promise<Response> {
	if (zone.down) throw new TypeError('no answer');
	zone.asked.push(`${method} ${url.replace(/&page=[1-9]\d*/, '')}`);
	if (method === 'GET') return reply(200, { saves: [...zone.slots].map(([slot, of]) => ({ slot, ...of })) });
	const [, slot, seen] = /saves\/(\d)\?revision=(\d+)&page=[1-9]/.exec(url)!.map(Number);
	const { revision, ...of } = zone.slots.get(slot) ?? none;
	if (seen !== revision) return reply(409, { revision });
	zone.slots.set(slot, { ...(method === 'PUT' && of), revision: revision + 1, save: body ? JSON.parse(body) : null });
	zone.did?.(method);
	return reply(200, { revision: revision + 1 });
}

/** A browser of its own, with its own storage. */
async function browser(had: Record<string, string> = {}) {
	const all = new Map(Object.entries(had));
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
	[zone.down, zone.asked, zone.did, who.is] = [false, [], null, null];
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
