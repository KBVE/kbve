import { addComponent, addEntity, createWorld } from 'bitecs';
import { Matrix4, Object3D, Scene, Texture, Vector3 } from 'three';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { bag } from './ally';
import { Arrows } from './arrows';
import { Brands } from './brands';
import { Body, Carries, Enemy, In, Side, type Game } from './game';
import { Drops, pieces } from './loot';
import { DRAWS, Lying, lands, relays, strewn, strews, told } from './lying';
import { ARROW, BROKEN, Pack, STARTS, TORCH, type Ref, type Some } from './pack';
import { surface } from './psx';
import { keep } from './save';
import { Skills } from './skill';
import { allies, gather, gatherable } from './systems/allies';
import { falls } from './systems/loot';
import { bring } from './systems/stairs';
import { lifts } from './systems/torch';
import { listed, strays } from './strays';
import { PAGE, lifted, mend, tally, type Deed, type Own } from './tally';
import { words } from './words';
import { Ground, Held } from './zone.fixture';

vi.mock('./systems/foes', async (real) => ({ ...(await real<object>()), home: () => 'ally 0', called: () => false }));

const flat = { struck: () => null, ground: () => 0, collide: () => {} } as never;
const paint = surface({ map: new Texture() });
const FAR = { x: 9, z: 9 };
type Has = Partial<Record<string, number>>;
type Place = 'valley' | 'dungeon';

