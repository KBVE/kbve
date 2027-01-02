import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Game } from './game';
import { Pack } from './pack';
import type { Save } from './save';
import type { Deed } from './tally';
import { Held } from './zone.fixture';
import type { Zone } from './online/zone';
import type { Some } from './pack';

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
		const marks = () => shelf.kept().map(({ page, seq, filed }) => [page, seq, filed]);
		const one = await page(shelf, world);
		one.does(1);
		expect(marks()).toEqual([[7, 1, undefined], [one.PAGE, 1, undefined]]);
		one.tally.filed = 1;
		one.notes();
		expect(marks()).toEqual([[7, 1, undefined], [one.PAGE, 1, 1]]);
		expect(one.tally.owes().map(({ filed }) => filed), 'it is in the browser alone').toEqual([undefined, undefined]);
		const two = await page(shelf, world);
		two.tally.filed = 1;
		two.does(2);
		expect(marks()).toEqual([[7, 1, undefined], [one.PAGE, 1, 1], [two.PAGE, 1, 1]]);
		two.tells();
		two.notes();
		expect([world.weighed.map(([, , refused]) => refused), world.held.have.coin, shelf.all.has(AT)]).toEqual([[false, false, false], 58, false]);
	});

	it('is written back as it was by a page that came after, with a mark or without', async () => {
		const { shelf, world } = await begun();
		const theirs: Deed[] = [{ ...deed(7, 1), filed: 1 }, { ...deed(7, 2), filed: 1 }, deed(8, 1)];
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

const MOST = 64;
const FIT = { health: 50, energy: 40, mana: 30 };

class Zoned extends World {
	disk = new Map<number, number>();
	ms = 1;

	joins(page: number): void {
		const { acks } = this.held;
		const ack = acks.get(page) ?? 0;
		acks.delete(page);
		acks.set(page, ack);
		this.forgets();
	}
	private forgets(): void {
		const { acks } = this.held;
		while (acks.size > MOST) acks.delete([...acks.keys()][0]);
	}
	writes(): void {
		[this.disk, this.ms] = [new Map(this.held.acks), this.ms + 1];
	}
	others(n: number): void {
		for (let i = 0; i < n; i++) this.joins(1000 + i);
		this.writes();
	}
	tells(page: number, deed: Deed): void {
		const { acks } = this.held;
		const known = acks.has(deed.page);
		this.weighs(deed);
		if (!known) {
			const last = acks.get(page)!;
			acks.delete(page);
			acks.set(page, last);
			this.forgets();
		}
	}
	own(page: number, whole: boolean): string {
		const some = (all: readonly Some[]) => all.map(({ ref, count, wear = 0, print = '', sigil = '' }) => [ref, count, wear, print, sigil].join(':')).join(';');
		const counts = (all: Record<string, number>) => Object.entries(all).filter(([, n]) => n).map((one) => one.join(':')).join();
		const { have, bags, piles } = this.held;
		const sheet = [counts(have), '', '', Object.entries(bags).map(([name, of]) => `${name}=${counts(of)}`).join(';'), '', '', [...piles].map(([name, items]) => `${name}>${some(items)}`).join('|')];
		return [page, this.held.acks.get(page) ?? 0, '', this.disk.get(page) ?? 0, this.ms, ...(whole ? sheet : [])].join('\t');
	}
	first(page: number): string[] {
		return [...[...this.held.acks.keys()].filter((of) => of !== page), page].map((of) => this.own(of, of === page));
	}
}

async function lined(shelf: Shelf, world: Zoned) {
	const on = await page(shelf, world, { line: false });
	const { Teller, PAGES } = await import('./online/teller');
	const { DEEDS } = await import('./tally');
	const [lines, sent]: [string[], Deed[]] = [[], []];
	const all = new Map<string, Deed>();
	const zone = {
		deed: (...[of, seq, kind]: Parameters<Zone['deed']>) => {
			const deed = all.get(`${of || on.PAGE}.${seq}`)!;
			expect(DEEDS[deed.kind]).toBe(kind);
			sent.push(deed);
			return new Uint8Array(1);
		},
		vitals: () => new Uint8Array(1),
		owns: () => lines.splice(0),
	};
	const teller = new Teller(zone, () => {}, on.tally, on.overtaken);
	const at = {
		...on,
		PAGES,
		sent,
		get coins() {
			return on.pack.count('coin');
		},
		joins: () => {
			for (const d of on.tally.owes()) all.set(`${d.page}.${d.seq}`, d);
			world.joins(on.PAGE);
			teller.begins();
		},
		hears: (...all: string[]) => {
			lines.push(...all);
			return teller.hears();
		},
		first: () => at.hears(...world.first(on.PAGE)),
		ends: () => teller.ends(),
		goes: (there = true) => {
			for (const d of on.tally.owes()) all.set(`${d.page}.${d.seq}`, d);
			for (let i = 0; i < 5; i++) teller.tick(1, FIT);
			const went = sent.splice(0);
			if (there) for (const deed of went) world.tells(on.PAGE, structuredClone(deed));
			return went.map(({ page, seq }) => [page, seq]);
		},
		answers: () => at.hears(world.own(on.PAGE, false)),
		finds: (n: number) => {
			on.pack.add('coin', n);
			on.tally.hurries();
		},
	};
	return at;
}
async function lines() {
	const { shelf, world } = await begun();
	const zone = new Zoned();
	zone.save = world.save;
	const first = await lined(new Shelf(), zone);
	first.joins();
	first.first();
	zone.save.kept = structuredClone(first.pack.kept);
	zone.held.acks.clear();
	return { shelf, zone };
}
async function gone(shelf: Shelf, zone: Zoned, { counted = true, known = true } = {}) {
	const one = await lined(shelf, zone);
	one.joins();
	one.first();
	for (let i = 0; i < 2 && known; i++) {
		zone.writes();
		one.answers();
	}
	one.finds(5);
	expect(one.goes(counted)).toEqual([[one.PAGE, 1]]);
	zone.writes();
	one.notes();
	return one;
}
const NEWS = /no longer knew/;

describe('what a page owes that the zone has forgotten', () => {
	it.each([[61, true], [61, false], [62, true], [62, false]])('is told and counted once after %i others, whether it was before: %s', async (n, counted) => {
		const { shelf, zone } = await lines();
		const one = await gone(shelf, zone, { counted });
		zone.others(n);
		const two = await lined(shelf, zone);
		two.joins();
		expect(two.goes(), 'nothing goes before the sheet').toEqual([]);
		two.first();
		expect(two.goes()).toEqual([[one.PAGE, 1]]);
		zone.writes();
		two.first();
		two.notes();
		expect([zone.held.have.coin, two.coins, shelf.all.has(AT)]).toEqual([55, 55, false]);
		expect(two.pack.news.filter((one) => NEWS.test(one))).toEqual([]);
	});

	it.each([[63, true, 55], [63, false, 50], [200, true, 55]])('is dropped after %i others, and the sheet stands', async (n, counted, coins) => {
		const { shelf, zone } = await lines();
		await gone(shelf, zone, { counted });
		zone.others(n);
		const two = await lined(shelf, zone);
		const owes = two.tally.owes();
		two.pack.add('coin', 5);
		two.tally.opens({ pack: two.pack, skills: new (await import('./skill')).Skills() }, owes);
		two.joins();
		two.first();
		expect(two.goes()).toEqual([]);
		two.notes();
		expect([zone.held.have.coin, two.coins, shelf.all.has(AT)]).toEqual([coins, coins, false]);
		expect(two.pack.news.filter((one) => NEWS.test(one))).toHaveLength(coins === 50 ? 1 : 0);
		two.first();
		expect(two.pack.news.filter((one) => NEWS.test(one))).toHaveLength(coins === 50 ? 1 : 0);
	});

	it('goes as it always did where nobody knows that the zone had that page on its disk', async () => {
		const { shelf, zone } = await lines();
		const one = await gone(shelf, zone, { counted: false, known: false });
		expect(shelf.kept().map(({ filed }) => filed)).toEqual([undefined]);
		zone.held.acks.delete(one.PAGE);
		zone.others(100);
		const two = await lined(shelf, zone);
		two.joins();
		expect(two.goes(), 'with nothing to drop there is nothing to wait for').toEqual([[one.PAGE, 1]]);
		two.first();
		expect([zone.held.have.coin, two.coins]).toEqual([55, 55]);
	});

	it('is told where the list is not full, though the page is not in it', async () => {
		const { shelf, zone } = await lines();
		const one = await gone(shelf, zone, { counted: false });
		zone.held.acks.delete(one.PAGE);
		zone.others(MOST - 2);
		const two = await lined(shelf, zone);
		two.joins();
		expect(zone.held.acks.size).toBe(MOST - 1);
		two.first();
		expect(two.goes()).toEqual([[one.PAGE, 1]]);
		two.first();
		expect([zone.held.have.coin, two.coins]).toEqual([55, 55]);
	});

	it.each([62, 63])('waits through lines that break before the sheet, with what was done since, after %i others', async (n) => {
		const { shelf, zone } = await lines();
		const one = await gone(shelf, zone);
		zone.others(n);
		const two = await lined(shelf, zone);
		for (let i = 0; i < 2; i++) {
			two.joins();
			expect(two.goes()).toEqual([]);
			two.hears(...zone.first(two.PAGE).slice(0, -1));
			expect(two.goes()).toEqual([]);
			two.ends();
		}
		two.joins();
		two.finds(1);
		two.finds(2);
		const own = two.tally.owes().filter((d) => d.page === two.PAGE).map(({ page, seq }) => [page, seq]);
		expect(two.tally.owes()).toHaveLength(own.length + (n < 63 ? 0 : 1));
		expect(two.goes()).toEqual(n < 63 ? own : []);
		two.first();
		expect(two.goes()).toEqual(n < 63 ? [] : own);
		zone.writes();
		two.first();
		two.notes();
		expect([zone.held.have.coin, two.coins, shelf.all.has(AT)]).toEqual([58, 58, false]);
	});

	it.each([[MOST, [7]], [MOST - 1, [6, 7]]])('is not forgotten for another one while it waits to be told again, where the zone names %i', async (n, strangers) => {
		const { shelf, zone } = await lines();
		zone.joins(8);
		zone.weighs(deed(8, 1));
		zone.others(n - 2);
		shelf.all.set(AT, JSON.stringify([...strangers.map((page) => [page, [deed(page, 1)]]), [8, [{ ...deed(8, 1), filed: 2 }, { ...deed(8, 2, 3), filed: 2 }]]]));
		const two = await lined(shelf, zone);
		two.joins();
		expect([zone.held.acks.size, [...zone.held.acks.keys()][0]]).toEqual([n, 8]);
		two.first();
		expect(two.goes()).toEqual([[8, 1], ...strangers.map((page) => [page, 1]), [8, 2]]);
		zone.writes();
		two.first();
		expect([zone.held.have.coin, two.coins]).toEqual([58 + 5 * strangers.length, 58 + 5 * strangers.length]);
	});

	it('does not lie there and be in the pack as well', async () => {
		const { shelf, zone } = await lines();
		const one = await gone(shelf, zone);
		one.answers();
		one.tally.deed('laid', '', () => void one.pack.pay(20), undefined, one.tally.calls());
		one.goes();
		zone.writes();
		one.notes();
		expect(shelf.kept().map(({ kind, filed }) => [kind, filed])).toEqual([['laid', 2]]);
		zone.others(63);
		const two = await lined(shelf, zone);
		two.joins();
		two.first();
		expect(two.goes().filter(([page]) => page === one.PAGE)).toEqual([]);
		const lies = [...zone.held.piles.values()].flat().reduce((n, { count }) => n + count, 0);
		expect([zone.held.have.coin + lies, two.coins]).toEqual([55, zone.held.have.coin]);
	});

	it('is not let out by an altar that may never have been paid', async () => {
		const { shelf, zone } = await lines();
		shelf.all.set(AT, JSON.stringify([[7, [{ ...deed(7, 1, -10), filed: 1 }]]]));
		zone.others(MOST);
		const two = await lined(shelf, zone);
		two.tally.due.begins({ page: 7, seq: 1 } as Parameters<typeof two.tally.due.begins>[0]);
		two.joins();
		two.first();
		expect([two.goes(), two.tally.due.lets, two.tally.due.paid, zone.held.have.coin, two.coins]).toEqual([[], null, null, 50, 50]);
	});
});

describe('a tab that stayed open', () => {
	it.each([[1, true, 65], [1, false, 65], [62, true, 65], [62, false, 65], [64, true, 65], [64, false, 55]])('sends nothing again after %i others, and the next page has it counted once: %s', async (n, counted, coins) => {
		const { shelf, zone } = await lines();
		const one = await gone(shelf, zone);
		one.answers();
		expect(one.tally.owes()).toEqual([]);
		one.finds(10);
		expect(one.goes(counted)).toEqual([[one.PAGE, 2]]);
		one.ends();
		one.notes();
		zone.others(n);
		one.joins();
		expect(one.goes()).toEqual([]);
		one.first();
		expect([one.kept.halted, one.goes()]).toEqual(['elsewhere', []]);
		one.ends();
		const two = await lined(shelf, zone);
		two.joins();
		two.first();
		two.goes();
		zone.writes();
		two.first();
		two.notes();
		expect([zone.held.have.coin, two.coins, shelf.all.has(AT)]).toEqual([coins, coins, false]);
	});

	it('sends again what had no answer once it has heard that nobody played since', async () => {
		const { shelf, zone } = await lines();
		const one = await gone(shelf, zone, { counted: false });
		one.ends();
		one.finds(10);
		one.joins();
		expect(one.goes()).toEqual([]);
		one.first();
		expect([one.kept.halted, one.goes()]).toEqual([null, [[one.PAGE, 1], [one.PAGE, 2]]]);
		zone.writes();
		one.answers();
		expect([zone.held.have.coin, one.coins, one.tally.owes()]).toEqual([65, 65, []]);
	});
});

describe('whether the zone has a page on its disk', () => {
	it('is known from its second write since the sheet, or from a deed that is there', async () => {
		const { shelf, zone } = await lines();
		const one = await lined(shelf, zone);
		one.joins();
		one.first();
		one.answers();
		expect(one.tally.filed).toBe(0);
		zone.writes();
		one.answers();
		expect(one.tally.filed, 'that one may have been begun before').toBe(0);
		one.ends();
		one.joins();
		one.first();
		zone.writes();
		one.answers();
		expect(one.tally.filed, 'each line counts for itself').toBe(0);
		zone.writes();
		one.answers();
		expect(one.tally.filed).toBe(1);
		const two = await lined(shelf, zone);
		two.joins();
		two.first();
		two.finds(1);
		two.goes();
		zone.writes();
		two.answers();
		expect(two.tally.filed).toBe(2);
	});

	it('goes by as many pages as the zone knows', async () => {
		const { readFileSync } = await import('node:fs');
		const { shelf, zone } = await lines();
		const { PAGES } = await lined(shelf, zone);
		const [, of] = readFileSync(new URL('../zone/src/sheet.rs', import.meta.url), 'utf8').match(/pub const PAGES: usize = (\d+);/)!;
		expect([PAGES, MOST]).toEqual([Number(of), Number(of)]);
	});
});
