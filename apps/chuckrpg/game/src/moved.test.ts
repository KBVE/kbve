import { beforeEach, describe, expect, it, vi } from 'vitest';
import { pays } from './craft';
import { Drops, out } from './loot';
import { takeAll } from './menu';
import { Pack, type Ref } from './pack';
import { SHARED } from './save';
import { Skills, action } from './skill';
import { foe, growth, holds, prop, sourced } from './sources';
import { PAGE, Tally, lays, lesson, takes, tally, type Counts, type Deed, type Own, type Place, type Source } from './tally';
import { Warren } from './warren';
import { words } from './words';

const NOW = 1e12;
const chest: Source = { kind: 'prop', id: '0,0,3', most: { coin: 10, potion: 1 } };
const vein: Source = { kind: 'growth', id: 'vein 23,32', most: { coal: 10, stone: 1, [lesson('mining')]: 264 }, back: 720 };
const empty = (width = 10, height = 6) => new Pack({ grids: { pack: { width, height, placed: [] } }, worn: { by_slot: {} } });
const said = ({ kind, by, changes, learnt, from }: Deed) => [kind, by, Object.fromEntries(changes), Object.fromEntries(learnt), from && `${from.kind} ${from.id}`];

function alone(owes: readonly Deed[] = [], drawn = {}) {
	const [t, pack, skills] = [new Tally(), empty(), new Skills()];
	t.opens({ pack, skills }, owes, drawn);
	const add = (ref: Ref, count: number) => () => void pack.add(ref, count);
	const has = (from: Source, ref: Ref, count: number, by = '') => t.deed('moved', by, add(ref, count), from);
	return { t, pack, skills, has, add };
}

/** What the zone holds each source to, as its half of the contract has it. */
class Zone {
	private readonly gone = new Map<string, Counts>();
	readonly sheets = new Map<number, { have: Counts; ack: number }>();
	constructor(private readonly most: (deed: Deed) => Counts | undefined) {}

	weighs({ page, seq, kind, changes, from }: Deed): Own {
		const sheet = this.sheets.get(page) ?? { have: {}, ack: 0 };
		this.sheets.set(page, sheet);
		const own = (refused: number[]) => ({ page, ack: sheet.ack, refused, kept: 0, kept_ms: 1, sheet: { have: { ...sheet.have }, skills: {}, pages: [[page, sheet.ack] as [number, number]] } });
		if (seq <= sheet.ack) return own([]);
		sheet.ack = seq;
		if (kind === 'moved') {
			const name = `${from!.kind} ${from!.id}`;
			const [most, gone] = [this.most({ from } as Deed), this.gone.get(name) ?? {}];
			if (!most || changes.some(([ref, by]) => by <= 0 || (gone[ref] ?? 0) + by > (most[ref] ?? 0))) return own([seq]);
			for (const [ref, by] of changes) gone[ref] = (gone[ref] ?? 0) + by;
			this.gone.set(name, gone);
		}
		for (const [ref, by] of changes) sheet.have[ref] = (sheet.have[ref] ?? 0) + by;
		return own([]);
	}
}

beforeEach(() => {
	vi.useFakeTimers({ toFake: ['Date'], now: NOW });
	return () => void vi.useRealTimers();
});

