import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Asking } from './asked';
import type { Game } from './game';
import { allows, apply, type Diff } from './ledger';
import type { Ref, Some } from './pack';
import type { Save } from './save';
import type { Deed, Own, Sheet } from './tally';
import { Held } from './zone.fixture';

vi.mock('./account', () => ({ token: async () => 'x.y.z', holder: () => 'ann', known: null }));

const DAWN = 1e12;
const again = <T>(v: T): T => JSON.parse(JSON.stringify(v));

/** What zone/ does for one character, at its page's word. */
class Zone {
	revision = 0;
	save: Save | null = null;
	sheet: Sheet | null = null;
	at = 0;
	puts: string[] = [];
	houses: Diff = { taken: {}, placed: {} };
	private piles: Held['piles'] = new Map();
	constructor(private readonly counts: (save: Save) => Sheet) {}

	readonly fetch = async (url: string, { method = 'GET', body }: { method?: string; body?: string } = {}): Promise<Response> => {
		const reply = (status: number, of: unknown) => new Response(JSON.stringify(of), { status });
		const { revision, save } = this;
		if (method === 'GET') return reply(200, { saves: revision ? [{ slot: 0, revision, save, sheet: this.sheet ?? this.counts(save!), sheet_ms: this.at, fresh: !this.sheet }] : [] });
		const { revision: seen, page } = Object.fromEntries(new URL(url, 'http://x').searchParams);
		if (Number(seen) !== revision || !Number(page)) return reply(409, { revision });
		[this.save, this.revision] = [JSON.parse(body!), revision + 1];
		this.puts.push(page);
		return reply(200, { revision: revision + 1 });
	};

	joins(page: number): Own[] {
		this.sheet ??= this.counts(this.save!);
		const pages = this.sheet.pages!;
		if (!pages.some(([p]) => p === page)) pages.push([page, 0]);
		return pages.map(([p, ack]) => ({ page: p, ack, refused: [], kept: ack, kept_ms: 1, ...(p === page && { sheet: again(this.sheet!) }) })).sort((a, b) => +(a.page === page) - +(b.page === page));
	}

	/** Returns whether it is refused, as only what is asked of a house may be here. */
	weighs(deed: Deed): boolean {
		const { page, seq, learnt, from, to } = deed;
		const { bags, have, pages, skills } = this.sheet!;
		let is = pages!.find(([p]) => p === page);
		if (!is) pages!.push((is = [page, 0]));
		if (seq <= is[1]) return false;
		is[1] = seq;
		const [[ref] = ['']] = deed.changes;
		const ask = from?.kind === 'shelf' && 'take' in from ? { house: from.id, take: from.take } : to?.kind === 'shelf' && 'put' in to ? { house: to.id, put: { ...to.put, ref: ref as Ref } } : null;
		if (ask && !allows(this.houses, ask)) return true;
		const held = new Held(have, bags);
		held.piles = this.piles;
		if (ask && 'take' in ask) held.shelves.set(`${ask.house} ${ask.take}`, ref);
		expect(held.weighs(deed), JSON.stringify(deed)).toBeNull();
		if (ask) apply(this.houses, ask);
		[this.sheet!.have, this.sheet!.bags, this.piles] = [held.have, held.bags, held.piles];
		if (deed.lain || deed.gone || deed.again) this.sheet!.piles = held.sheet.piles;
		for (const [skill, by] of learnt) skills[skill] = (skills[skill] ?? 0) + by;
		return false;
	}
}

/** A browser, and the pages that are opened in it one after another. */
class Browser {
	readonly all = new Map<string, string>([['psx.owner', 'ann']]);

