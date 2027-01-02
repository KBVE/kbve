import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Game } from './game';
import { Pack } from './pack';
import type { Save } from './save';
import type { Deed } from './tally';
import { Held } from './zone.fixture';

vi.mock('./account', () => ({ token: async () => 'x.y.z', holder: () => localStorage.getItem('psx.owner'), known: null }));

const T = 1e12;
const AT = 'psx.owes.ann.0';

/** What the pages of one browser share: it may have no room for more than it has, or refuse to be asked. */
class Shelf {
	readonly all = new Map([['psx.owner', 'ann'], ['psx.known.ann', JSON.stringify({ 0: { pages: null, fresh: false } })]]);
	most = Infinity;
	refuses = false;
	use() {
		const { all } = this;
		const storage = {
			getItem: (k: string) => all.get(k) ?? null,
			setItem: (k: string, v: string) => {
				if (v.length > Math.max(this.most, all.get(k)?.length ?? 0)) throw new DOMException('there is no room', 'QuotaExceededError');
				all.set(k, v);
			},
			removeItem: (k: string) => void all.delete(k),
		};
		vi.stubGlobal('localStorage', undefined);
		Object.defineProperty(globalThis, 'localStorage', {
			configurable: true,
			get: () => {
				if (this.refuses) throw new DOMException('no', 'SecurityError');
				return storage;
			},
		});
	}
	kept(at = AT): Deed[] {
		return (JSON.parse(this.all.get(at) ?? '[]') as [number, Deed[]][]).flatMap(([, deeds]) => deeds);
	}
	/** What is owed there, as page and number. */
	owes(at = AT): [number, number][] {
		return this.kept(at).map(({ page, seq }) => [page, seq]);
	}
}

/** The server, whose zone has weighed these of each deed. */
class World {
	revision = 1;
	readonly held = new Held({ coin: 50 });
	readonly weighed: [page: number, seq: number, refused: boolean][] = [];
	save!: Save;

	readonly fetch = async (_: string, { method = 'GET', body }: { method?: string; body?: string } = {}): Promise<Response> => {
		if (method === 'PUT') [this.save, this.revision] = [JSON.parse(body!), this.revision + 1];
		return new Response(JSON.stringify(method === 'GET' ? { saves: [{ slot: 0, revision: this.revision, save: this.save, sheet: this.held.sheet, sheet_ms: 0 }] } : { revision: this.revision }));
	};

	weighs(deed: Deed): boolean {
		const { page, seq } = deed;
		const known = seq <= (this.held.acks.get(page) ?? 0);
		const refused = this.held.weighs(deed) !== null;
		if (!known) this.weighed.push([page, seq, refused]);
		return refused;
	}
}

/** A page of a browser, with its game made of what is there, as main.ts does it. */
async function page(shelf: Shelf, world: World, { slot = 0, line = true } = {}) {
	shelf.use();
	vi.stubGlobal('fetch', world.fetch);
	vi.resetModules();
	const [roster, saves, { tally, PAGE }, { Pack }, { Skills }] = [await import('./roster'), await import('./save'), await import('./tally'), await import('./pack'), await import('./skill')];
	const pack = new Pack(structuredClone((saves.read(slot) ?? world.save).kept));
	vi.spyOn(saves, 'keep').mockImplementation(() => ({ ...world.save, when: Date.now(), kept: structuredClone(pack.kept), told: tally.told ?? undefined }));
	const game = { awake: true, slot, life: { dead: null }, realm: { in: false }, me: { yaw: 0 }, feet: { grounded: true, x: 5, z: 5 }, pack, skills: new Skills(), dig: {}, smith: {}, trades: [], outside: true } as unknown as Game;
	tally.opens(game, roster.owing(slot));
	const saving = roster.autosave(game);
	// Without a line what is found is all one deed.
	if (line) tally.tells = () => {};
	const again = vi.fn();
	roster.kept.again = again;
	const on = {
		...roster,
		again,
		PAGE,
		pack,
		tally,
		stores: () => (shelf.use(), roster.stores(game)),
		/** Looks what is owed, as each second does. */
		notes: () => {
			shelf.use();
			vi.setSystemTime(Date.now() + 1000);
			saving.tick();
		},
		/** Comes by that many coins, or loses them. */
		does: (coins: number) => {
			if (coins < 0) pack.pay(-coins);
			else pack.add('coin', coins);
			tally.hurries();
			on.notes();
		},
		/** Has the zone weigh all that is owed; `writes` is whether that is on its disk. */
		tells: (writes = true) => {
			const owes = tally.owes();
			const refused = owes.filter((deed) => world.weighs(deed));
			for (const of of new Set(owes.map((d) => d.page))) {
				const ack = world.held.acks.get(of)!;
				tally.hears({ page: of, ack, refused: refused.filter((d) => d.page === of).map((d) => d.seq), kept: writes ? ack : 0, kept_ms: 1 });
			}
		},
	};
	return on;
}
async function begun() {
	const world = new World();
	const pack = new Pack();
	pack.add('coin', 50);
	world.save = { version: 1, seed: 1, when: T, at: { x: 1, z: 2 }, health: 50, energy: 40, mana: 30, kept: pack.kept, skills: {}, allies: [], drops: [], outside: { drops: [], at: { x: 20, z: 30, yaw: 1 } } } as unknown as Save;
	return { shelf: new Shelf(), world };
}
/** A deed of a page that found so many coins, or used more than there are. */
const deed = (page: number, seq: number, by = 5): Deed => ({ page, seq, kind: by > 0 ? 'found' : 'used', by: '', changes: [['coin', by]], learnt: [] });