describe('what is moved', () => {
	it('is told with its place, never with what is of another, and in order', () => {
		const { t, pack, has } = alone();
		has(chest, 'coin', 2);
		has(chest, 'coin', 3);
		has({ ...chest, id: '0,0,4' }, 'coin', 1);
		has(chest, 'potion', 1);
		pack.add('coin', 7);
		t.tick(1);
		t.deed('laid', '', () => pack.take('coin'));
		has(chest, 'coin', 1);
		expect(t.owes().map(said)).toEqual([
			['moved', '', { coin: 5 }, {}, 'prop 0,0,3'],
			['moved', '', { coin: 1 }, {}, 'prop 0,0,4'],
			['moved', '', { potion: 1 }, {}, 'prop 0,0,3'],
			['found', '', { coin: 7 }, {}, undefined],
			['laid', '', { coin: -1 }, {}, undefined],
			['moved', '', { coin: 1 }, {}, 'prop 0,0,3'],
		]);
		expect(t.owes().map(({ seq }) => seq)).toEqual([1, 2, 3, 4, 5, 6]);
	});

	it('is not put in with other work, nor with what taught something: a deed teaches no more than its work does once', () => {
		const { t, skills, has, add } = alone();
		t.tells = () => {};
		const blow = () => t.deed('moved', 'gather-coal', () => {
			add('coal', 1)();
			skills.gain('mining', 12);
		}, vein);
		blow();
		blow();
		has(vein, 'coal', 1, 'gather-coal');
		has(vein, 'stone', 1, 'other');
		expect(t.owes().map(said).map(([, by, changes, learnt]) => [by, changes, learnt])).toEqual([['gather-coal', { coal: 1 }, { mining: 12 }], ['gather-coal', { coal: 1 }, { mining: 12 }], ['gather-coal', { coal: 1 }, {}], ['other', { stone: 1 }, {}]]);
	});

	it('is moved from where something grows without a line too, once, and what grew again meanwhile is found', () => {
		const { t, skills, has, add } = alone();
		has(vein, 'coal', 10, 'gather-coal');
		t.deed('moved', 'gather-coal', () => {
			add('coal', 10)();
			skills.gain('mining', 24);
		}, vein);
		has(chest, 'coin', 1);
		has({ kind: 'contract', id: 'a:3', most: { coin: 35 } }, 'coin', 35);
		const first = [['moved', 'gather-coal', { coal: 10 }, {}, 'growth vein 23,32'], ['moved', 'gather-coal', {}, { mining: 24 }, 'growth vein 23,32'], ['found', '', { coal: 10 }, {}, undefined], ['moved', '', { coin: 1 }, {}, 'prop 0,0,3'], ['moved', '', { coin: 35 }, {}, 'contract a:3']];
		expect(t.owes().map(said)).toEqual(first);
		vi.setSystemTime(NOW + 5000e3);
		has(vein, 'coal', 10, 'gather-coal');
		expect(said(t.owes().at(-1)!), 'the zone has heard of none').toEqual(['found', '', { coal: 10 }, {}, undefined]);
		t.tells = () => {};
		const { seq } = t.owes().at(-1)!;
		t.hears({ page: PAGE, ack: seq, refused: [], kept: seq, kept_ms: 1 });
		vi.setSystemTime(NOW + 5000e3 + 751e3);
		has(vein, 'coal', 10, 'gather-coal');
		expect(said(t.owes().at(-1)!)).toEqual(['moved', 'gather-coal', { coal: 10 }, {}, 'growth vein 23,32']);
	});

	it('waits a moment on a line for more of the same, and goes before whatever comes after', () => {
		const { t, pack, has } = alone();
		const sent: Deed[] = [];
		t.tells = (d) => sent.push(d);
		for (let i = 0; i < 4; i++) has(chest, 'coin', 1);
		expect([sent.length, t.owes().length]).toEqual([0, 1]);
		t.tick(1);
		expect(sent.map(said)).toEqual([['moved', '', { coin: 4 }, {}, 'prop 0,0,3']]);
		has(chest, 'coin', 1);
		t.deed('used', '', () => pack.take('coin'));
		expect(sent.map(({ kind, seq }) => [kind, seq])).toEqual([['moved', 1], ['moved', 2], ['used', 3]]);
	});

	it('is told once where the line went before it was sent', () => {
		const { t, has } = alone();
		t.tells = () => {};
		has(chest, 'coin', 1);
		t.tells = null;
		has(chest, 'coin', 1);
		const owes = t.owes();
		expect(owes.map(said)).toEqual([['moved', '', { coin: 2 }, {}, 'prop 0,0,3']]);
		const sent: Deed[] = [];
		t.tells = (d) => sent.push(d);
		t.tick(1);
		expect(sent, 'what is owed goes by the teller').toEqual([]);
	});

	it('is no more than the place has, whatever is put back: the rest is found', () => {
		const { t, pack, has } = alone();
		t.tells = () => {};
		has(chest, 'coin', 10);
		t.deed('moved', '', () => {
			for (let i = 0; i < 4; i++) pack.take('coin');
		}, { ...chest, kind: 'foe', id: '0,0,1' });
		has(chest, 'coin', 4);
		has(chest, 'iron-sword' as Ref, 1);
		expect(t.owes().map(said).map(([kind, , changes]) => [kind, changes])).toEqual([['moved', { coin: 10 }], ['laid', { coin: -4 }], ['found', { coin: 4 }], ['found', { 'iron-sword': 1 }]]);
	});

	it('teaches nothing out of a chest: that is found', () => {
		const { t, skills, add } = alone();
		t.deed('moved', '', () => {
			add('coin', 1)();
			skills.gain('thievery', 5);
		}, chest);
		expect(t.owes().map(said)).toEqual([['moved', '', { coin: 1 }, {}, 'prop 0,0,3'], ['found', '', {}, { thievery: 5 }, undefined]]);
	});

	it('is not told of as there again by when the zone heard of the time before, if it has not heard of the last', () => {
		const { t, has } = alone();
		const kinds = () => t.owes().map(({ kind }) => kind);
		t.tells = () => {};
		has(vein, 'coal', 4, 'gather-coal');
		t.tick(1);
		t.hears({ page: PAGE, ack: 1, refused: [], kept: 1, kept_ms: 1 });
		t.tells = null;
		vi.setSystemTime(NOW + 725e3);
		has(vein, 'coal', 6, 'gather-coal');
		vi.setSystemTime(NOW + 1500e3);
		has(vein, 'coal', 10, 'gather-coal');
		expect(kinds(), 'all of one growth is what the zone will count').toEqual(['moved', 'found']);
	});

	it('is not told of as there again while the zone has yet to hear of a later blow on it', () => {
		const { t, has } = alone();
		t.tells = () => {};
		has(vein, 'coal', 5, 'gather-coal');
		t.tick(1);
		has(vein, 'coal', 5, 'gather-coal');
		t.tick(1);
		t.hears({ page: PAGE, ack: 1, refused: [], kept: 1, kept_ms: 1 });
		t.tells = null;
		vi.setSystemTime(NOW + 1500e3);
		has(vein, 'coal', 10, 'gather-coal');
		expect(t.owes().map(({ kind }) => kind)).toEqual(['moved', 'found']);
		t.tells = () => {};
		t.hears({ page: PAGE, ack: 3, refused: [], kept: 3, kept_ms: 1 });
		vi.setSystemTime(NOW + 1500e3 + 751e3);
		has(vein, 'coal', 10, 'gather-coal');
		expect(t.owes().map(({ kind }) => kind), 'it has heard of all').toEqual(['moved']);
	});

	it('is not told of as there again where the zone may have lost what it heard before that was on its disk', () => {
		const { t, has } = alone();
		const kinds = () => t.owes().map(({ kind }) => kind);
		const hears = (ack: number, kept: number) => t.hears({ page: PAGE, ack, refused: [], kept, kept_ms: 1 });
		t.tells = () => {};
		has(vein, 'coal', 10, 'gather-coal');
		t.tick(1);
		hears(1, 0);
		t.tells = null;
		vi.setSystemTime(NOW + 751e3);
		has(vein, 'coal', 10, 'gather-coal');
		expect(kinds(), 'it may hear of both at once').toEqual(['moved', 'found']);
		t.tells = () => {};
		hears(2, 2);
		vi.setSystemTime(NOW + 751e3 + 751e3);
		has(vein, 'coal', 10, 'gather-coal');
		expect(kinds(), 'reckoned from when it heard again').toEqual(['moved']);
	});

	it('is there again after a lost line where the zone had it on its disk', () => {
		const { t, has } = alone();
		t.tells = () => {};
		has(vein, 'coal', 10, 'gather-coal');
		t.tick(1);
		t.hears({ page: PAGE, ack: 1, refused: [], kept: 1, kept_ms: 1 });
		t.tells = null;
		vi.setSystemTime(NOW + 751e3);
		has(vein, 'coal', 10, 'gather-coal');
		expect(t.owes().map(({ kind }) => kind)).toEqual(['moved']);
	});

	it('is not told twice by a page whose save is from before what is still owed', () => {
		const first = alone();
		first.has(vein, 'coal', 10, 'gather-coal');
		first.has(chest, 'coin', 10);
		const next = alone();
		next.t.opens(next, first.t.owes());
		next.has(vein, 'coal', 10, 'gather-coal');
		next.has(chest, 'coin', 10);
		expect(next.t.owes().map(({ kind }) => kind)).toEqual(['moved', 'moved', 'found']);
	});

	it('is what a place has again only once the zone has it so, reckoned from when it heard of the first', () => {
		const { t, has } = alone();
		const kinds = () => t.owes().map(({ kind }) => kind);
		t.tells = () => {};
		has(vein, 'coal', 10, 'gather-coal');
		vi.setSystemTime(NOW + 5000e3);
		has(vein, 'coal', 1, 'gather-coal');
		expect(kinds(), 'nobody has heard of it').toEqual(['moved', 'found']);
		t.hears({ page: PAGE, ack: 2, refused: [], kept: 2, kept_ms: 1 });
		vi.setSystemTime(NOW + 5000e3 + 720e3);
		has(vein, 'coal', 1, 'gather-coal');
		expect(kinds()).toEqual(['found']);
		vi.setSystemTime(NOW + 5000e3 + 751e3);
		has(vein, 'coal', 10, 'gather-coal');
		expect(kinds()).toEqual(['found', 'moved']);
	});

	it('is kept with the character, so that no later page tells it twice, until it is laid out anew', () => {
		const first = alone();
		first.has(chest, 'coin', 10);
		const drawn = JSON.parse(JSON.stringify(first.t.drawn));
		const { t, has } = alone(first.t.owes(), drawn);
		has(chest, 'coin', 1);
		expect(t.owes().map(({ kind }) => kind)).toEqual(['moved', 'found']);
		t.renews('prop', '0,1');
		t.renews('foe', '0,0');
		has(chest, 'coin', 1);
		t.renews('prop', '0,0');
		has(chest, 'coin', 1);
		expect(t.owes().map(({ kind, changes }) => [kind, changes[0][1]])).toEqual([['moved', 10], ['found', 2], ['moved', 1]]);
	});

	it('is all there again when the zone, asked anew, does not say that they are dead', () => {
		const { t, has } = alone();
		const dead = (id: string) => ({ ...chest, kind: 'foe' as const, id });
		for (const from of [chest, dead('1,2,1'), dead('1,2,2')]) has(from, 'coin', 10);
		t.anew(new Set(['1,2,2']));
		expect(Object.keys(t.drawn)).toEqual(['foe 1,2,2']);
	});

	it('of one of the dead is not there again when another is', () => {
		const { t, has } = alone();
		has({ ...chest, kind: 'foe', id: '1,2,10' }, 'coin', 10);
		t.renews('foe', '1,2,1');
		expect(Object.keys(t.drawn)).toEqual(['foe 1,2,10']);
	});

	it('is kept count of for so many places and no more', () => {
		const { t, has } = alone();
		for (let i = 0; i < 900; i++) has({ ...chest, id: `0,0,${i}` }, 'coin', 1);
		expect([Object.keys(t.drawn).length, 'prop 0,0,899' in t.drawn, 'prop 0,0,0' in t.drawn]).toEqual([800, true, false]);
	});
});