	async page(zone: Zone, state: object = {}) {
		vi.stubGlobal('localStorage', { getItem: (k: string) => this.all.get(k) ?? null, setItem: (k: string, v: string) => void this.all.set(k, v), removeItem: (k: string) => void this.all.delete(k) });
		vi.stubGlobal('fetch', zone.fetch);
		vi.resetModules();
		const [roster, saves, { tally, lays, PAGE }, { Pack }, { bag }, { across }, { Skills }, { Asked }, { local }] = [await import('./roster'), await import('./save'), await import('./tally'), await import('./pack'), await import('./ally'), await import('./trade'), await import('./skill'), await import('./asked'), await import('./ledger')];
		await roster.sync().catch(() => {});
		const save = saves.read(0);
		const pack = new Pack(save?.kept);
		const floor: Some[] = (save?.drops ?? []).map(({ ref }) => ({ ref, count: 1 }));
		const asked = new Asked(pack, structuredClone(save?.asked));
		const lies = { dropped: [] };
		const open = { is: true };
		const game = {
			awake: true, slot: 0, seed: 3, outside: true, hours: 1, north: 0, quick: [], tipped: { of: 'poison', arrows: 0 }, found: new Set(), pins: {}, lairs: new Map(), trades: [], dig: {}, smith: {}, led: null, rolls: null,
			pack, skills: new Skills(save?.skills), life: { now: 80, most: 100, dead: null }, energy: { now: 50 }, mana: { now: 20 }, me: { yaw: 1 }, feet: { x: 7, y: 6.5, z: 8, grounded: true }, realm: { in: false },
			warren: { start: { x: 3, z: 4 }, keep: () => ({}), open: () => open.is }, walked: { kept: {} }, trod: { kept: '' }, lies: { dungeon: lies, valley: lies },
			keeps: [(s: Save) => {
				s.drops = floor.flatMap(({ ref, count }) => Array.from({ length: count }, () => ({ ref, at: { x: 0, z: 0 } })));
				if (asked.kept.length) s.asked = asked.kept;
			}],
			...state,
		};
		pack.thrown.push(...(save?.over ?? []));
		tally.opens({ pack, skills: game.skills }, roster.owing(0));
		const saving = roster.autosave(game as unknown as Game);
		/** Has the zone hear what is owed, all of it or only the first so many, and the page what it says to that if it `hears`. */
		const line = (most = Infinity, hears = false): boolean => {
			roster.joined(0);
			const owns = zone.joins(PAGE);
			if (roster.overtaken(owns.map(({ page }) => page))) return false;
			const owes = tally.owes();
			// What has gone to the zone is not added to any more.
			tally.tells = () => {};
			for (const own of owns) tally.hears(own);
			const some = owes.slice(0, most);
			const refused = some.filter((deed) => zone.weighs(deed));
			if (hears)
				for (const page of [...new Set([...some.map((d) => d.page), PAGE])].sort((a, b) => +(a === PAGE) - +(b === PAGE)))
					tally.hears({ page, ack: zone.sheet!.pages!.find(([p]) => p === page)![1], refused: refused.filter((d) => d.page === page).map(({ seq }) => seq), kept: 0, kept_ms: 1, ...(page === PAGE && (refused.length || some.some((d) => d.page !== PAGE)) && { sheet: again(zone.sheet!) }) });
			tally.tells = null;
			return true;
		};
		return { ...roster, ...saves, asked, across, bag: () => bag(pack.kept, 'ally 0'), floor, game, lays, line, ledger: local(zone.houses), open, pack, PAGE, saving, tally };
	}
}
type Page = Awaited<ReturnType<Browser['page']>>;

const counted = async () => {
	const [{ Pack }, { totals }, { BAGS, laidOut, within }] = [await import('./pack'), await import('./tally'), await import('./bags')];
	const bags = ({ kept }: Save) => Object.fromEntries(BAGS.map((name, i) => [name, (laidOut(kept, name), Object.fromEntries(within(kept, i)))]));
	return (save: Save): Sheet => ({ have: Object.fromEntries(totals(new Pack(structuredClone(save.kept)))), bags: bags(structuredClone(save)), skills: { ...save.skills }, vitals: null, place: null, pages: [] });
};
const START = { version: 1, seed: 3, when: DAWN - 1e6, at: { x: 0, z: 0 }, yaw: 0, health: 80, energy: 50, mana: 20, skills: {}, allies: [], drops: [], outside: { drops: [], at: { x: 1, z: 1, yaw: 0 } } };
/** An account whose character has these things. */
async function begun(...some: [Ref, number][]) {
	const { Pack } = await import('./pack');
	const zone = new Zone(await counted());
	const pack = new Pack();
	for (const [ref, count] of some) pack.add(ref, count);
	[zone.save, zone.revision] = [again({ ...START, kept: pack.kept }) as unknown as Save, 1];
	return { browser: new Browser(), zone };
}
const has = ({ pack }: Page, ref: string) => [...pack.grid.placed.map(({ item }) => item), ...(pack.hand ? [pack.hand.item] : [])].reduce((n, i) => n + (i.item_ref === ref ? i.count : 0), 0) + pack.thrown.reduce((n, t) => n + (t.ref === ref ? t.count : 0), 0);
const held = ({ grid }: { grid: { placed: { item: { item_ref: string; count: number } }[] } }, ref: string) => grid.placed.reduce((n, { item }) => n + (item.item_ref === ref ? item.count : 0), 0);
const picks = (pack: Page['pack'], ref: string) => {
	const laid = pack.grid.placed.find(({ item }) => item.item_ref === ref)!;
	return [laid.x + 0.5, laid.y + 0.5] as const;
};