beforeEach(() => void vi.useFakeTimers({ toFake: ['Date'], now: T }));
afterEach(() => {
	vi.useRealTimers();
	Reflect.deleteProperty(globalThis, 'localStorage');
});

describe('what the pages of one browser owe', () => {
	it('is all there for the next one, whatever each did since another was loaded', async () => {
		const { shelf, world } = await begun();
		const one = await page(shelf, world);
		one.does(1);
		const two = await page(shelf, world);
		one.does(2);
		two.tells();
		two.notes();
		expect(shelf.owes()).toEqual([[one.PAGE, 2]]);
		const three = await page(shelf, world);
		three.tells();
		three.notes();
		expect(world.weighed).toEqual([[one.PAGE, 1, false], [one.PAGE, 2, false]]);
		expect([world.held.have.coin, shelf.all.has(AT)]).toEqual([53, false]);
	});

	it('is told in turn by three that came one after the other', async () => {
		const { shelf, world } = await begun();
		const one = await page(shelf, world);
		one.does(1);
		const two = await page(shelf, world);
		two.does(10);
		one.does(2);
		const three = await page(shelf, world);
		two.does(20);
		one.does(4);
		three.does(100);
		expect(shelf.owes().sort()).toEqual([[one.PAGE, 1], [one.PAGE, 2], [one.PAGE, 3], [two.PAGE, 1], [two.PAGE, 2], [three.PAGE, 1]].sort());
		three.tells();
		three.notes();
		two.does(40);
		expect(shelf.owes().sort(), 'none that the third heard of').toEqual([[one.PAGE, 3], [two.PAGE, 2], [two.PAGE, 3]].sort());
		const four = await page(shelf, world);
		four.tells();
		four.notes();
		expect([world.held.have.coin, world.weighed.length, shelf.all.has(AT)]).toEqual([227, 7, false]);
	});

	it.each([['is on the disk', 5], ['was refused', -500]])('goes for good once it %s, whichever page hears that', async (_, by) => {
		const { shelf, world } = await begun();
		shelf.all.set(AT, JSON.stringify([[7, [deed(7, 1, by)]]]));
		const [one, two] = [await page(shelf, world), await page(shelf, world)];
		one.does(1);
		one.tells(by < 0);
		one.notes();
		if (by > 0) {
			expect(shelf.owes(), 'it is only heard yet').toEqual([[7, 1], [one.PAGE, 1]]);
			one.tells();
			one.notes();
		}
		expect(shelf.all.has(AT)).toBe(false);
		// This one has it as owed still.
		two.does(2);
		expect(two.tally.owes()).toHaveLength(2);
		expect(shelf.owes()).toEqual([[two.PAGE, 1]]);
		const three = await page(shelf, world);
		three.tells();
		three.notes();
		// And what another page did is not put back by itself.
		two.does(4);
		expect(shelf.owes()).toEqual([[two.PAGE, 2]]);
		const four = await page(shelf, world);
		four.tells();
		four.notes();
		expect(shelf.all.has(AT)).toBe(false);
		expect(world.weighed).toEqual([[7, 1, by < 0], [one.PAGE, 1, false], [two.PAGE, 1, false], [two.PAGE, 2, false]]);
		expect(world.held.have.coin).toBe(57 + Math.max(0, by));
	});

	it('is there for a page that is closed and opened again', async () => {
		const { shelf, world } = await begun();
		const one = await page(shelf, world);
		one.does(1);
		const two = await page(shelf, world);
		one.does(2);
		two.does(10);
		const again = await page(shelf, world);
		again.does(20);
		expect(shelf.owes()).toEqual([[one.PAGE, 1], [one.PAGE, 2], [two.PAGE, 1], [again.PAGE, 1]]);
		again.tells();
		again.notes();
		expect([world.held.have.coin, world.weighed.length, shelf.all.has(AT)]).toEqual([83, 4, false]);
	});

	it('is there as it was last added to', async () => {
		const { shelf, world } = await begun();
		const one = await page(shelf, world, { line: false });
		one.does(1);
		const two = await page(shelf, world);
		one.does(2);
		two.does(10);
		expect(shelf.owes()).toEqual([[one.PAGE, 1], [two.PAGE, 1]]);
		const three = await page(shelf, world);
		three.tells();
		expect(world.held.have.coin).toBe(63);
	});

	it('is what was done last, where that has the number of what was undone', async () => {
		const { shelf, world } = await begun();
		const one = await page(shelf, world, { line: false });
		one.tally.deed('laid', '', () => one.pack.pay(5));
		one.notes();
		expect(shelf.owes()).toEqual([[one.PAGE, 1]]);
		one.does(5);
		expect(shelf.all.has(AT)).toBe(false);
		one.does(3);
		expect(shelf.owes()).toEqual([[one.PAGE, 1]]);
	});

	it('is nothing to another slot or another account', async () => {
		const { shelf, world } = await begun();
		const theirs = JSON.stringify([[7, [deed(7, 1)]]]);
		for (const at of ['psx.owes.ann.1', 'psx.owes.bob.0']) shelf.all.set(at, theirs);
		const one = await page(shelf, world);
		one.does(1);
		const two = await page(shelf, world);
		const other = await page(shelf, world, { slot: 1 });
		one.does(2);
		two.tells();
		two.notes();
		expect([shelf.owes(), shelf.all.get('psx.owes.ann.1'), shelf.all.get('psx.owes.bob.0')]).toEqual([[[one.PAGE, 2]], theirs, theirs]);
		other.does(3);
		expect([shelf.owes(), shelf.owes('psx.owes.ann.1')]).toEqual([[[one.PAGE, 2]], [[7, 1], [other.PAGE, 1]]]);
		shelf.all.set('psx.owner', 'bob');
		const bob = await page(shelf, world);
		bob.does(3);
		expect([shelf.owes(), shelf.owes('psx.owes.bob.0')]).toEqual([[[one.PAGE, 2]], [[7, 1], [bob.PAGE, 1]]]);
	});

	it('is no more than was done, and all gone once it is told, however many pages there were', async () => {
		const { shelf, world } = await begun();
		const all = [];
		for (let i = 0; i < 8; i++) {
			all.push(await page(shelf, world));
			for (const one of all) one.does(1);
		}
		expect([shelf.owes().length, new Set(shelf.owes().map(String)).size]).toEqual([36, 36]);
		const last = await page(shelf, world);
		last.tells();
		last.notes();
		expect([world.held.have.coin, world.weighed.length, shelf.all.has(AT)]).toEqual([86, 36, false]);
	});

	it('has a mark on what this page did, and on no deed that came without one', async () => {
		const { shelf, world } = await begun();
		shelf.all.set(AT, JSON.stringify([[7, [deed(7, 1)]]]));
		const marks = () => shelf.kept().map(({ page, seq, brief }) => [page, seq, brief]);
		const one = await page(shelf, world);
		one.does(1);
		expect(marks()).toEqual([[7, 1, undefined], [one.PAGE, 1, true]]);
		expect(one.tally.owes().map(({ brief }) => brief), 'it is in the browser alone').toEqual([undefined, undefined]);
		const two = await page(shelf, world);
		two.does(2);
		expect(marks()).toEqual([[7, 1, undefined], [one.PAGE, 1, true], [two.PAGE, 1, true]]);
		two.tells();
		two.notes();
		expect([world.weighed.map(([, , refused]) => refused), world.held.have.coin, shelf.all.has(AT)]).toEqual([[false, false, false], 58, false]);
	});

	it('is written back as it was by a page that came after, with a mark or without', async () => {
		const { shelf, world } = await begun();
		const theirs: Deed[] = [{ ...deed(7, 1), brief: true }, { ...deed(7, 2), brief: true }, deed(8, 1)];
		shelf.all.set(AT, JSON.stringify([[7, theirs.slice(0, 2)], [8, theirs.slice(2)]]));
		const one = await page(shelf, world);
		one.does(1);
		one.does(2);
		expect(shelf.kept().filter((d) => d.page !== one.PAGE)).toEqual(theirs);
		one.tells();
		one.notes();
		expect([world.weighed.map(([, , refused]) => refused), world.held.have.coin, shelf.all.has(AT)]).toEqual([Array(5).fill(false), 68, false]);
	});

	it('stays as it is where there is no room for more, and is all put down once there is', async () => {
		const { shelf, world } = await begun();
		const one = await page(shelf, world);
		one.does(1);
		const two = await page(shelf, world);
		one.does(2);
		shelf.most = 0;
		two.does(10);
		two.does(20);
		expect(shelf.owes()).toEqual([[one.PAGE, 1], [one.PAGE, 2]]);
		two.tells(false);
		expect(two.tally.owes()).toHaveLength(3);
		shelf.most = Infinity;
		two.does(40);
		expect(shelf.owes()).toEqual([[one.PAGE, 1], [one.PAGE, 2], [two.PAGE, 1], [two.PAGE, 2], [two.PAGE, 3]]);
		shelf.most = 0;
		two.tells();
		two.notes();
		expect(shelf.owes(), 'less has room').toEqual([[one.PAGE, 2]]);
	});

	it.each(['unasked', 'mine', 'theirs'])('is all there however the page goes on from another save: %s', async (how) => {
		const { shelf, world } = await begun();
		const one = await page(shelf, world);
		one.does(1);
		const two = await page(shelf, world);
		one.does(2);
		expect(one.stores()).toBe(true);
		if (how !== 'unasked') two.does(10);
		two.joined(0);
		await vi.waitFor(() => expect([two.again.mock.calls.length, two.kept.halted]).toEqual(how === 'unasked' ? [1, null] : [0, 'both']));
		if (how !== 'unasked') await two.chooses(how === 'mine');
		expect(shelf.owes()).toEqual([[one.PAGE, 1], [one.PAGE, 2], ...(how === 'unasked' ? [] : [[two.PAGE, 1]])]);
		const three = await page(shelf, world);
		three.tells();
		three.notes();
		expect([world.held.have.coin, shelf.all.has(AT)]).toEqual([how === 'unasked' ? 53 : 63, false]);
	});

	it('is put down again where it is gone before the zone has a sheet', async () => {
		const { shelf, world } = await begun();
		shelf.all.delete('psx.known.ann');
		const one = await page(shelf, world);
		one.does(1);
		one.does(2);
		shelf.all.delete(AT);
		one.does(4);
		expect(shelf.owes()).toEqual([[one.PAGE, 1], [one.PAGE, 2], [one.PAGE, 3]]);
	});

	it('is told all the same in a browser that keeps nothing', async () => {
		const { shelf, world } = await begun();
		const one = await page(shelf, world);
		shelf.refuses = true;
		expect(() => one.does(1)).not.toThrow();
		one.does(2);
		expect(shelf.all.has(AT)).toBe(false);
		shelf.refuses = false;
		one.does(4);
		expect(shelf.owes()).toEqual([[one.PAGE, 1], [one.PAGE, 2], [one.PAGE, 3]]);
		one.tells();
		one.notes();
		expect([world.held.have.coin, shelf.all.has(AT)]).toEqual([57, false]);
	});

	it('is kept of two that write right after one another', async () => {
		const { shelf, world } = await begun();
		const [one, two] = [await page(shelf, world), await page(shelf, world)];
		for (let i = 1; i <= 3; i++) {
			one.does(i);
			two.does(10 * i);
		}
		expect(shelf.owes().sort()).toEqual([one, two].flatMap(({ PAGE }) => [[PAGE, 1], [PAGE, 2], [PAGE, 3]]).sort());
		const three = await page(shelf, world);
		three.tells();
		three.notes();
		expect([world.held.have.coin, world.weighed.length, shelf.all.has(AT)]).toEqual([116, 6, false]);
	});
});