describe('one chest', () => {
	const warren = new Warren(SHARED);
	const real = holds(warren.block(1, 0), 1, 0).find(({ kind, most }) => kind === 'prop' && (most.coin ?? 0) > 1)!;
	const zone = () => new Zone((d) => sourced(d.from as Place, SHARED)?.most);
	const from = prop(SHARED, real.id)!;

	it('gives the first who opens it what it has, and is put right for the second, who is told why', () => {
		const [z, all] = [zone(), Object.entries(real.most)];
		const [one, two] = [alone(), alone()];
		for (const { has } of [one, two]) for (const [ref, count] of all) has(from, ref as Ref, count);
		for (const deed of one.t.owes()) expect(one.t.hears(z.weighs(deed))).toBe(false);
		const later = two.t.owes().map((d) => ({ ...d, page: 77 }));
		const heard = later.map((d) => ({ ...z.weighs(d), page: PAGE }));
		for (const own of heard) two.t.hears({ ...own, sheet: { ...own.sheet!, pages: [[PAGE, own.ack]] } });
		expect(all.map(([ref]) => [one.pack.count(ref as Ref) > 0, two.pack.count(ref as Ref)])).toEqual(all.map(() => [true, 0]));
		expect(two.pack.news).toContain(words('news.late'));
		expect(two.pack.news).not.toContain(words('news.put_right'));
	});

	it('that was let through and then was another\'s after all is given back, with what was bought for it', () => {
		const { t, pack, has } = alone();
		t.tells = () => {};
		pack.add('stone', 1);
		t.tick(1);
		has(from, 'coin', 2);
		t.deed('bought', 'smith', () => {
			for (let i = 0; i < 2; i++) pack.take('coin');
			pack.add('potion', 1);
		});
		const sheet = (have: Counts, ack: number) => ({ have, skills: {}, pages: [[PAGE, ack] as [number, number]] });
		expect(t.hears({ page: PAGE, ack: 3, refused: [], kept: 0, kept_ms: 1, sheet: sheet({ stone: 1, potion: 1 }, 3) })).toBe(false);
		pack.add('log', 1);
		t.tick(1);
		expect(t.hears({ page: PAGE, ack: 3, refused: [2, 3], kept: 1, kept_ms: 2, sheet: sheet({ stone: 1 }, 3) })).toBe(true);
		expect(['stone', 'coin', 'potion', 'log'].map((ref) => pack.count(ref as Ref))).toEqual([1, 0, 0, 1]);
		expect(pack.news).toContain(words('news.late'));
		expect(t.owes().map(({ seq }) => seq), 'what came after is still to be weighed').toEqual([4]);
	});

	it('gives nothing twice where a page sends all of it again after a restart', () => {
		const z = zone();
		const { t, has, pack } = alone();
		has(from, 'coin', from.most.coin);
		const owes = t.owes();
		for (const deed of owes) z.weighs(deed);
		const next = alone(JSON.parse(JSON.stringify(owes)), t.drawn);
		for (const deed of next.t.owes()) expect(z.weighs(deed).refused).toEqual([]);
		expect([z.sheets.get(PAGE)!.have.coin, pack.count('coin')]).toEqual([from.most.coin, from.most.coin]);
	});

	it('that is made up, or has less than is said, gives nothing', () => {
		const z = zone();
		const deed: Deed = { page: 5, seq: 1, kind: 'moved', by: '', changes: [['coin', 1]], learnt: [], from: { kind: 'prop', id: '0,0,9999' } };
		expect(z.weighs(deed).refused).toEqual([1]);
		expect(z.weighs({ ...deed, seq: 2, changes: [['coin', from.most.coin + 1]], from }).refused).toEqual([2]);
	});
});