beforeEach(() => {
	vi.useFakeTimers({ toFake: ['Date'], now: DAWN });
	return () => void vi.useRealTimers();
});

describe('a page that is left', () => {
	it('keeps what was swapped with an ally, with the one still in hand', async () => {
		const { browser, zone } = await begun(['potion', 1]);
		const one = await browser.page(zone);
		one.bag().add('diamond' as Ref, 1);
		one.line();
		one.saving.now();
		await one.sent();
		one.pack.click(...picks(one.pack, 'potion'));
		const theirs = one.bag();
		one.lays(() => one.across(one.pack, theirs, ...picks(theirs, 'diamond')));
		expect(one.pack.hand!.item.item_ref).toBe('diamond');
		one.line();
		vi.setSystemTime(DAWN + 60_000);
		one.saving.now();
		await one.sent();
		const two = await browser.page(zone);
		two.line();
		expect([has(two, 'diamond'), has(two, 'potion'), held(two.bag(), 'diamond'), held(two.bag(), 'potion')]).toEqual([1, 0, 0, 1]);
	});

	it('has said by its last save what is no more of what lay there', async () => {
		const { browser, zone } = await begun(['arrow', 3]);
		const one = await browser.page(zone);
		let lie: Some[] = [];
		const pile = one.tally.calls();
		one.tally.strays = () => lie.map((some) => ({ pile, from: true, some, frees: () => {}, be: () => void (lie = []) }));
		one.lays(() => {
			one.pack.take('arrow' as Ref);
			lie = [{ ref: 'arrow' as Ref, count: 1 }];
		}, pile);
		one.line();
		vi.setSystemTime(DAWN + 60_000);
		one.saving.now();
		await one.sent();
		expect(zone.sheet!.piles).toHaveLength(1);
		lie = [];
		one.saving.now();
		const two = await browser.page(zone);
		const relays = vi.spyOn(two.tally, 'relays');
		two.line(Infinity, true);
		two.line();
		expect([zone.sheet!.piles, has(two, 'arrow')]).toEqual([[], 2]);
		expect(relays).not.toHaveBeenCalled();
	});

	it('goes on from where they last stood, or the dead from where they come back, with all else as it is', async () => {
		const { browser, zone } = await begun(['coin', 5]);
		for (const [state, at] of [
			[{ rolls: {} }, { x: 7, y: 6.5, z: 8 }],
			[{ feet: { x: 90, y: 9, z: 90, grounded: false } }, { x: 7, y: 6.5, z: 8 }],
			[{ realm: { in: true }, feet: { x: 90, y: 9, z: 90, grounded: true } }, { x: 7, y: 6.5, z: 8 }],
			[{ life: { now: 0, most: 100, dead: 1 } }, { x: 21.6, y: expect.any(Number), z: 37.6 }],
		] as const) {
			const one = await browser.page(zone);
			one.line();
			Object.assign(one.game, state);
			one.pack.add('coin', 5);
			vi.setSystemTime(Date.now() + 60_000);
			const coins = has(one, 'coin');
			one.saving.now();
			await one.sent();
			const save = one.read(0)!;
			expect([save.outside!.at, save.health], JSON.stringify(state)).toEqual([{ ...at, yaw: 1 }, 'life' in state ? 100 + 1 / 64 : 80 - 1 / 64]);
			expect(has(await browser.page(zone), 'coin')).toBe(coins);
		}
	});

	it('is not waited with for a hand or a bench longer than ten seconds, by who has an account', async () => {
		const { browser, zone } = await begun(['coin', 5]);
		const one = await browser.page(zone, { trades: [{ out: true }] });
		one.line();
		one.pack.add('coin', 5);
		const coins = () => one.read(0)!.kept.grids.pack.placed.reduce((n, p) => n + (p!.item!.item_ref === 'coin' ? p!.item!.count : 0), 0);
		for (let s = 0; s < 9; s++) {
			vi.setSystemTime(DAWN + s * 1000);
			one.saving.tick();
		}
		expect(coins()).toBe(5);
		for (let s = 9; s < 13; s++) {
			vi.setSystemTime(DAWN + s * 1000);
			one.saving.tick();
		}
		expect(coins()).toBe(10);
	});
});