/** One who plays with the page's own functions, and the zone at the other end of a line that is answered when a test says so. */
function play(has: Has = {}, ground = new Ground(), resumes?: { zone: Held; kept: Pack['kept']; over: Some[]; owes: Deed[] }) {
	const pack = new Pack(resumes?.kept ?? { grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
	for (const [ref, count] of Object.entries(has)) pack.add(ref as Ref, count);
	pack.thrown.push(...(resumes?.over ?? []));
	pack.news.length = 0;
	const zone = resumes?.zone ?? new Held({ ...has } as Record<string, number>, {}, ground);
	const feet = Object.assign(new Vector3(), { level: flat });
	const lie = () => ({ arrows: new Arrows(paint, flat, () => 0.5), brands: new Brands(new Scene(), flat, { stick: paint, fire: paint }, new Matrix4()), drops: new Drops(flat), dropped: [], ground: flat });
	const lies = { valley: lie(), dungeon: lie() };
	const stairs = { on: false };
	const it = {
		...lies.valley, pack, feet, lies, seed: 1, me: { yaw: 0, pitch: 0 }, outside: true, dropped: [], ecs: createWorld(), realm: { in: false }, stage: { camera: new Object3D() },
		warren: { stair: (x: number) => (stairs.on && Math.abs(x) < 3 ? { x: 0, z: 0, from: 0 } : null), shaft: null, start: { x: 0, z: 0 }, keep: () => ({}) }, lying: null as unknown as Lying,
		life: { now: 9 }, energy: { now: 9 }, mana: { now: 9 }, quick: [], tipped: { of: 'poison', arrows: 0 }, skills: new Skills(), lairs: [], found: [], walked: {}, trod: {}, pins: {}, keeps: [], speaks: {}, fray: null,
	};
	const game = it as unknown as Game;
	game.lying = new Lying(game);
	const wire: Deed[] = [];
	const refused: string[] = [];
	const went = new Map<string, Deed>();
	tally.tells = null;
	tally.strays = () => strays(game, Carries);
	tally.opens({ pack, skills: new Skills() }, resumes?.owes);
	const goes = (place: Place) => Object.assign(it, lies[place], { outside: place === 'valley' });
	const joins = (place: Place = 'valley') => {
		goes(place);
		zone.at = { x: feet.x, y: feet.y, z: feet.z, below: place === 'dungeon' };
		zone.lies = [];
		game.lying.on = place;
		wire.splice(0, Infinity, ...tally.owes());
		tally.tells = (deed) => void wire.push(deed);
		game.lying.hears(zone.joins());
		for (const own of zone.meets()) tally.hears(own);
	};
	const parts = () => {
		tally.tells = null;
		game.lying.parts();
	};
	const hears = (owns: Own[]) => {
		game.lying.hears(zone.lies.splice(0));
		for (const own of owns) tally.hears(own);
	};
	const answers = (many = Infinity, kept = false) => {
		tally.tick(1);
		const sent = wire.splice(0, many);
		for (const deed of sent) went.set(`${deed.page} ${deed.seq}`, deed);
		do {
			const some = sent.splice(0, 1 + (sent.length % 3));
			const owns = zone.answers(some, kept);
			for (const { page, refused: no } of owns) refused.push(...no.map((seq) => JSON.stringify(went.get(`${page} ${seq}`))));
			hears(owns);
		} while (sent.length);
	};
	const runs = (seconds: number, live = true) => {
		for (let t = 0; t < seconds; t += 0.05) {
			vi.setSystemTime(Date.now() + 50);
			if (zone.at) zone.been.push({ ...Object.assign(zone.at, { x: feet.x, y: feet.y, z: feet.z }) });
			zone.been.splice(0, zone.been.length - 1200);
			for (const place of ['valley', 'dungeon'] as const) {
				lies[place].arrows.update(0.05, (_, __, to) => (to.y < 0 ? { at: to.clone().setY(0), held: { holds: () => true }, breaks: 0 } : null), place === (it.outside ? 'valley' : 'dungeon') ? feet : null);
				lies[place].brands.update(0.05);
			}
			falls(game, 0.05);
			if (live) answers();
		}
	};
	const walks = (x: number, z: number) => void feet.set(x, 0, z);
	const throws = (ref: Ref, count = 1, of: Partial<Some> = {}) => {
		for (let left = count; left; left--) pack.take(ref);
		pack.thrown.push({ ref, count, ...of });
	};
	const shoots = () => {
		const [of] = game.lying.lets([{ ref: ARROW, count: 1 }], () => pack.take(ARROW));
		const one = game.arrows.loose(new Vector3(feet.x, 1.5, feet.z), new Vector3(feet.x, 0, feet.z - 12), 1);
		if (of) one.of = of;
		else one.pile = game.lying.pile;
		return one;
	};
	const shown = () => {
		const all: Record<string, number> = {};
		const put = (ref: string, n: number) => (all[ref] = (all[ref] ?? 0) + n);
		for (const { arrows, brands, drops } of Object.values(lies)) {
			for (const i of drops.items) put(i.ref, i.count);
			for (const a of arrows.list) put(a.broken ? BROKEN : ARROW, 1);
			for (const _ of brands.all) put(TORCH, 1);
		}
		return all;
	};
	const saved = () => {
		const { kept, over = [] } = JSON.parse(JSON.stringify(keep(game)));
		return { zone, kept, over, owes: tally.owes() };
	};
	return { game, pack, zone, ground, feet, lies, wire, refused, stairs, joins, parts, hears, answers, runs, walks, throws, shoots, shown, saved, goes };
}
type Play = ReturnType<typeof play>;

/** A page loaded anew from what the last one kept, put right by the sheet as the title does. */
function again({ zone, ground, saved }: Play): Play {
	const { kept, over, owes } = saved();
	const right = mend(kept, {}, zone.sheet, owes, over);
	return play({}, ground, { zone, kept: right.kept, over: right.over, owes });
}

const total = (all: Record<string, number>[]) => all.flatMap(Object.entries).reduce<Record<string, number>>((sum, [ref, n]) => ({ ...sum, [ref]: (sum[ref] ?? 0) + (n as number) }), {});
const lines = (ground: Ground) => ground.all().map(({ items }) => total([...items.values()].map(({ ref, count }) => ({ [ref]: count }))));
const laid = (seq: number, items: Some[], of: Partial<Deed> = {}): Deed => ({ page: 7, seq, kind: 'laid', by: '', changes: items.map(({ ref, count }) => [ref, -count]), learnt: [], heap: { at: [0, 0, 0], below: false, items }, ...of });
const took = (seq: number, ref: Ref, by: number, of: object): Deed => ({ page: 7, seq, kind: 'moved', by: '', changes: [[ref, by]], learnt: [], from: { kind: 'lying', id: '', page: 0, seq: 0, number: 1, ...of } });

beforeEach(() => {
	vi.useFakeTimers({ toFake: ['Date'], now: 1e12 });
	return () => {
		tally.tells = null;
		vi.useRealTimers();
	};
});

describe('the ground as the zone holds it', () => {
	it('refuses a heap that is not what is given up, is far off or is made up', () => {
		const z = new Held({ coin: 10, potion: 1 });
		z.at = { x: 0, z: 0, below: false };
		const heap = (at: [number, number, number], items: Some[]) => ({ at, below: false, items });
		const coin = (count: number): Some => ({ ref: 'coin', count });
		const wrong: Partial<Deed>[] = [
			{ changes: [['coin', -1]] },
			{ changes: [['potion', -1]] },
			{ changes: [] },
			{ kind: 'used' },
			{ heap: heap([100, 0, 0], [coin(2)]) },
			{ heap: heap([NaN, 0, 0], [coin(2)]) },
			{ heap: { ...heap([0, 0, 0], [coin(2)]), below: true } },
			{ heap: heap([0, 0, 0], []) },
			{ heap: heap([0, 0, 0], [{ ...coin(2), wear: 1e9 }]) },
			{ changes: [['coin', -1e6]], heap: heap([0, 0, 0], [coin(1e6)]) },
			{ changes: [['coin', -2]], heap: heap([0, 0, 0], [coin(3), coin(-1)]) },
		];
		wrong.forEach((of, i) => expect(z.weighs(laid(i + 1, [coin(2)], of)), JSON.stringify(of)).not.toBeNull());
		expect([z.have, z.ground.all()]).toEqual([{ coin: 10, potion: 1 }, []]);
		expect(z.weighs(laid(20, [coin(2)]))).toBeNull();
		expect(z.weighs(laid(20, [coin(2)])), 'sent again').toBeNull();
		expect([z.have, lines(z.ground)]).toEqual([{ coin: 8, potion: 1 }, [{ coin: 2 }]]);
	});

	it('gives an entry once, to whoever is first, by page and deed only to whoever laid it', () => {
		const ground = new Ground();
		const [a, b] = [new Held({ coin: 5 }, {}, ground), new Held({}, {}, ground)];
		a.weighs(laid(1, [{ ref: 'coin', count: 5 }]));
		const [{ id }] = ground.all();
		expect(b.weighs(took(1, 'coin', 5, { page: 7, seq: 1 }))).not.toBeNull();
		expect(b.weighs(took(2, 'potion', 1, { id: String(id) }))).not.toBeNull();
		expect(b.weighs(took(3, 'coin', 6, { id: String(id) }))).not.toBeNull();
		expect(b.weighs(took(4, 'coin', -1, { id: String(id) }))).not.toBeNull();
		expect(b.weighs(took(5, 'coin', 2, { id: String(id) }))).toBeNull();
		expect(b.weighs(took(5, 'coin', 2, { id: String(id) })), 'sent again').toBeNull();
		expect(a.weighs(took(2, 'coin', 5, { page: 7, seq: 1 }))).not.toBeNull();
		expect(a.weighs(took(3, 'coin', 3, { page: 7, seq: 1 }))).toBeNull();
		expect(b.weighs(took(6, 'coin', 1, { id: String(id) }))).not.toBeNull();
		expect([a.have, b.have, ground.all()]).toEqual([{ coin: 3 }, { coin: 2 }, []]);
	});
});

describe('what a player lays on the ground', () => {
	it('stays theirs until it lies still, is told once as one heap, and is seen once by whoever laid it', () => {
		const p = play({ coin: 50, potion: 2 });
		p.joins();
		p.throws('coin', 50);
		p.throws('potion', 1);
		p.runs(0.2);
		expect(p.zone.have).toEqual({ coin: 50, potion: 2 });
		expect(p.shown()).toEqual({ coin: 50, potion: 1 });
		p.runs(6);
		expect(p.zone.have).toEqual({ potion: 1 });
		expect(lines(p.ground).length).toBeLessThan(3);
		expect(p.shown()).toEqual({ coin: 50, potion: 1 });
		expect([p.refused, p.pack.aloft, p.pack.news]).toEqual([[], [], []]);
	});

	it('stays theirs for as long as it may be another’s by a trade', () => {
		const p = play({ 'iron-sword': 1 });
		p.joins();
		tally.trades({ table: 2, gave: [{ ref: 'iron-sword', count: 1 }], got: [] });
		p.throws('iron-sword', 1);
		p.runs(20);
		expect([p.zone.have, lines(p.ground), p.pack.aloft.length]).toEqual([{ 'iron-sword': 1 }, [], 1]);
		tally.trades(null);
		p.runs(6);
		expect([p.zone.have, lines(p.ground), p.pack.aloft.length]).toEqual([{}, [{ 'iron-sword': 1 }], 0]);
	});

	it('is had again whole, with what sets it apart, before and after the zone has answered', () => {
		for (const live of [true, false]) {
			const p = play({ 'iron-sword': 1 });
			p.joins();
			p.pack.grid.placed[0].item.wear = 7;
			p.throws('iron-sword', 1, { wear: 7, sigil: 'sigil-of-the-edge' });
			p.runs(5, live);
			p.walks(9, 9);
			p.runs(1, live);
			const [{ at }] = p.game.drops.items;
			p.walks(at.x, at.z);
			p.runs(2, live);
			p.answers();
			expect(p.pack.grid.placed.map(({ item }) => item)).toMatchObject([{ item_ref: 'iron-sword', count: 1, wear: 7, sigil: 'sigil-of-the-edge' }]);
			expect([p.shown(), p.zone.have, lines(p.ground), p.refused]).toEqual([{}, { 'iron-sword': 1 }, [], []]);
		}
	});

	it('is taken in part where there is no room for more, and the rest lies there', () => {
		const p = play({ stone: 30 });
		p.joins();
		p.throws('stone', 30);
		p.runs(6);
		while (p.pack.fits('vanguard-breastplate')) p.pack.add('vanguard-breastplate');
		while (p.pack.fits('potion')) p.pack.add('potion');
		p.zone.have = { ...p.zone.have, 'vanguard-breastplate': p.pack.count('vanguard-breastplate'), potion: p.pack.count('potion') };
		tally.opens({ pack: p.pack, skills: new Skills() });
		p.joins();
		const [item] = p.game.drops.items;
		const of = item.of!;
		const all = of.count;
		expect(p.game.lying.take(of, (count) => count - 1)).toBe(all - 1);
		p.pack.thrown.push({ ref: 'stone', count: 1 });
		expect(of.told - 1).toBe(of.count);
	});

	it('is not told of while there is no line, and stays the player’s own', () => {
		const p = play({ potion: 3 });
		p.throws('potion', 2);
		p.runs(3);
		expect([p.shown(), p.pack.aloft]).toEqual([{ potion: 2 }, []]);
		p.joins();
		p.runs(1);
		expect([p.zone.have, lines(p.ground), p.refused]).toEqual([{ potion: 1 }, [], []]);
		p.walks(9, 9);
		p.runs(1);
		for (const { at } of [...p.game.drops.items]) {
			p.walks(at.x, at.z);
			p.runs(1);
		}
		expect([p.zone.have, p.shown(), p.refused]).toEqual([{ potion: 3 }, {}, []]);
	});

	it('is theirs alone once the line has been gone for long as it flew, or they are elsewhere', () => {
		for (const away of ['line', 'place'] as const) {
			const p = play({ potion: 1 });
			p.joins();
			p.throws('potion', 1);
			p.runs(0.1);
			expect(p.pack.aloft.length).toBe(1);
			p.parts();
			if (away === 'place') p.joins('dungeon');
			p.runs(12);
			expect([p.pack.aloft, p.shown()]).toEqual([[], { potion: 1 }]);
			if (away === 'line') p.joins();
			p.runs(1);
			expect([p.zone.have, lines(p.ground), p.refused]).toEqual([{}, [], []]);
		}
	});

	it('is given back if the zone will not have it there, with what sets it apart and once, though it was taken and sold since', () => {
		const p = play({ 'iron-sword': 1, coin: 5 });
		p.joins();
		p.throws('iron-sword', 1, { wear: 3 });
		p.throws('coin', 5);
		p.runs(5, false);
		p.zone.at!.x = 500;
		p.zone.been.length = 0;
		const owns = p.zone.answers(p.wire.splice(0));
		expect(owns.some(({ refused }) => refused.length)).toBe(true);
		p.hears(owns);
		expect(p.pack.grid.placed.map(({ item }) => [item.item_ref, item.count, item.wear]).sort()).toEqual([['coin', 5, 0], ['iron-sword', 1, 3]]);
		p.runs(1);
		expect([p.shown(), p.zone.have]).toEqual([{}, { 'iron-sword': 1, coin: 5 }]);
		// It is not offered again and again.
		p.refused.length = 0;
		p.throws('coin', 5);
		p.runs(12);
		expect([p.refused, p.shown(), p.zone.have, lines(p.ground)]).toEqual([[], { coin: 5 }, { 'iron-sword': 1 }, []]);
	});

	it('takes back what was taken of a heap that was refused', () => {
		const p = play({ coin: 5 });
		p.joins();
		p.throws('coin', 5);
		p.runs(5, false);
		for (const { of } of [...p.game.drops.items]) p.game.lying.take(of!, (count) => p.pack.add('coin', count));
		tally.deed('sold', 'smith', () => p.pack.take('coin'));
		p.zone.at = { x: 500, z: 0, below: false };
		p.zone.been.length = 0;
		p.answers();
		expect(p.zone.have).toEqual({ coin: 4 });
		p.runs(3);
		expect([p.pack.count('coin'), p.shown(), lines(p.ground)]).toEqual([4, {}, []]);
	});
});

describe('arrows and torches', () => {
	it('an arrow is told where it sticks and not where it was shot, and is picked up again', () => {
		const p = play({ arrow: 3 });
		p.joins();
		const one = p.shoots();
		expect([p.pack.count(ARROW), p.zone.have]).toEqual([2, { arrow: 3 }]);
		p.runs(3);
		const [heap] = p.ground.all();
		expect(Math.hypot(heap.at[0] - one.at.x, heap.at[2] - one.at.z)).toBeLessThan(1.5);
		expect([p.zone.have, p.shown(), p.game.arrows.list]).toEqual([{ arrow: 2 }, { arrow: 1 }, [one]]);
		p.walks(one.at.x, one.at.z);
		p.runs(0.1);
		expect(p.game.lying.take(one.of!, (count) => p.pack.add(ARROW, count))).toBe(0);
		p.runs(0.5);
		expect([p.zone.have, p.shown(), lines(p.ground), p.refused]).toEqual([{ arrow: 3 }, {}, [], []]);
	});

	it('one that breaks is a broken one on the ground, and more than there is room to draw are all kept', () => {
		const p = play({ arrow: 70 });
		p.joins();
		const one = p.shoots();
		one.broken = true;
		p.runs(3);
		expect([p.zone.have, lines(p.ground)]).toEqual([{ arrow: 69 }, [{ [BROKEN]: 1 }]]);
		for (let i = 0; i < 60; i++) {
			p.shoots();
			p.runs(0.6);
		}
		p.runs(4);
		expect([p.zone.have, total(lines(p.ground)), p.refused]).toEqual([{ arrow: 9 }, { [BROKEN]: 1, arrow: 60 }, []]);
		expect(p.shown()).toEqual({ [BROKEN]: 1, arrow: 60 });
	});

	it('a torch that was thrown is told of as it lies, burns on for whoever threw it, and is unlit for all others', () => {
		const p = play({ [TORCH]: 2 });
		p.joins();
		const [of] = p.game.lying.lets([{ ref: TORCH, count: 1 }], () => p.pack.take(TORCH));
		const brand = p.game.brands.toss(new Vector3(0, 1, 0), new Vector3(0, 1, 0), new Vector3(1, 0, 0));
		brand.of = of;
		p.runs(6);
		expect([p.zone.have, lines(p.ground), p.shown()]).toEqual([{ [TORCH]: 1 }, [{ [TORCH]: 1 }], { [TORCH]: 1 }]);
		expect(p.game.brands.lying()).toEqual([brand]);
		const other = play({}, p.ground);
		other.walks(9, 9);
		other.joins();
		other.runs(1);
		expect([other.game.brands.all, other.game.drops.items.map(({ ref }) => ref)]).toEqual([[], [TORCH]]);
	});

	it('a torch is taken off the floor, or by somebody who is the player’s no more', () => {
		for (const by of ['player', 'foe'] as const) {
			const p = play({ [TORCH]: 2 });
			p.joins();
			const [of] = p.game.lying.lets([{ ref: TORCH, count: 1 }], () => p.pack.take(TORCH));
			const brand = p.game.brands.toss(new Vector3(0, 1, 0), new Vector3(0, 1, 0), new Vector3());
			brand.of = of;
			p.runs(6);
			if (by === 'player') expect(lifts(p.game, brand)).toBe(true);
			else {
				expect(p.game.lying.near(brand.of!, FAR)).toBe(false);
				expect(p.game.lying.leaves(brand.of!)).toBe(true);
				delete brand.of;
			}
			p.runs(1);
			expect([p.zone.have, lines(p.ground), p.refused, p.shown()]).toEqual([{ [TORCH]: by === 'player' ? 2 : 1 }, [], [], by === 'player' ? {} : { [TORCH]: 1 }]);
		}
	});
});

describe('what the zone may refuse later', () => {
	const young = (count = 5, ref: Ref = 'coin', own = false) => {
		const ground = new Ground();
		const other = new Held({ [ref]: count }, {}, ground);
		other.young = true;
		other.weighs(laid(1, [{ ref, count }], { heap: { at: [2, 0, 0], below: false, items: [{ ref, count }] } }));
		const p = play({}, ground);
		if (own) for (const heap of ground.heaps.values()) heap.whose = p.zone;
		p.zone.spare = 0;
		p.joins();
		p.runs(1);
		return p;
	};

	it('stays on the ground if it is of one who is new, and is not asked for again while the player stands on it', () => {
		const p = young();
		p.walks(2, 0);
		p.runs(20);
		expect([p.refused.length, p.shown(), p.zone.have, p.pack.count('coin')]).toEqual([1, { coin: 5 }, {}, 0]);
		expect(p.pack.news).toEqual([words('news.put_right')]);
		p.walks(9, 0);
		p.runs(1);
		p.zone.spare = 1e6;
		p.walks(2, 0);
		p.runs(2);
		expect([p.refused.length, p.shown(), p.zone.have, p.pack.count('coin')]).toEqual([1, {}, { coin: 5 }, 5]);
	});

	it('is not gathered over and over by an ally', () => {
		const p = young(3, 'potion', true);
		p.walks(9, 0);
		p.runs(3);
		[Enemy[5], Side[5]] = [{ at: new Vector3(2, 0, 0) } as never, 'ally'];
		for (let i = 0; i < 10; i++) {
			for (const { of } of gatherable(p.game)) gather(p.game, 5, of);
			p.runs(2);
		}
		[Enemy[5], Side[5]] = [undefined as never, undefined as never];
		expect([p.refused.length, p.shown(), p.zone.bags['ally 0'].potion ?? 0, bag(p.pack.kept, 'ally 0').count('potion')]).toEqual([1, { potion: 3 }, 0, 0]);
	});

	it('is shown as done for as long as it only waits its turn', () => {
		const p = play({ stone: 150 });
		p.joins();
		p.walks(9, 9);
		p.runs(0.1);
		for (let i = 0; i < 130; i++) {
			p.pack.take('stone');
			const [of] = p.game.lying.lets([{ ref: 'stone', count: 1 }], () => {});
			tally.heaps([of], [0, 0, 0], false);
		}
		p.answers();
		expect([p.zone.waits.length, p.zone.have.stone, p.pack.count('stone')]).toEqual([10, 30, 20]);
		p.runs(4);
		expect([p.zone.waits.length, p.zone.have.stone, p.pack.count('stone'), p.refused]).toEqual([0, 20, 20, []]);
	});
});

describe('a page older than the zone', () => {
	it('leaves out what it has no row of, and shows and takes what lies beside that', () => {
		for (const odd of ['sword-of-tomorrow', 'constructor', '__proto__']) expect(told(`9\t0\t0\t0\t0\t1\t0\t2\t1:${odd}:1:0::;2:coin:3:0::;3:iron-sword:1:0::${odd}`).items).toEqual(new Map([[2, { ref: 'coin', count: 3 }]]));
		const ground = new Ground();
		const items = new Map([['sword-of-tomorrow', 1], ['coin', 3]].map(([ref, count], i) => [i + 1, { ref, count } as Some]));
		ground.lays({ whose: new Held({}, {}, ground), page: 7, seq: 1, at: [2, 0, 0], below: false, young: false, items });
		ground.lays({ whose: new Held({}, {}, ground), page: 8, seq: 1, at: [3, 0, 0], below: false, young: false, items: new Map([[1, { ref: 'sword-of-tomorrow' as Ref, count: 1 }]]) });
		const p = play({}, ground);
		p.joins();
		p.runs(1);
		expect(p.shown()).toEqual({ coin: 3 });
		p.walks(2, 0);
		p.runs(2);
		expect([p.shown(), p.zone.have, p.refused]).toEqual([{}, { coin: 3 }, []]);
	});
});

describe('much in one place', () => {
	it('is drawn the nearest first, and the rest as one comes near', () => {
		const ground = new Ground();
		for (let i = 0; i < 40; i++) ground.lays({ whose: new Held({}, {}, ground), page: 7, seq: i, at: [i, 0, 0], below: false, young: false, items: new Map(Array.from({ length: 20 }, (_, n) => [n + 1, { ref: 'coin' as Ref, count: 1 }])) });
		const p = play({}, ground);
		p.walks(-5, 0);
		p.joins();
		const drawn = () => p.game.drops.items.map(({ of }) => of!.heap!.at.x);
		p.runs(1);
		expect([drawn().length, Math.max(...drawn())]).toEqual([140, 6]);
		p.walks(45, 0);
		p.runs(1);
		expect([drawn().length, Math.min(...drawn())]).toEqual([140, 33]);
		for (let x = 45; x > -5; x--) {
			p.walks(x, 5);
			p.runs(0.2);
			expect(drawn().length).toBeLessThanOrEqual(DRAWS + 30);
			if (x >= 0 && x < 40) expect(drawn().filter((at) => at === x).length).toBe(20);
		}
		expect([p.refused, lines(p.ground).length]).toEqual([[], 40]);
	});
});

it('what lies there for all is in no save, and what is the player’s alone is', () => {
	const p = play({ coin: 3, arrow: 2, [TORCH]: 2 });
	const each = () => {
		p.throws('coin', 1);
		p.shoots();
		const [of] = p.game.lying.lets([{ ref: TORCH, count: 1 }], () => p.pack.take(TORCH));
		p.game.brands.toss(new Vector3(0, 1, 0), new Vector3(0, 1, 0), new Vector3()).of = of;
		p.runs(6);
	};
	each();
	const mine = strewn(p.game);
	expect(mine.map(({ ref }) => ref)).toEqual(['coin', TORCH, ARROW]);
	p.joins();
	each();
	expect(p.shown()).toEqual({ coin: 2, arrow: 2, [TORCH]: 2 });
	expect(strewn(p.game).map(({ ref }) => ref)).toEqual(['coin', TORCH, ARROW]);
	p.throws('coin', 1);
	p.runs(0.1);
	expect(strewn(p.game).length, 'on its way').toBe(3);
});

it('what is thrown down without a line is all there after a reload', () => {
	const p = play({ coin: 7, arrow: 21 });
	p.throws('arrow', 20);
	p.throws('coin', 7);
	p.shoots();
	p.runs(0.1);
	const save = JSON.parse(JSON.stringify(strewn(p.game)));
	const q = play({});
	strews(q.game, () => 0, save);
	const count = (ref: Ref) => q.game.drops.items.filter((i) => i.ref === ref).reduce((n, i) => n + i.count, 0);
	expect([count(ARROW), count('coin'), q.game.arrows.list.length]).toEqual([20, 7, 1]);
	expect(strewn(q.game)).toHaveLength(save.length);
});

it('what lay upstairs in the valley waits for the floor there, is kept meanwhile, and lies on it then', () => {
	const p = play({ coin: 7, arrow: 1 });
	p.throws('coin', 7);
	p.shoots();
	p.runs(0.1);
	const [{ at }] = p.game.drops.items;
	at.y = 4;
	const sword = { x: 5, y: 3.6, z: 5 };
	// The first is back in their hand.
	for (let i = 0; i < 2; i++) p.game.lies.valley.dropped.push({ item: { item_ref: 'iron-sword', count: 1 }, body: { points: [{ at: sword }] } } as never);
	p.game.keeps.push((save) => void save.outside!.drops.push(...strewn(p.game, true)));
	const save = JSON.parse(JSON.stringify(keep(p.game).outside!.drops)) as ReturnType<typeof strewn>;
	expect(save.find(({ ref }) => ref === 'coin')!.at).toEqual({ x: at.x, y: 4, z: at.z });
	expect(save.find(({ ref }) => ref === 'iron-sword')!.at).toEqual(sword);
	expect(strewn(p.game).every((one) => !('y' in one.at)), 'nothing in the dungeon has a height').toBe(true);

	const loft = { ...(flat as object), ground: (_: unknown, __: number, y: number) => (y > 3 ? 3.5 : 0) } as never;
	const lies = { arrows: new Arrows(paint, loft, () => 0.5), drops: new Drops(loft) };
	const old = { ref: 'potion' as const, at: { x: 1, z: 1 } };
	let known = false;
	const all = relays(lies, () => 0, () => known, [...save, old]);
	expect([lies.drops.items.map(({ ref }) => ref), all.left()]).toEqual([['potion'], save]);
	known = true;
	all.run();
	all.run();
	expect([lies.drops.items.length + lies.arrows.list.length, all.left()]).toEqual([save.length + 1, []]);
	const high = (ref: Ref) => lies.drops.items.find((i) => i.ref === ref)!.at.y;
	expect([high('coin'), high('iron-sword'), high('potion')]).toEqual([3.8, 3.8, 0.3]);
});

it('a pile comes apart in a few, and in none where there are many of them', () => {
	const pile = { ref: ARROW, count: 20 } as const;
	expect(pieces([pile]).map(({ count }) => count)).toEqual([6, 7, 7]);
	expect(pieces([{ ref: ARROW, count: 2 }])).toHaveLength(2);
	expect(pieces(Array(9).fill(pile))).toEqual(Array(9).fill(pile));
});

it('an arrow of another’s that came down here is seen once, where the zone has it', () => {
	const ground = new Ground();
	const other = new Held({ arrow: 9 }, {}, ground);
	const p = play({}, ground);
	p.joins();
	const flown = new Arrows(paint, flat, () => 0.5);
	const [near, far, flies] = [[4, 0], [12, 0], [4, 1]].map(([x, z]) => flown.loose(new Vector3(x, 0, z), new Vector3(x, 0, z - 9), 1));
	for (const a of [near, far]) a.held = { holds: () => true };
	const items = [{ ref: ARROW as Ref, count: 1 }];
	other.weighs(laid(1, items, { heap: { at: [5, 0, 0], below: false, items } }));
	const [{ id }] = ground.all();
	p.game.lying.hears([ground.line(id, p.zone)]);
	p.runs(0.2);
	expect([p.game.arrows.list.length, p.game.lying.landed.length]).toEqual([1, 1]);
	lands(p.game.lying, flown, 0.1);
	expect([flown.list, p.game.lying.landed]).toEqual([[far, flies], []]);
	other.weighs(laid(2, items, { heap: { at: [30, 0, 0], below: false, items } }));
	p.game.lying.hears([ground.line(id + 1, p.zone)]);
	p.runs(0.2);
	for (let t = 0; t < 4; t++) lands(p.game.lying, t ? flown : null, 1);
	expect([flown.list, p.game.lying.landed], 'one that was not seen to fly is waited for no longer').toEqual([[far, flies], []]);
});

describe('stairs', () => {
	it('take along what still goes with the player, and leave what the zone was told of', () => {
		const p = play({ potion: 2 });
		p.joins('dungeon');
		p.throws('potion', 1);
		p.runs(6);
		expect(p.ground.all().length).toBe(1);
		const [told] = p.game.drops.items;
		const was = told.at.clone();
		p.stairs.on = true;
		p.throws('potion', 1);
		p.runs(6);
		expect([p.ground.all().length, p.pack.aloft.length]).toEqual([1, 1]);
		const flies = p.game.drops.items.find(({ of }) => !of!.heap)!;
		const at = flies.at.clone();
		const by = new Vector3(100, 0, 0);
		bring(p.game, () => true, by, () => null);
		expect(told.at).toEqual(was);
		expect(flies.at).toEqual(at.add(by));
		p.stairs.on = false;
		p.runs(1);
		expect(p.ground.all().map((h) => Math.abs(Math.round(h.at[0] / 100)))).toEqual([0, 1]);
		expect(p.refused).toEqual([]);
	});
});

describe('what others lay', () => {
	const beside = (has: Has = {}) => {
		const ground = new Ground();
		const other = new Held({ coin: 9, arrow: 9 }, {}, ground);
		return { other, p: play(has, ground) };
	};

	it('is seen once by who is near, is taken once, and mends who was too late', () => {
		const { other, p } = beside();
		other.weighs(laid(1, [{ ref: 'coin', count: 5 }], { heap: { at: [2, 0, 0], below: false, items: [{ ref: 'coin', count: 5 }] } }));
		p.joins();
		p.runs(1);
		expect(p.shown()).toEqual({ coin: 5 });
		const [{ id }] = p.ground.all();
		p.walks(2, 0);
		p.runs(1.5, false);
		expect([p.pack.count('coin'), p.shown()]).toEqual([5, {}]);
		expect(other.weighs(took(2, 'coin', 5, { id: String(id) }))).toBeNull();
		p.answers();
		expect([p.pack.count('coin'), p.pack.news.at(-1)]).toEqual([0, words('news.late')]);
		p.runs(1);
		expect([p.shown(), p.zone.have]).toEqual([{}, {}]);
	});

	it('of the valley and of the dungeon are apart', () => {
		const { other, p } = beside();
		const heap = { at: [2, 0, 0] as [number, number, number], below: true, items: [{ ref: 'coin' as Ref, count: 5 }] };
		other.weighs(laid(1, heap.items, { heap }));
		p.joins();
		p.runs(1);
		expect(p.shown()).toEqual({});
		p.parts();
		p.joins('dungeon');
		p.runs(1);
		expect(p.lies.dungeon.drops.items.length).toBe(1);
		p.parts();
		p.joins();
		p.runs(3);
		expect(p.shown()).toEqual({});
	});

	it('is not to be had while there is no line, and is there again after', () => {
		const { other, p } = beside();
		other.weighs(laid(1, [{ ref: 'coin', count: 5 }]));
		p.walks(9, 0);
		p.joins();
		p.runs(1);
		p.parts();
		p.walks(0, 0);
		p.runs(1);
		expect([p.pack.count('coin'), p.shown(), p.pack.news]).toEqual([0, { coin: 5 }, [words('online.apart')]]);
		p.walks(9, 0);
		p.joins();
		p.runs(4);
		expect(p.shown()).toEqual({ coin: 5 });
		p.walks(0, 0);
		p.runs(1);
		expect([p.zone.have, p.shown(), p.refused]).toEqual([{ coin: 5 }, {}, []]);
	});

	it('is seen by a guest, who cannot take it', () => {
		const { other, p } = beside();
		other.weighs(laid(1, [{ ref: 'coin', count: 5 }]));
		p.joins();
		vi.spyOn(tally, 'counts', 'get').mockReturnValue(false);
		p.runs(2, false);
		expect([p.pack.count('coin'), p.shown(), p.pack.news]).toEqual([0, { coin: 5 }, []]);
		p.parts();
		p.runs(1, false);
		expect(p.shown()).toEqual({});
		vi.restoreAllMocks();
	});

	it('is not for the player’s allies to gather, as what the player laid is', () => {
		const { other, p } = beside({ potion: 1 });
		other.weighs(laid(1, [{ ref: 'arrow', count: 1 }], { heap: { at: [3, 0, 0], below: false, items: [{ ref: 'arrow', count: 1 }] } }));
		p.joins();
		p.throws('potion', 1);
		p.runs(10);
		const all = gatherable(p.game);
		expect(all.map(({ of }) => ('ref' in of ? of.ref : ARROW))).toEqual(['potion']);
		[Enemy[5], Side[5]] = [{ at: new Vector3() } as never, 'ally'];
		gather(p.game, 5, all[0].of);
		p.runs(1);
		expect(bag(p.pack.kept, 'ally 0').count('potion')).toBeGreaterThan(0);
		expect([p.refused, p.zone.have, lines(p.ground).length]).toEqual([[], {}, 1]);
		[Enemy[5], Side[5]] = [undefined as never, undefined as never];
	});
});

it('what an ally who falls has no room for on their body lies about it for all, and the rest is on it', () => {
	const p = play();
	const theirs = bag(p.pack.kept, 'ally 0');
	theirs.grid.height = 12;
	for (const ref of ['vanguard-breastplate', 'iron-sword'] as Ref[]) while (theirs.fits(ref)) theirs.add(ref);
	for (const ref of ['vanguard-breastplate', 'iron-sword'] as Ref[]) p.zone.bags['ally 0'][ref] = (p.zone.bags['ally 0'][ref] ?? 0) + theirs.count(ref);
	tally.opens({ pack: p.pack, skills: new Skills() });
	const all = { ...p.zone.bags['ally 0'] };
	p.joins();
	const run = allies(p.game);
	const e = addEntity(p.game.ecs);
	for (const of of [Enemy, Body, Side, In]) addComponent(p.game.ecs, e, of);
	[Enemy[e], Body[e], Side[e], In[e]] = [{ at: new Vector3(4, 0, 4), fallen: true } as never, {} as never, 'ally', 'valley'];
	run(0.05, 0);
	p.runs(6);
	const body = total(Carries[e].grid.placed.map(({ item }) => ({ [item.item_ref]: item.count })));
	expect([p.refused, p.zone.bags['ally 0'], p.zone.have]).toEqual([[], {}, {}]);
	expect(p.ground.all().length).toBeGreaterThan(0);
	expect(total([body, ...lines(p.ground)])).toEqual(all);
});

describe('a page loaded anew', () => {
	it('has nothing twice and loses nothing, whether or not it had come down or been answered', () => {
		for (const flown of [0.1, 6]) for (const live of [true, false]) {
			const p = play({ 'iron-sword': 1, coin: 8 });
			p.joins();
			p.throws('iron-sword', 1, { wear: 5 });
			p.throws('coin', 8);
			p.runs(flown, live);
			const q = again(p);
			q.walks(9, 9);
			q.joins();
			q.runs(7);
			const has = total([q.zone.have, ...lines(q.ground)]);
			expect(has, `${flown} ${live}`).toEqual({ 'iron-sword': 1, coin: 8 });
			expect(q.refused).toEqual([]);
			const mine = { ...Object.fromEntries((['iron-sword', 'coin'] as Ref[]).map((ref) => [ref, q.pack.count(ref)])) };
			expect(Object.fromEntries(Object.entries(mine).filter(([, n]) => n))).toEqual(q.zone.have);
		}
	});

	it('knows what was taken since its save by what the sheet says it is like', () => {
		const sheet = { have: { 'iron-sword': 1 }, skills: {}, taken: [{ item: 'iron-sword', count: 1, wear: 4, sigil: 'sigil-of-the-edge' }, { item: 'potion', count: 3 }] };
		const { kept } = mend({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } }, {}, sheet, []);
		expect(kept.grids!.pack.placed.map(({ item }) => item)).toMatchObject([{ item_ref: 'iron-sword', wear: 4, sigil: 'sigil-of-the-edge' }]);
		expect(kept.grids!.pack.placed.length).toBe(1);
	});

	it('takes by the heap’s id what an earlier page laid', () => {
		const p = play({ potion: 1 });
		p.joins();
		p.throws('potion', 1);
		p.runs(5);
		for (const heap of p.ground.heaps.values()) heap.page = 3;
		const q = again(p);
		q.walks(9, 9);
		q.joins();
		q.runs(1);
		const [{ of }] = q.game.drops.items;
		expect([of!.heap!.page, q.game.lying.mine(of!)]).toEqual([3, true]);
		expect(PAGE).not.toBe(3);
		q.walks(of!.heap!.at.x, of!.heap!.at.z);
		q.runs(1);
		expect([q.zone.have, q.refused, lines(q.ground)]).toEqual([{ potion: 1 }, [], []]);
	});
});

it('whatever honest players do is allowed, and nothing is lost or made', () => {
	for (let run = 0; run < 12; run++) {
		let seed = run * 7919 + 1;
		const roll = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
		vi.spyOn(Math, 'random').mockImplementation(() => roll(1e6) / 1e6);
		const start = { coin: 60, potion: 6, arrow: 30, stone: 20 };
		let p = play(start);
		p.joins();
		let on = true;
		for (let i = 0; i < 60; i++) {
			const does = roll(9);
			const ref = (['coin', 'potion', 'stone'] as Ref[])[roll(3)];
			if (does < 2 && p.pack.count(ref)) p.throws(ref, 1 + roll(p.pack.count(ref)));
			else if (does === 2 && p.pack.count(ARROW)) p.shoots();
			else if (does < 6) p.walks(p.feet.x + roll(9) - 4, p.feet.z + roll(9) - 4);
			else if (does === 6) {
				for (const a of p.game.arrows.list.filter((a) => p.game.arrows.frees(a) && Math.hypot(a.at.x - p.feet.x, a.at.z - p.feet.z) < 2.3)) {
					const left = a.of ? p.game.lying.take(a.of, (n) => p.pack.add(ARROW, n)) : p.pack.add(ARROW);
					if (left === 0) p.game.arrows.take(a);
				}
			} else if (does === 7 && !roll(3)) {
				if (on) p.parts();
				else p.joins();
				on = !on;
			}
			if (i === 30 && !p.game.drops.items.some(({ of }) => !of) && !p.game.arrows.list.some(({ of }) => !of)) {
				const { x, z } = p.feet;
				const refused = p.refused;
				p = again(p);
				p.refused.push(...refused);
				p.walks(x, z);
				p.joins();
				on = true;
			}
			p.runs(0.1 + roll(20) / 10, on && roll(3) > 0);
		}
		if (!on) p.joins();
		p.runs(14);
		expect(p.refused, `run ${run}`).toEqual([]);
		const own = p.game.drops.items.filter(({ of }) => !of).map(({ ref, count }) => ({ [ref]: count }));
		const shot = p.game.arrows.list.filter(({ of }) => !of).map(() => ({ arrow: 1 }));
		expect(total([p.zone.have, ...lines(p.ground), ...own, ...shot]), `run ${run}`).toEqual(start);
		for (const ref of Object.keys(start) as Ref[]) expect(p.pack.count(ref), `${run} ${ref}`).toBe(p.zone.have[ref] ?? 0);
		vi.restoreAllMocks();
	}
});

describe('what was laid where the zone knows of no place, and is refused', () => {
	const coins = (p: Play) => [p.pack.count('coin'), p.zone.have.coin ?? 0, p.shown().coin ?? 0];
	/** One who has thrown so many down with no line, when the zone has only 10 of the 30. */
	const thrown = (count: number, traded = true) => {
		const p = play({ coin: 30 });
		p.joins();
		if (traded) {
			tally.trades({ table: 2, gave: [{ ref: 'coin', count: 20 }], got: [] });
			p.zone.deals = [{ table: 2, gave: [{ item: 'coin', count: 20 }], got: [] }];
		}
		p.zone.have = { coin: 10 };
		p.parts();
		p.throws('coin', count);
		p.runs(4, false);
		expect(coins(p)).toEqual([30 - count, 10, count]);
		p.walks(30, 30);
		return p;
	};
	/** The player walks over all that lies there. */
	const gathers = (p: Play, live = true) => {
		for (let i = 0; i < 9 && p.game.drops.items.length; i++) {
			const [{ at }] = p.game.drops.items;
			p.walks(at.x, at.z);
			p.runs(1, live);
		}
		p.walks(60, 60);
		if (live) p.runs(1);
	};
	const reloaded = (p: Play): Play => {
		const { kept, over, owes } = p.saved();
		const drops = JSON.parse(JSON.stringify(strewn(p.game, true)));
		const right = mend(kept, {}, p.zone.sheet, JSON.parse(JSON.stringify(owes)), over, { deal: tally.dealt, settled: tally.settled }, () => listed(drops));
		const next = play({}, p.ground, { zone: p.zone, kept: right.kept, over: right.over, owes: JSON.parse(JSON.stringify(owes)) });
		tally.opens({ pack: next.pack, skills: new Skills() }, owes, {}, { settled: right.settled });
		strews(next.game, () => 0, drops);
		next.walks(30, 30);
		return next;
	};

	for (const traded of [true, false])
		for (const [when, loads] of Object.entries({ 'the same page': (p: Play) => p, 'a page loaded anew': reloaded }))
			it(`goes from there, ${traded ? 'after a trade' : 'without a trade'}, on ${when}`, () => {
				const p = loads(thrown(20, traded));
				p.joins();
				p.runs(1);
				gathers(p);
				expect([coins(p), p.refused.length, p.pack.news.length > 0]).toEqual([[10, 10, 0], 1, true]);
			});

	it('is used up where it was taken up before that was heard, all or some of it', () => {
		for (const all of [true, false]) {
			const p = thrown(20);
			p.joins();
			const [{ at }] = p.game.drops.items;
			if (all) gathers(p, false);
			else {
				p.walks(at.x, at.z);
				p.runs(1, false);
				p.walks(60, 60);
			}
			p.runs(2);
			gathers(p);
			expect([coins(p), p.refused.length]).toEqual([[10, 10, 0], 1]);
		}
	});

	it('is no more than was found again, where something else was done between', () => {
		const p = thrown(20, false);
		tally.deed('moved', '', () => p.pack.add('potion', 1), { kind: 'prop', id: 'x', most: { potion: 1 } });
		gathers(p, false);
		tally.tick(1);
		const kinds = tally.owes().map(({ kind }) => kind);
		p.joins();
		p.runs(2);
		expect([kinds, coins(p), p.refused.length]).toEqual([['laid', 'moved', 'found'], [10, 10, 0], 1]);
	});

	it('is told of as never laid where it was taken up before there was a line', () => {
		const p = thrown(20, false);
		gathers(p, false);
		tally.tick(1);
		expect(tally.owes()).toEqual([]);
		p.throws('coin', 20);
		p.walks(30, 30);
		p.runs(4, false);
		tally.tick(1);
		p.walks(60, 60);
		p.pack.add('coin', 5);
		tally.tick(1);
		expect(tally.owes().flatMap(({ changes }) => changes), 'nothing else found is that').toEqual([['coin', -20], ['coin', 5]]);
	});

	it('goes though the line was lost before the no was heard, on the same page or another', () => {
		for (const loads of [(p: Play) => p, reloaded]) {
			const p = thrown(20);
			p.joins();
			expect(p.zone.answers(p.wire.splice(0)).some(({ refused }) => refused.length)).toBe(true);
			p.parts();
			const q = loads(p);
			q.joins();
			q.runs(1);
			gathers(q);
			expect(coins(q)).toEqual([10, 10, 0]);
		}
	});

	it('stays where the zone has it as laid, whether that was heard or not', () => {
		for (const heard of [true, false]) {
			const p = thrown(8, false);
			p.zone.have = { coin: 30 };
			p.joins();
			if (heard) p.answers();
			else p.zone.answers(p.wire.splice(0));
			p.parts();
			p.joins();
			p.runs(1);
			expect(coins(p)).toEqual([22, 22, 8]);
			gathers(p);
			expect(coins(p)).toEqual([30, 30, 0]);
		}
	});

	it('comes back as it is, with all that was told of at once', () => {
		const p = play({ [STARTS]: 1, coin: 30 });
		p.joins();
		p.parts();
		p.zone.have = { [STARTS]: 1, coin: 10 };
		p.throws(STARTS, 1, { wear: 7, sigil: 'sigil-of-the-edge' });
		p.throws('coin', 20);
		p.runs(4, false);
		p.joins();
		p.runs(1);
		expect([p.refused.length, p.shown(), p.zone.have]).toEqual([1, {}, { [STARTS]: 1, coin: 10 }]);
		expect(p.pack.grid.placed.map(({ item }) => item)).toContainEqual(expect.objectContaining({ item_ref: STARTS, wear: 7, sigil: 'sigil-of-the-edge' }));
	});

	it('leaves nothing behind wherever it was put', () => {
		const ways: Record<string, [ref: Ref, does: (p: Play) => void]> = {
			'an arrow that was shot': [ARROW, (p) => void p.shoots()],
			'a torch that was thrown': [TORCH, (p) => {
				p.game.lying.lets([{ ref: TORCH, count: 1 }], () => p.pack.take(TORCH));
				p.game.brands.toss(new Vector3(0, 1, 0), new Vector3(0, 1, 0), new Vector3()).pile = p.game.lying.pile;
			}],
			'a sword let go of': [STARTS, (p) => {
				const pile = tally.calls();
				tally.deed('laid', '', () => p.pack.take(STARTS), undefined, pile);
				p.lies.valley.dropped.push({ item: { item_ref: STARTS, count: 1, wear: 0, tier: 0 }, pile, mesh: { removeFromParent() {}, material: { dispose() {} } } } as never);
			}],
			'the dead': ['potion', (p) => {
				const body = new Pack({ grids: { pack: { width: 5, height: 4, placed: [] } }, worn: { by_slot: {} } });
				Carries[99] = body;
				body.pile = tally.calls();
				tally.deed('laid', '', () => p.pack.give(p.pack.grid.placed[0], body), undefined, body.pile);
			}],
			'the bag of an ally': ['potion', (p) => void p.pack.give(p.pack.grid.placed[0], bag(p.pack.kept, 'ally 0'))],
			'the bag of a horse': ['potion', (p) => void p.pack.give(p.pack.grid.placed[0], bag(p.pack.kept, 'saddle:0'))],
			'a shelf': ['potion', () => void tally.shelves({ house: 'h', put: { into: 1, slot: 0 } } as never, 'potion', () => {})],
			'a shop': ['potion', (p) => tally.deed('sold', 'smith', () => {
				p.pack.take('potion');
				p.pack.add('coin', 9);
			})],
		};
		for (const [where, [ref, does]] of Object.entries(ways)) {
			const p = play({ [ref]: 1 });
			p.joins();
			p.parts();
			p.zone.have = {};
			does(p);
			p.runs(4, false);
			tally.tick(1);
			p.joins();
			p.runs(1);
			const lies = Object.values(p.lies).flatMap(({ dropped }) => dropped as unknown[]);
			expect([p.refused.length, p.pack.grid.placed, bag(p.pack.kept, 'ally 0').grid.placed, bag(p.pack.kept, 'saddle:0').grid.placed.filter(({ item }) => item.item_ref === ref), p.shown(), lies, Carries[99]?.grid.placed ?? [], p.zone.have], where).toEqual([1, [], [], [], {}, [], [], {}]);
			delete Carries[99];
		}
	});

	/** One who threw 20 of 30 down with no line, has them again and spends all, while the zone has yet to refuse that heap. */
	const spends = (kind: 'sold' | 'bought', no: boolean) => {
		const p = thrown(20, false);
		p.joins();
		gathers(p, false);
		tally.deed(kind, 'smith', () => {
			while (p.pack.take('coin'));
		});
		const weighs = p.zone.weighs.bind(p.zone);
		let given = 0;
		p.zone.weighs = (deed) => {
			const news = deed.seq > (p.zone.acks.get(deed.page) ?? 0);
			if (news && deed.kind === kind && deed.by === 'smith' && no) {
				p.zone.acks.set(deed.page, deed.seq);
				return 'no';
			}
			const why = weighs(deed);
			if (news && !why && deed.by === 'smith') given -= deed.changes[0][1];
			return why;
		};
		return { p, given: () => given };
	};

	for (const [when, loads] of Object.entries({ 'the same page': (p: Play) => p, 'a page loaded anew': reloaded }))
		it.each(['sold', 'bought'] as const)(`has no more than is theirs where what they %s with it is refused, on ${when}`, (kind) => {
			const was = spends(kind, true).p;
			const p = loads(was);
			if (p !== was) p.joins();
			p.runs(3);
			expect(coins(p)).toEqual([10, 10, 0]);
			tally.deed('found', '', () => p.pack.add('coin', 4));
			p.runs(3);
			expect(coins(p), 'what comes later is let alone').toEqual([14, 14, 0]);
		});

	it.each(['sold', 'bought'] as const)('keeps what is found after what they %s with it was accepted', (kind) => {
		const { p, given } = spends(kind, false);
		p.runs(3);
		const [had] = coins(p);
		expect([had, given() > 0]).toEqual([0, true]);
		tally.deed('found', '', () => p.pack.add('coin', 25));
		p.runs(3);
		expect(coins(p)).toEqual([25, 25, 0]);
	});

	it('is known in a save by what it is called', () => {
		const p = thrown(20);
		p.lies.dungeon.arrows.lay({ x: 0, z: 0 }, false, 0, undefined, 'a');
		const all = [...strewn(p.game), ...strewn({ ...p.lies.dungeon })];
		expect(all.map(({ pile }) => typeof pile)).toEqual(all.map(() => 'string'));
		const q = play();
		strews(q.game, () => 0, all);
		expect(strewn(q.game).map(({ pile }) => pile).sort()).toEqual(all.map(({ pile }) => pile).sort());
		expect(lifted(undefined, () => 3)).toBe(3);
	});
});