describe('a save', () => {
	it('with deeds from before they had places goes on, and one with places is read by a page that knows of none', () => {
		const old: Deed = { page: 3, seq: 4, kind: 'found', by: '', changes: [['coin', 2]], learnt: [] };
		const { t, has } = alone([old]);
		has(chest, 'coin', 3);
		expect(t.owes().map(({ kind, seq }) => [kind, seq])).toEqual([['found', 4], ['moved', 1]]);
		// A page from before only knows six kinds, sends the number 0 for any other, and adds up the changes of all alike.
		const kept = JSON.parse(JSON.stringify(t.owes())) as Deed[];
		const known: Record<string, number> = { found: 1, used: 2, bought: 3, sold: 4, made: 5, laid: 6 };
		expect(kept.map(({ kind }) => known[kind] | 0)).toEqual([1, 0]);
		expect(kept.flatMap(({ changes }) => changes).reduce((n, [, by]) => n + by, 0)).toBe(5);
	});
});

describe('what falls', () => {
	const level = { collide: () => {}, ground: () => 0 };
	const at = { x: 0, y: 0, z: 0 };
	const falls = (drops: Drops, got: unknown[]) => {
		for (let i = 0; i < 200; i++) {
			for (const item of drops.items) item.at.set(0.1, item.at.y, 0.1);
			drops.update(1 / 30, at, (ref, _p, _w, _s, from) => (got.push([ref, from]), true));
		}
	};

	it('is from its place until it is picked up, but for what the player threw down', () => {
		const [drops, got] = [new Drops(level), [] as unknown[]];
		drops.spill(at, 1, out(chest, [{ ref: 'coin', count: 2 }]));
		drops.spill(at, 1, [{ ref: 'potion', count: 1 }]);
		drops.spill(at, 1, out(null, [{ ref: 'stone', count: 1 }]));
		drops.lay('log', at, undefined, undefined, undefined, { kind: 'growth', id: 'tree 1.0,2.0', by: 'gather-log' });
		falls(drops, got);
		const coin = ['coin', { kind: 'prop', id: '0,0,3' }];
		expect(got).toHaveLength(5);
		expect(got).toEqual(expect.arrayContaining([coin, coin, ['potion', undefined], ['stone', undefined], ['log', { kind: 'growth', id: 'tree 1.0,2.0', by: 'gather-log' }]]));
	});
});