describe('an account\'s character', () => {
	it('is not cut down to a sheet made of an older save, nor given what it did twice', async () => {
		const { browser, zone } = await begun(['coin', 5]);
		const one = await browser.page(zone);
		one.pack.add('coin', 7);
		vi.setSystemTime(DAWN + 60_000);
		one.saving.now();
		await one.sent();
		expect([one.owing(0).length, zone.puts], 'it would be counted in the sheet and as a deed').toEqual([1, []]);
		const two = await browser.page(zone);
		expect([has(two, 'coin'), two.owing(0), zone.puts.length]).toEqual([12, [], 1]);
		two.line();
		expect([has(two, 'coin'), zone.sheet!.have.coin]).toEqual([12, 12]);
	});

	it('is not given twice what it did before the zone could be asked at all', async () => {
		const { browser, zone } = await begun(['coin', 5]);
		browser.all.set('psx.save.ann.0', JSON.stringify(zone.save));
		browser.all.set('psx.seen.ann', JSON.stringify({ 0: { revision: 1, when: zone.save!.when } }));
		const real = zone.fetch;
		Object.assign(zone, { fetch: async () => Promise.reject(new Error('no net')) });
		const one = await browser.page(zone);
		vi.stubGlobal('fetch', real);
		one.pack.add('coin', 7);
		vi.setSystemTime(DAWN + 60_000);
		one.saving.now();
		one.sends(0);
		await one.sent();
		expect(zone.puts).toEqual([]);
		one.line();
		await one.sent();
		expect([has(one, 'coin'), zone.sheet!.have.coin, zone.puts.length]).toEqual([12, 12, 1]);
	});

	it('is left to the page that played it since, however late the first one comes back', async () => {
		const { browser, zone } = await begun(['coin', 5]);
		const one = await browser.page(zone);
		expect(one.line()).toBe(true);
		const elsewhere = new Browser();
		const two = await elsewhere.page(zone);
		two.line();
		two.pack.add('coin', 3);
		two.line();
		vi.setSystemTime(DAWN + 60_000);
		two.saving.now();
		await two.sent();
		const { revision, save } = zone;
		// The first page's own things, as a browser is one page at a time here.
		vi.stubGlobal('localStorage', { getItem: (k: string) => browser.all.get(k) ?? null, setItem: (k: string, v: string) => void browser.all.set(k, v), removeItem: (k: string) => void browser.all.delete(k) });
		vi.setSystemTime(DAWN + 120_000);
		const had = JSON.stringify([...one.pack.grid.placed]);
		expect(one.line()).toBe(false);
		one.saving.now();
		await one.sent();
		expect([one.kept.halted, JSON.stringify([...one.pack.grid.placed]) === had, zone.revision, zone.save]).toEqual(['elsewhere', true, revision, save]);
		// "Play here instead".
		expect(has(await browser.page(zone), 'coin')).toBe(8);
	});

	it('is left so too if the first page saves before it has heard', async () => {
		const { browser, zone } = await begun(['coin', 5]);
		const one = await browser.page(zone);
		one.line();
		const two = await new Browser().page(zone);
		two.line();
		two.pack.add('coin', 3);
		two.line();
		vi.setSystemTime(DAWN + 60_000);
		two.saving.now();
		await two.sent();
		vi.stubGlobal('localStorage', { getItem: (k: string) => browser.all.get(k) ?? null, setItem: (k: string, v: string) => void browser.all.set(k, v), removeItem: (k: string) => void browser.all.delete(k) });
		vi.setSystemTime(DAWN + 120_000);
		const { save } = zone;
		one.saving.now();
		await one.sent();
		expect([one.kept.halted, zone.save]).toEqual(['elsewhere', save]);
		await one.sync();
		expect(one.read(0)!.when, 'and what it had is not put over it later').toBe(save!.when);
	});

	it('is not taken for played elsewhere by a reload, by itself, or by a title that only mends it', async () => {
		const { browser, zone } = await begun(['coin', 5]);
		for (let i = 0; i < 4; i++) {
			const one = await browser.page(zone);
			expect([one.line(), one.line()]).toEqual([true, true]);
			one.pack.add('coin', 1);
			one.line();
			await (await new Browser().page(zone)).sent();
			vi.stubGlobal('localStorage', { getItem: (k: string) => browser.all.get(k) ?? null, setItem: (k: string, v: string) => void browser.all.set(k, v), removeItem: (k: string) => void browser.all.delete(k) });
			vi.setSystemTime(Date.now() + 60_000);
			one.saving.now();
			await one.sent();
			expect([one.kept.halted, one.line()]).toEqual([null, true]);
		}
		expect(zone.sheet!.have.coin).toBe(9);
	});
});