describe('the pack beside the dead', () => {
	const id = (() => {
		const warren = new Warren(SHARED);
		for (let z = -5; z < 5; z++) for (const h of holds(warren.block(3, z), 3, z)) if (h.kind === 'foe' && Object.keys(h.most).length > 1 && !h.most.arrow) return h.id;
		throw new Error('nobody has anything');
	})();
	const from = foe(SHARED, id)!;
	const open = () => {
		const [mine, theirs] = [empty(), empty(5, 4)];
		for (const [ref, count] of Object.entries(from.most)) theirs.add(ref as Ref, count);
		mine.add('potion', 2);
		tally.opens({ pack: mine, skills: new Skills() });
		const game = { pack: mine, photo: null, stage: { canvas: { width: 640, height: 480 } }, menu: { x: 0, y: 0, with: { pack: theirs, name: '', e: 0, from } } } as unknown as Parameters<typeof takeAll>[0];
		return { game, mine, theirs };
	};
	const told = () => tally.owes().map(said).map(([kind, , changes]) => [kind, changes]);

	it('has what is taken all at once be from them', () => {
		const { game } = open();
		takeAll(game);
		expect(told()).toEqual([['moved', from.most]]);
	});

	it('has what the player put there and takes back be laid and found, not theirs', () => {
		const { game, mine, theirs } = open();
		lays(() => mine.give(mine.grid.placed[0], theirs));
		expect(theirs.count('potion')).toBe(2 + (from.most.potion ?? 0));
		takeAll(game);
		const [first, ...rest] = told();
		expect(first).toEqual(['laid', { potion: -2 }]);
		expect(rest).toEqual([['moved', from.most], ['found', { potion: 2 }]]);
	});
});