describe('everything there is', () => {
	const REFS = ['apple', 'potion', 'coin', 'iron-sword', 'vanguard-breastplate'] as Ref[];
	const dice = (seed: number) => {
		let s = seed;
		return (n: number) => Math.floor((((s = Math.imul(s ^ (s >>> 15), 0x2c1b3c6d) + 0x9e3779b9) >>> 0) / 2 ** 32) * n);
	};

	it.each(Array.from({ length: 4 }, (_, i) => i))('is still there, however it is moved about and whenever the page is loaded again (%i)', async (seed) => {
		const roll = dice(seed * 7919 + 1);
		const { catalogue, takes } = await import('./catalogue');
		const shelves = [...catalogue().values()].flatMap((h) => h.slots.filter((s) => takes(h, s.into, s.slot, 'apple')).map((s) => ({ house: h.key, into: s.into, slot: s.slot }))).slice(0, 4);
		const { browser, zone } = await begun(['apple', 6], ['potion', 3], ['coin', 40], ['iron-sword', 2], ['vanguard-breastplate', 3]);
		const { putId } = await import('./ledger');
		let page = await browser.page(zone);
		const total = (p: Page) => REFS.map((ref) => has(p, ref) + (p.pack.worn.by_slot.main_hand?.item_ref === ref ? 1 : 0) + held(p.bag(), ref) + p.floor.reduce((n, f) => n + (f.ref === ref ? f.count : 0), 0) + Object.values(zone.houses.placed).flat().filter((x) => x.ref === ref).length);
		const was = total(page);
		page.line();
		const click = (pack: Page['pack']) => [roll(pack.grid.width) + 0.5, roll(pack.grid.height) + 0.5] as const;
		for (let load = 0; load < 5; load++) {
			let down = false;
			for (let i = 0; i < 25; i++) {
				const { asked, bag, floor, lays, ledger, pack } = page;
				const does = roll(8);
				if (does < 2) pack.click(...click(pack));
				else if (does < 4) lays(() => page.across(pack, bag(), ...click(bag())));
				else if (does === 4) {
					pack.throw();
					floor.push(...lays(() => pack.thrown.splice(0)));
				} else if (does === 5 && floor.length) {
					const [some] = floor.splice(roll(floor.length), 1);
					const left = pack.add(some.ref, some.count);
					if (left) floor.push({ ref: some.ref, count: left });
				} else if (does === 6 && !down) {
					const { house, into, slot } = shelves[roll(shelves.length)];
					const there = (zone.houses.placed[house] ?? []).some((p) => p.into === into && p.slot === slot);
					if (there) asked.ask(ledger, { house, take: putId({ into, slot }) }, 'apple');
					else if (pack.count('apple') > (asked.aside.get('apple') ?? 0)) asked.ask(ledger, { house, put: { into, slot, ref: 'apple' } }, 'apple');
					// The answer comes, or is lost with the line.
					if (roll(3)) page.line(Infinity, true);
					else down = true;
				} else if (does === 7) {
					page.line(roll(4), !!roll(2));
					down = false;
				}
				page.tally.tick(1);
				vi.setSystemTime(Date.now() + 700);
				page.saving.tick();
			}
			page.saving.now();
			await page.sent();
			page = await browser.page(zone);
			page.floor.push(...page.lays(() => page.pack.thrown.splice(0)));
			page.line(Infinity, true);
			expect(total(page), `after ${load + 1}`).toEqual(was);
			page.line();
			for (const ref of REFS) expect(zone.sheet!.have[ref] ?? 0, ref).toBe(has(page, ref) + (page.pack.worn.by_slot.main_hand?.item_ref === ref ? 1 : 0));
		}
	});
});

it('sends no save of what the bags have by deeds to a zone that has yet to fill them, and has each say how far it goes', async () => {
	const { browser, zone } = await begun(['potion', 3]);
	zone.joins(1);
	const { bags, ...bare } = zone.sheet!;
	zone.sheet = bare;
	const one = await browser.page(zone);
	one.lays(() => one.pack.give(one.pack.grid.placed[0], one.bag()));
	vi.setSystemTime(DAWN + 60_000);
	one.saving.now();
	one.sends(0);
	await one.sent();
	expect(zone.puts).toEqual([]);
	expect([one.read(0)!.told, one.owing(0).map(({ seq, to }) => [seq, to])]).toEqual([[one.PAGE, 1], [[1, { kind: 'bag', id: 'ally 0' }]]]);
	zone.sheet.bags = bags;
	one.line(Infinity, true);
	await one.sent();
	expect([zone.puts.length, zone.sheet.have, zone.sheet.bags!['ally 0'].potion, held(one.bag(), 'potion')]).toEqual([1, expect.not.objectContaining({ potion: expect.anything() }), 3, 3]);
});