describe('work on what grows', () => {
	it('is told by its action, with what it taught, and once more than is there only as found', () => {
		const [pack, skills] = [new Pack(), new Skills()];
		tally.opens({ pack, skills });
		tally.tells = () => {};
		const a = action('foraging', 'gather-daisy');
		const id = [...Array(9).keys()].map((n) => `hive ${n}`).find((id) => growth(id))!;
		const hive = growth(id)!;
		const comb = action('farming', 'draw-honeycomb');
		const draws = () => takes(hive, () => pays({ pack, skills }, 'farming', comb, true, () => 0), comb.ref);
		draws();
		draws();
		takes(null, () => pays({ pack, skills }, 'foraging', a, true, () => 0.99), a.ref);
		const all = tally.owes();
		expect(all.map(({ kind, by, from }) => [kind, by, from?.id])[0]).toEqual(['moved', comb.ref, id]);
		const moved = all.filter(({ kind }) => kind === 'moved').flatMap(({ changes }) => changes);
		for (const [ref, most] of Object.entries(hive.most)) expect(moved.filter(([r]) => r === ref).reduce((n, [, by]) => n + by, 0)).toBeLessThanOrEqual(most);
		expect(all.some(({ kind }) => kind === 'found')).toBe(true);
		tally.tells = null;
	});
});
