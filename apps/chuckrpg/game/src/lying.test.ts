import { readFileSync } from 'node:fs';
import { addComponent, addEntity, createWorld } from 'bitecs';
import { Matrix4, Object3D, Scene, Texture, Vector3 } from 'three';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { bag } from './ally';
import { Arrows } from './arrows';
import { Asked } from './asked';
import { Brands } from './brands';
import { Body, Carries, Enemy, In, Side, type Game } from './game';
import { TOKEN } from './bounty';
import { Drops, LIES, MOST, SINKS, STAYS, out, pieces } from './loot';
import { DRAWS, Lying, lands, relays, strewn, strews, told } from './lying';
import { ARROW, BROKEN, Pack, STARTS, TORCH, own, type Ref, type Some } from './pack';
import { surface } from './psx';
import { keep } from './save';
import { DEED } from './saddle';
import { Skills } from './skill';
import { allies, gather, gatherable } from './systems/allies';
import { falls } from './systems/loot';
import { bring } from './systems/stairs';
import { lifts } from './systems/torch';
import { listed, strays } from './strays';
import { PAGE, lays, lifted, mend, tally, type Deed, type Own } from './tally';
import { words } from './words';
import { GROUND, Ground, Held } from './zone.fixture';

vi.mock('./systems/foes', async (real) => ({ ...(await real<object>()), home: () => 'ally 0', called: () => false }));

const flat = { struck: () => null, ground: () => 0, collide: () => {} } as never;
const paint = surface({ map: new Texture() });
const FAR = { x: 9, z: 9 };
type Has = Partial<Record<string, number>>;
type Place = 'valley' | 'dungeon';

/** One who plays with the page's own functions, and the zone at the other end of a line that is answered when a test says so. */
function play(has: Has = {}, ground = new Ground(), resumes?: { zone: Held; kept: Pack['kept']; over: Some[]; owes: Deed[]; drops?: ReturnType<typeof strewn> }) {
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
		...lies.valley, pack, feet, lies, seed: 1, me: { yaw: 0, pitch: 0 }, outside: true, others: [] as { x: number; z: number; name: string }[], dropped: [], ecs: createWorld(), realm: { in: false }, stage: { camera: new Object3D() },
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
	strews(game, () => 0, resumes?.drops);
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

	it.each([['valley', false], ['dungeon', false], ['dungeon', true]] as const)('lies there for all once the line is back soon (%s, by a door: %s)', (place, door) => {
		const p = play({ arrow: 1, potion: 2, [TORCH]: 1 });
		p.joins(door ? 'valley' : place);
		p.parts();
		p.goes(place);
		p.throws('potion', 2);
		p.shoots();
		const [of] = p.game.lying.lets([{ ref: TORCH, count: 1 }], () => p.pack.take(TORCH));
		p.game.brands.toss(new Vector3(0, 1, 0), new Vector3(0, 1, 0), new Vector3()).of = of;
		p.runs(0.4, false);
		expect([p.zone.have, p.pack.aloft.length]).toEqual([{ arrow: 1, potion: 2, [TORCH]: 1 }, 4]);
		p.joins(place);
		p.runs(6);
		expect([p.zone.have, total(lines(p.ground)), p.pack.aloft, p.refused]).toEqual([{}, { arrow: 1, potion: 2, [TORCH]: 1 }, [], []]);
		expect(p.shown()).toEqual({ arrow: 1, potion: 2, [TORCH]: 1 });
	});

	it('is had once where the page is closed before the line is back, however soon or late', () => {
		for (const seconds of [0.1, 3, 12]) {
			const p = play({ arrow: 21, coin: 7, potion: 3 });
			p.joins();
			p.parts();
			p.throws('arrow', 20);
			p.throws('coin', 7);
			p.throws('potion', 2);
			p.shoots();
			p.runs(seconds, false);
			const drops = JSON.parse(JSON.stringify(strewn(p.game)));
			const { kept, over, owes } = p.saved();
			const right = mend(kept, {}, p.zone.sheet, owes, over, {}, () => listed(drops));
			const q = play({}, p.ground, { zone: p.zone, kept: right.kept, over: right.over, owes, drops });
			q.joins();
			q.runs(8);
			const seen = q.shown();
			expect(['arrow', 'coin', 'potion'].map((ref) => q.pack.count(ref as Ref) + (seen[ref] ?? 0)), `${seconds} s`).toEqual([21, 7, 3]);
			const has = total([q.zone.have, ...lines(q.ground)]);
			expect([(has.arrow ?? 0) <= 21, (has.coin ?? 0) <= 7, (has.potion ?? 0) <= 3, q.refused], `${seconds} s`).toEqual([true, true, true, []]);
		}
	});

	it('is the player’s own where the line stays away', () => {
		const p = play({ potion: 3 });
		p.throws('potion', 2);
		p.runs(3);
		expect([p.shown(), p.pack.aloft.length]).toEqual([{ potion: 2 }, 2]);
		p.runs(9);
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
		p.runs(12);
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
	p.runs(12);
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
	p.runs(12);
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

describe('what has lain there for half an hour', () => {
	const refs = (of: Pick<Drops, 'items'>) => of.items.map(({ ref }) => ref);
	const by = (drops: Drops, seconds: number, at = { x: 50, y: 0, z: 0 }) => {
		for (let t = 0; t < seconds; t++) drops.update(1, at);
	};

	it('is gone after as long as in the zone, but for what stays there too', () => {
		const zone = readFileSync(new URL('../zone/src/heaps.rs', import.meta.url), 'utf8');
		expect(zone).toContain(`LIES_MS: i64 = ${LIES / 60} * 60 * 1000;`);
		expect(GROUND.lasts).toBe(LIES * 1000);
		expect([...STAYS]).toEqual([DEED, TOKEN]);
		expect(zone).toContain(`STAYS: [&str; ${STAYS.size}] = [${[...STAYS].map((s) => `"${s}"`).join(', ')}];`);
	});

	it('sinks away for the player alone, and not from under their hand', () => {
		const drops = new Drops(flat);
		for (const ref of ['coin', DEED, TOKEN] as const) drops.lay(ref, { x: 0, z: 0 });
		by(drops, LIES - SINKS);
		expect(drops.items.map(drops.sunk, drops)).toEqual([0, 0, 0]);
		by(drops, 1);
		expect(drops.items.map(drops.sunk, drops)).toEqual([1 / SINKS, 0, 0]);
		const [coin] = drops.items;
		drops.update(0.01, { x: 1, y: 0, z: 0 }, () => false);
		expect(drops.sunk(coin)).toBe(0);
		by(drops, SINKS);
		expect(refs(drops)).toEqual([DEED, TOKEN]);
		by(drops, 5 * LIES);
		expect(refs(drops)).toEqual([DEED, TOKEN]);
		drops.spill({ x: 0, z: 0 }, 1, [{ ref: 'coin', count: 99 }]);
		expect([refs(drops).slice(0, 3), drops.items.length]).toEqual([[DEED, TOKEN, 'coin'], MOST + 2]);
	});

	it('goes on counting after a reload and while the player is elsewhere, and an old save begins to count', () => {
		const p = play({});
		p.game.drops.lay('coin', { x: 0, z: 0 });
		by(p.game.drops, 1000);
		const save = JSON.parse(JSON.stringify(strewn(p.game)));
		expect(save[0].lain).toBe(1000);
		const old = { ref: 'potion' as const, at: { x: 1, z: 1 } };
		const valley = new Drops(flat);
		const dungeon = new Drops(flat, valley.clock);
		const lie = (drops: Drops) => ({ arrows: p.game.arrows, brands: p.game.brands, drops });
		let known = false;
		const waits = relays(lie(valley), () => 0, () => known, [...save, old].map((one) => ({ ...one, at: { ...one.at, y: 4 } })));
		strews(lie(valley), () => 0, [...save, old]);
		by(dungeon, 500);
		expect(strewn(lie(valley)).map(({ lain }) => lain)).toEqual([1500, 500]);
		expect(waits.left().map(({ lain }) => lain)).toEqual([1500, 500]);
		known = true;
		waits.run();
		by(dungeon, LIES - 500);
		by(valley, 1);
		expect(refs(valley)).toEqual([]);
	});

	it('is laid once where it waited for its floor, as old as it is by then', () => {
		const p = play({});
		const at = (x: number) => ({ x, y: 4, z: 0 });
		const save = [{ ref: 'coin' as const, lain: 100, at: at(0) }, { ref: 'potion' as const, lain: 200, at: at(9) }];
		let known = -1;
		const waits = relays(p.game, () => 4, ({ x }) => x <= known, save);
		const has = () => [strewn(p.game), waits.left()].map((all) => all.map(({ ref, lain }) => [ref, lain]));
		by(p.game.drops, 10);
		known = 0;
		waits.run();
		expect(has()).toEqual([[['coin', 110]], [['potion', 210]]]);
		by(p.game.drops, 10);
		waits.run();
		expect(has()).toEqual([[['coin', 120]], [['potion', 220]]]);
		known = 9;
		for (let i = 0; i < 3; i++) {
			waits.run();
			by(p.game.drops, 1);
		}
		expect(has()).toEqual([[['coin', 123], ['potion', 223]], []]);
	});

	it('goes in a trade from where it waits for its floor, and the rest is as old as it was', () => {
		const p = play({});
		const at = { x: 0, y: 4, z: 0 };
		const waits = relays(p.game, () => 4, () => false, [{ ref: 'iron-sword', wear: 5, lain: 100, at }, { ref: 'potion', count: 3, lain: 200, at }]);
		p.game.lies.valley.lain = waits.waits;
		by(p.game.drops, 10);
		for (const { some, be } of strays(p.game, [])) be(some.ref === 'potion' ? { ...some, count: 1 } : null);
		expect(waits.left()).toMatchObject([{ ref: 'potion', count: 1, lain: 210 }]);
		expect(waits.left()).toHaveLength(1);
	});

	it('is not what was given in a trade, where its time ran out elsewhere or before its floor was there', () => {
		const p = play({ 'iron-sword': 1 });
		const clock = { now: 0 };
		const [barrow, valley] = [new Drops(flat, clock), new Drops(flat, clock)];
		for (const drops of [barrow, valley]) drops.lay('iron-sword', { x: 0, z: 0 });
		const waits = relays({ arrows: p.game.arrows, drops: valley }, () => 4, () => false, [{ ref: 'iron-sword', at: { x: 0, y: 4, z: 0 } }]);
		Object.assign(p.game.lies.valley, { drops: valley, lain: waits.waits });
		p.game.lies.dungeon.drops = barrow;
		const swords = () => strays(p.game, []).filter(({ some }) => some.ref === 'iron-sword').length;
		by(barrow, LIES - 1, { x: 50, y: 0, z: 0 });
		expect([swords(), waits.left().length, strewn({ ...p.game, drops: valley }).length]).toEqual([3, 1, 1]);
		const held = waits.waits();
		by(barrow, 1);
		expect(refs(valley), 'nobody was there to see it go').toEqual(['iron-sword']);
		expect([swords(), waits.left().length, strewn({ ...p.game, drops: valley }).length]).toEqual([0, 0, 0]);
		expect(waits.waits(), 'the list a trade may hold on to').toBe(held);
		expect(listed([{ ref: 'iron-sword', lain: LIES, at: { x: 0, z: 0 } }, { ref: DEED, lain: LIES, at: { x: 0, z: 0 } }]).map(({ some }) => some.ref)).toEqual([DEED]);
	});

	it('has no end for an arrow by itself, wherever it waits, though a bundle has', () => {
		const p = play({});
		const at = { x: 0, y: 4, z: 0 };
		let known = false;
		const waits = relays(p.game, () => 4, () => known, [{ ref: ARROW, at }, { ref: BROKEN, at }, { ref: ARROW, count: 3, at }]);
		by(p.game.drops, 2 * LIES);
		expect(waits.left().map(({ ref }) => ref)).toEqual([ARROW, BROKEN]);
		expect(listed(waits.left())).toHaveLength(2);
		known = true;
		waits.run();
		expect([p.game.arrows.list.map(({ broken }) => broken), waits.left()]).toEqual([[false, true], []]);
	});

	it('has no end for an arrow by itself that was thrown down, before a reload as after it', () => {
		const p = play({});
		const { drops } = p.game;
		drops.spill({ x: 0, z: 0 }, 1, [{ ref: ARROW, count: 1 }]);
		drops.lay(BROKEN, { x: 0, z: 0 });
		drops.lay(ARROW, { x: 0, z: 0 }, undefined, undefined, undefined, undefined, 3);
		by(drops, 2 * LIES);
		expect([refs(drops), strays(p.game, []).length]).toEqual([[ARROW, BROKEN], 2]);
		const [again, save] = [play({}), JSON.parse(JSON.stringify(strewn(p.game)))];
		strews(again.game, () => 0, save);
		by(again.game.drops, 2 * LIES);
		expect(again.game.arrows.list).toHaveLength(2);
	});

	it('is as old after a reload as before it, to less than a second', () => {
		let save: ReturnType<typeof strewn> = [{ ref: 'coin', at: { x: 0, z: 0 } }];
		const loads = () => {
			const p = play({});
			strews(p.game, () => 0, JSON.parse(JSON.stringify(save)));
			return p.game;
		};
		for (let i = 0; i < 100; i++) {
			const game = loads();
			game.drops.update(0.4, { x: 50, y: 0, z: 0 });
			save = strewn(game);
		}
		expect(save[0].lain).toBeCloseTo(40);
		save = [{ ...save[0], lain: LIES - 0.4 }];
		const { drops } = loads();
		drops.update(0.3, { x: 50, y: 0, z: 0 });
		expect(refs(drops)).toEqual(['coin']);
		drops.update(0.2, { x: 50, y: 0, z: 0 });
		expect(refs(drops)).toEqual([]);
	});

	it('begins to count once it is no more on its way to the zone, however long that took', () => {
		const p = play({ potion: 1 });
		p.joins();
		const deal = vi.spyOn(tally, 'dealt', 'get').mockReturnValue({} as never);
		p.throws('potion');
		p.runs(1);
		by(p.game.drops, LIES);
		expect(p.shown()).toEqual({ potion: 1 });
		deal.mockRestore();
		p.parts();
		p.runs(20, false);
		expect(p.shown()).toEqual({ potion: 1 });
		expect(strewn(p.game)).toMatchObject([{ ref: 'potion' }]);
		expect(strewn(p.game)[0].lain).toBeLessThan(30);
	});

	it.each([0, 0.3, 1])('is not to be had once its time ran out while the player was elsewhere, though they come back %d m from it', (x) => {
		const dungeon = new Drops(flat);
		const valley = new Drops(flat, dungeon.clock);
		for (const ref of ['coin', DEED] as const) dungeon.lay(ref, { x: 0, z: 0 });
		by(dungeon, 5);
		by(valley, LIES - 4);
		const had: string[] = [];
		for (let i = 0; i < 60; i++) dungeon.update(1 / 60, { x, y: 0, z: 0 }, (ref) => !!had.push(ref));
		expect([had, refs(dungeon)]).toEqual([[DEED], []]);
	});

	it('sinks once the zone says it is gone, and is not to be had then, but for what stays in the same heap', () => {
		const ground = new Ground();
		const ann = play({ coin: 5, [DEED]: 1 }, ground);
		ann.joins();
		ann.throws('coin', 5);
		ann.throws(DEED);
		ann.runs(6);
		ann.walks(9, 9);
		ann.runs(1);
		const two = (p: Play) => [...p.game.drops.items].sort((a, b) => a.ref.localeCompare(b.ref));
		expect(ann.shown()).toEqual({ coin: 5, [DEED]: 1 });
		vi.setSystemTime(Date.now() + LIES * 1000);
		ann.game.lying.hears([...ground.heaps.keys()].map((id) => ground.line(id, ann.zone)));
		ann.runs(SINKS / 2);
		expect(two(ann).map((i) => [i.ref, !!i.barred, ann.game.drops.sunk(i) > 0])).toEqual([...Array(two(ann).length - 1).fill(['coin', true, true]), [DEED, false, false]]);
		expect(strewn(ann.game)).toEqual([]);
		ann.runs(SINKS);
		expect(ann.shown()).toEqual({ [DEED]: 1 });
	});

	it('is given back, and not lost, where as many deeds lie as the zone holds of one player', () => {
		const p = play({ [DEED]: 61 });
		p.joins();
		for (let i = 0; i < 61; i++) {
			p.throws(DEED);
			p.runs(4);
		}
		expect([p.ground.all().length, p.refused.length]).toEqual([GROUND.most[0], 1]);
		const had = p.pack.count(DEED) + p.game.drops.items.filter((i) => !i.of && i.ref === DEED).length;
		expect([p.zone.have[DEED], had]).toEqual([1, 1]);
	});

	it('vanishes at once where somebody else may have taken it, and sinks beside them once its time is up', () => {
		for (const [near, lain, left] of [[5, 0, 0], [5, LIES, 1], [8, 0, 1], [60, 0, 1]]) {
			const ground = new Ground();
			const other = new Held({ coin: 5 }, {}, ground);
			const p = play({}, ground);
			const items = [{ ref: 'coin' as Ref, count: 5 }];
			other.weighs(laid(1, items, { heap: { at: [9, 0, 0], below: false, items } }));
			p.joins();
			p.runs(1);
			expect(p.shown()).toEqual({ coin: 5 });
			p.game.others = [{ id: 2, x: 9 + near, y: 0, z: 0, name: 'Bob', dead: false }];
			const [{ id }] = ground.all();
			vi.setSystemTime(Date.now() + lain * 1000);
			ground.heaps.delete(id);
			p.game.lying.hears([ground.line(id, p.zone)]);
			p.runs(0.2);
			expect(p.game.drops.items.map((i) => [i.barred, p.game.drops.sunk(i) > 0])).toEqual(Array(left).fill([true, true]));
		}
	});

	/** Five coins that somebody laid 9 m off, with the player near enough to reach them or not, and how the zone's word that they are gone comes to the player. */
	const others = (near = true) => {
		const ground = new Ground();
		const p = play({}, ground);
		const items = [{ ref: 'coin' as Ref, count: 5 }];
		new Held({ coin: 5 }, {}, ground).weighs(laid(1, items, { heap: { at: [9, 0, 0], below: false, items } }));
		if (near) p.walks(5, 0);
		p.joins();
		p.runs(1);
		const [{ id }] = ground.all();
		const ends = () => {
			ground.heaps.delete(id);
			p.game.lying.hears([ground.line(id, p.zone)]);
		};
		const is = () => p.game.drops.items.map((i) => [i.count, !!i.barred, !i.of]);
		return { p, ends, is, takes: (room: number) => p.game.lying.take(p.game.drops.items[0].of!, (count) => Math.max(0, count - room)) };
	};

	it('sinks where the player took only some of it, and goes at once where they took the last', () => {
		for (const [rooms, left] of [[[2], 3], [[0], 5], [[2, 1], 2], [[5], 0], [[2, 3], 0]] as const) {
			for (const answered of [true, false]) {
				const { p, ends, is, takes } = others();
				for (const room of rooms) takes(room);
				if (answered) p.answers();
				ends();
				p.runs(0.2, false);
				expect(is(), `${rooms} ${answered}`).toEqual(left ? [[left, true, true]] : []);
				p.runs(SINKS, false);
				expect(is()).toEqual([]);
			}
		}
	});

	it('sinks where the player was refused all of it', () => {
		const { p, ends, is, takes } = others(false);
		takes(5);
		p.runs(1);
		expect([p.refused.length, is()]).toEqual([1, [[5, false, false]]]);
		ends();
		p.runs(0.2);
		expect(is()).toEqual([[5, true, true]]);
	});

	it('is nothing that a trade could take from the player while it sinks', () => {
		const { p, ends, is } = others();
		ends();
		p.runs(0.2);
		expect([is(), strays(p.game, [])]).toEqual([[[5, true, true]], []]);
	});

	it('neither counts nor makes room among what lies there for the player alone while it sinks, nor does an ally gather it', () => {
		const { p, ends } = others();
		const { drops } = p.game;
		for (let i = 0; i < MOST; i++) drops.lay('potion', { x: 30, z: 0 });
		ends();
		p.runs(0.2);
		drops.spill({ x: 30, z: 0 }, 1, [{ ref: 'egg', count: 1 }]);
		expect(p.shown()).toEqual({ coin: 5, potion: MOST - 1, egg: 1 });
		[Enemy[5], Side[5]] = [{ at: new Vector3(9, 0, 0) } as never, 'ally'];
		gather(p.game, 5, drops.items.find(({ ref }) => ref === 'coin')!);
		[Enemy[5], Side[5]] = [undefined as never, undefined as never];
		expect([p.shown().coin, bag(p.pack.kept, 'ally 0').count('coin')]).toEqual([5, 0]);
	});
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
		p.runs(12, false);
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
		strews(next.game, () => 0, drops);
		tally.opens({ pack: next.pack, skills: new Skills() }, owes, {}, { settled: right.settled });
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

	it.each([true, false])('is not had again where it went in its time before that was heard (after a trade: %s)', (traded) => {
		const p = thrown(20, traded);
		for (let t = 0; t <= LIES; t++) p.game.drops.update(1, { x: 60, y: 0, z: 60 });
		expect(p.shown()).toEqual({});
		p.joins();
		p.runs(1);
		expect([coins(p), p.refused.length]).toEqual([[10, 10, 0], 1]);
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
			expect([coins(p), p.refused.length > 1]).toEqual([[10, 10, 0], true]);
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
		expect([kinds, coins(p), p.refused.length]).toEqual([['laid', 'moved', 'found'], [10, 10, 0], 2]);
	});

	it('is told of as never laid where it was taken up before there was a line', () => {
		const p = thrown(20, false);
		gathers(p, false);
		tally.tick(1);
		expect(tally.owes()).toEqual([]);
		p.throws('coin', 20);
		p.walks(30, 30);
		p.runs(12, false);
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
		p.runs(12, false);
		p.joins();
		p.runs(1);
		expect([p.refused.length, p.shown(), p.zone.have]).toEqual([1, {}, { [STARTS]: 1, coin: 10 }]);
		expect(p.pack.grid.placed.map(({ item }) => item)).toContainEqual(expect.objectContaining({ item_ref: STARTS, wear: 7, sigil: 'sigil-of-the-edge' }));
	});

	it('leaves nothing behind wherever it was put', () => {
		const ways: Record<string, [ref: Ref, does: (p: Play) => void]> = {
			'an arrow that was shot': [ARROW, (p) => void p.shoots()],
			'a torch that was thrown': [TORCH, (p) => {
				const [of] = p.game.lying.lets([{ ref: TORCH, count: 1 }], () => p.pack.take(TORCH));
				p.game.brands.toss(new Vector3(0, 1, 0), new Vector3(0, 1, 0), new Vector3()).of = of;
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
			p.runs(12, false);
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

	it.each(['sold', 'bought'] as const)('has the zone refuse what they %s with it, and keeps what is found later', (kind) => {
		const { p, given } = spends(kind, false);
		p.runs(3);
		const [had] = coins(p);
		expect([had, given()]).toEqual([10, 0]);
		tally.deed('found', '', () => p.pack.add('coin', 25));
		p.runs(3);
		expect(coins(p)).toEqual([35, 35, 0]);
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

describe('a pile of the player’s own, and a page that is gone before it saves', () => {
	type Was = { kept: Pack['kept']; over: Some[]; drops: ReturnType<typeof strewn> };
	const saves = (p: Play): Was => JSON.parse(JSON.stringify({ kept: p.saved().kept, over: p.saved().over, drops: strewn(p.game, true) }));
	/** Another page with that save, and what the browser kept of deeds that were not on the disk. */
	const loads = (p: Play, was: Was, owes: Deed[] = JSON.parse(JSON.stringify(tally.owes()))): Play => {
		const drops = structuredClone(was.drops);
		const right = mend(structuredClone(was.kept), {}, p.zone.sheet, owes, was.over, {}, () => listed(drops));
		const next = play({}, p.ground, { zone: p.zone, kept: right.kept, over: right.over, owes, drops });
		next.walks(30, 30);
		return next;
	};
	const gathers = (p: Play) => {
		for (let i = 0; i < 9 && p.game.drops.items.length; i++) {
			const [{ at }] = p.game.drops.items;
			p.walks(at.x, at.z);
			p.runs(1);
		}
		p.walks(60, 60);
		p.runs(1);
		p.answers(Infinity, true);
	};

	const things: Some[] = [{ ref: 'bread' as Ref, count: 3 }, { ref: 'horse-deed' as Ref, count: 1 }, { ref: 'iron-sword' as Ref, count: 1, wear: 4, sigil: 'sigil-of-the-edge' as Ref }, { ref: 'diamond' as Ref, count: 1 }];
	const all = (p: Play) => p.pack.grid.placed.map(({ item }) => ({ ref: item.item_ref, count: item.count, ...own(item) }));
	/** One who threw it down with no line, and has a line again. */
	const thrown = ({ ref, count, ...of }: Some) => {
		const p = play({ [ref]: count });
		p.joins();
		p.parts();
		p.throws(ref, count, of);
		p.runs(12, false);
		p.walks(30, 30);
		p.joins();
		p.runs(1);
		p.answers(Infinity, true);
		return p;
	};

	it.each(things)('is had once however often a save from before it was taken up is loaded: $ref', (some) => {
		const p = thrown(some);
		const was = saves(p);
		expect([p.zone.have, p.shown()]).toEqual([{}, { [some.ref]: some.count }]);
		gathers(p);
		tally.deed('found', '', () => p.pack.add('coin', 1));
		p.answers(Infinity, true);
		expect([p.zone.have[some.ref], tally.owes()]).toEqual([some.count, []]);
		for (let i = 0, q = p; i < 3; i++) {
			q = loads(q, was);
			q.joins();
			q.runs(1);
			gathers(q);
			expect([q.zone.have, all(q).filter(({ ref }) => ref !== 'coin'), q.shown()]).toEqual([{ [some.ref]: some.count, coin: 1 }, [some], {}]);
		}
	});

	it.each(things)('is had once at whatever step the page is gone: $ref', (some) => {
		const steps: ((p: Play) => void)[] = [
			// The deed never went, went and was never answered, was answered, and is on the disk.
			(p) => p.parts(),
			(p) => (tally.tick(1), p.zone.answers(p.wire.splice(0))),
			(p) => p.answers(),
			(p) => p.answers(Infinity, true),
		];
		for (const old of [true, false])
			for (const laying of steps)
				for (const taking of steps) {
					const p = play({ [some.ref]: 0 });
					p.pack.add(some.ref, some.count, undefined, some.wear, some.sigil);
					p.zone.have = { [some.ref]: some.count };
					tally.opens(p.game);
					p.joins();
					const before = saves(p);
					p.parts();
					for (let n = some.count; n; n--) p.pack.take(some.ref);
					p.pack.thrown.push({ ...some });
					p.runs(12, false);
					p.walks(30, 30);
					p.joins();
					laying(p);
					let q = loads(p, old ? before : saves(p));
					q.joins();
					q.runs(1);
					const lies = saves(q);
					for (const { at } of [...q.game.drops.items]) {
						q.walks(at.x, at.z);
						q.runs(1, false);
					}
					taking(q);
					q = loads(q, lies);
					q.joins();
					q.runs(1);
					gathers(q);
					expect([q.zone.have, all(q), q.shown(), [...q.zone.piles]], `${old} ${steps.indexOf(laying)} ${steps.indexOf(taking)}`).toEqual([{ [some.ref]: some.count }, [some], {}, []]);
				}
	});

	it('is not there in a save that a page from before left with both, in the pack and lying there', () => {
		const at = { x: 5, y: 0, z: 5 };
		const pack = new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
		pack.add('bread' as Ref, 3);
		const zone = new Held({ bread: 3 });
		const drops = [0, 1, 2].map(() => ({ ref: 'bread' as Ref, print: undefined, wear: undefined, sigil: undefined, from: undefined, pile: '7.1', at }));
		const coin = { ...drops[0], ref: 'coin' as Ref, pile: undefined };
		const lie: ReturnType<typeof strewn> = [...drops, coin];
		const right = mend(pack.kept, {}, zone.sheet, [], [], { told: [7, 1] }, () => listed(lie));
		expect([new Pack(right.kept).count('bread' as Ref), lie]).toEqual([3, [coin]]);
		const q = play({}, new Ground(), { zone, kept: pack.kept, over: [], owes: [] });
		strews(q.game, () => 0, [...drops, coin]);
		q.joins();
		expect([q.pack.count('bread' as Ref), q.shown()], 'the same for one that is played as it is').toEqual([3, { coin: 1 }]);
	});

	it('is had once by two pages of which each has the save from before', () => {
		const p = thrown(things[0]);
		const was = saves(p);
		const a = loads(p, was, []);
		a.joins();
		a.runs(1);
		gathers(a);
		const b = loads(a, was, []);
		b.joins();
		b.runs(1);
		gathers(b);
		expect([b.zone.have, b.pack.count('bread' as Ref), b.shown()]).toEqual([{ bread: 3 }, 3, {}]);
	});

	it('is had once where it was sold, or traded away, as soon as it was taken up', () => {
		for (const how of ['sold', 'traded']) {
			const p = thrown(things[3]);
			const was = saves(p);
			gathers(p);
			if (how === 'sold') tally.deed('sold', 'smith', () => (p.pack.take('diamond' as Ref), p.pack.add('coin', 5)));
			else {
				p.zone.deals = [{ table: 4, gave: [{ item: 'diamond', count: 1 }], got: [{ item: 'coin', count: 5 }] }];
				p.zone.have = { coin: 5 };
			}
			p.answers(Infinity, true);
			const q = loads(p, was);
			q.joins();
			q.runs(1);
			gathers(q);
			expect([q.zone.have, q.pack.count('diamond' as Ref), q.pack.count('coin'), q.shown()], how).toEqual([{ coin: 5 }, 0, 5, {}]);
		}
	});

	it('may be an arrow that has broken where it lies', () => {
		const p = play({ [ARROW]: 2 });
		p.joins();
		p.parts();
		const pile = tally.calls();
		tally.deed('laid', '', () => [0, 1].forEach(() => p.pack.take(ARROW)), undefined, pile);
		p.joins();
		p.answers(Infinity, true);
		p.game.arrows.lay({ x: 5, z: 5 }, true, 0, undefined, pile);
		p.game.arrows.lay({ x: 5, z: 5 }, false, 0, undefined, pile);
		const was = saves(p);
		const picks = (q: Play) => {
			for (const a of [...q.game.arrows.list]) lifted(a.pile, () => q.pack.add(a.broken ? BROKEN : ARROW)) || q.game.arrows.take(a);
			q.answers(Infinity, true);
		};
		picks(p);
		const q = loads(p, was);
		q.joins();
		q.runs(1);
		picks(q);
		expect([p.refused, q.zone.have, q.pack.count(BROKEN), q.pack.count(ARROW), q.shown()]).toEqual([[], { [ARROW]: 1, [BROKEN]: 1 }, 1, 1, {}]);
	});

	it('is told of where it is no more, and does not come back', () => {
		const p = thrown(things[0]);
		p.game.drops.items.splice(0, 1);
		const was = saves(p);
		p.answers(Infinity, true);
		const left = p.shown().bread;
		expect([left < 3, [...p.zone.piles.values()].flat().reduce((n, s) => n + s.count, 0)]).toEqual([true, left]);
		const q = loads(p, was);
		q.joins();
		q.runs(1);
		expect(q.shown()).toEqual({ bread: left });
	});

	it('gives way to what is worth more long before the zone would take no more, and says so', () => {
		Carries.length = 0;
		const p = play({ [ARROW]: 200 });
		p.zone.have = { [ARROW]: 200, diamond: 150 };
		p.pack.thrown.push({ ref: 'diamond' as Ref, count: 150 });
		tally.opens(p.game);
		p.joins();
		const drops = (ref: Ref) => {
			const pile = tally.calls();
			tally.deed('laid', '', () => (ref === ARROW ? p.pack.take(ref) : p.pack.thrown[0].count--), undefined, pile);
			p.game.drops.lay(ref, { x: 50, z: 50 }, undefined, undefined, undefined, undefined, 1, pile);
			tally.tick(1);
			p.answers(Infinity, true);
		};
		for (let i = 0; i < 200; i++) drops(ARROW);
		expect(p.pack.news).toEqual([]);
		for (let i = 0; i < 150; i++) drops('diamond' as Ref);
		expect([p.refused, p.shown(), p.zone.piles.size]).toEqual([[], { [ARROW]: 150, diamond: 150 }, 300]);
		expect(p.pack.news).toContain(words('news.too_much_lies'));
	});

	it('goes on lying there once, without a name, where the zone would not have it be found', () => {
		for (const heard of ['heard', 'never heard', 'between the two']) {
			const p = play({ bread: 1 });
			p.joins();
			p.walks(30, 30);
			const weighs = p.zone.weighs.bind(p.zone);
			let all = false;
			p.zone.weighs = (deed) => (!all && deed.kind === 'found' && deed.seq > (p.zone.acks.get(deed.page) ?? 0) ? (p.zone.acks.set(deed.page, deed.seq), 'more than could be') : weighs(deed));
			p.game.drops.spill({ x: 5, z: 5 }, 0.3, out(null, [{ ref: 'diamond' as Ref, count: 2 }]));
			if (heard === 'heard') p.answers(Infinity, true);
			else p.zone.answers(p.wire.splice(0, heard === 'never heard' ? Infinity : 1), true);
			expect([p.shown(), p.pack.count('diamond' as Ref)], heard).toEqual([{ diamond: 2 }, 0]);
			const q = loads(p, saves(p));
			q.joins();
			q.runs(1);
			expect([q.shown(), q.pack.count('diamond' as Ref), q.zone.have, q.game.drops.items.map(({ pile }) => pile)], heard).toEqual([{ diamond: 2 }, 0, { bread: 1 }, [undefined, undefined]]);
			all = true;
			gathers(q);
			expect([q.shown(), q.zone.have], heard).toEqual([{}, { bread: 1, diamond: 2 }]);
		}
	});

	it('is not laid out of what the player has of it, where the zone would not have it be found', () => {
		const p = play({ diamond: 5 });
		p.joins();
		p.walks(30, 30);
		const weighs = p.zone.weighs.bind(p.zone);
		p.zone.weighs = (deed) => (deed.kind === 'found' && !deed.again && deed.seq > (p.zone.acks.get(deed.page) ?? 0) ? (p.zone.acks.set(deed.page, deed.seq), 'more than could be') : weighs(deed));
		p.game.drops.spill({ x: 5, z: 5 }, 0.3, out(null, [{ ref: 'diamond' as Ref, count: 2 }]));
		p.answers(Infinity, true);
		p.answers(Infinity, true);
		expect([p.pack.count('diamond' as Ref), p.zone.have, p.shown(), [...p.zone.piles], p.game.drops.items.map(({ pile }) => pile)]).toEqual([5, { diamond: 5 }, { diamond: 2 }, [], [undefined, undefined]]);
	});

	it.each([
		['of two alike', 'diamond' as Ref, {}, {}, 0],
		['the first of two that are not', STARTS, { wear: 3 }, { wear: 8, sigil: 'sigil-of-the-edge' as Ref }, 0],
		['the second of two that are not', STARTS, { wear: 3 }, { wear: 8, sigil: 'sigil-of-the-edge' as Ref }, 1],
	])('lies there once and without a name where only its find was refused, and one was taken up before that was heard: %s', (_, ref, a, b, n) => {
		const p = play({ [ref]: 5 });
		p.joins();
		p.walks(30, 30);
		const weighs = p.zone.weighs.bind(p.zone);
		p.zone.weighs = (deed) => (deed.kind === 'found' && !deed.again && deed.seq > (p.zone.acks.get(deed.page) ?? 0) ? (p.zone.acks.set(deed.page, deed.seq), 'more than could be') : weighs(deed));
		p.game.drops.spill({ x: 5, z: 5 }, 0.3, out(null, [a, b].map((look) => ({ ref, count: 1, ...look }))));
		const one = p.game.drops.items[n];
		lifted(one.pile, () => p.pack.add(ref, 1, undefined, one.wear, one.sigil));
		p.game.drops.take(one);
		p.answers(Infinity, true);
		p.answers(Infinity, true);
		const now = () => [p.pack.count(ref), p.zone.have, p.shown(), [...p.zone.piles], p.refused.length, p.game.drops.items.map(({ pile, wear }) => [pile, wear || undefined])];
		const once = [5, { [ref]: 5 }, { [ref]: 1 }, [], 1, [[undefined, [b, a].map((look: Partial<Some>) => look.wear)[n]]]];
		expect(now()).toEqual(once);
		p.parts();
		p.joins();
		expect(now(), 'and by the next sheet').toEqual(once);
	});

	it.each(['with 300 lying there', 'with no line, after something else was found and an arrow used up'])('is not laid out of what the player has of it, where the zone would not have it be found: %s', (how) => {
		Carries.length = 0;
		const p = play({ potion: 5, [ARROW]: 300 });
		p.joins();
		p.walks(30, 30);
		if (how === 'with 300 lying there')
			for (let i = 0; i < 300; i++) {
				const pile = tally.calls();
				tally.deed('laid', '', () => p.pack.take(ARROW), undefined, pile);
				p.game.drops.lay(ARROW, { x: 50, z: 50 }, undefined, undefined, undefined, undefined, 1, pile);
			}
		else {
			p.parts();
			tally.deed('found', '', () => p.pack.add('bread' as Ref, 1));
			tally.deed('used', '', () => p.pack.take(ARROW));
		}
		const weighs = p.zone.weighs.bind(p.zone);
		p.zone.weighs = (deed) => (deed.kind === 'found' && !deed.again && deed.changes.some(([ref]) => ref === 'potion') && deed.seq > (p.zone.acks.get(deed.page) ?? 0) ? (p.zone.acks.set(deed.page, deed.seq), 'more than could be') : weighs(deed));
		p.game.drops.spill({ x: 5, z: 5 }, 0.3, out(null, [{ ref: 'potion' as Ref, count: 2 }]));
		if (!tally.tells) p.joins();
		p.answers(Infinity, true);
		p.answers(Infinity, true);
		expect([p.pack.count('potion' as Ref), p.zone.have.potion, p.shown().potion, p.zone.have.bread, p.pack.count('bread' as Ref)]).toEqual([5, 5, 2, how === 'with 300 lying there' ? undefined : 1, how === 'with 300 lying there' ? 0 : 1]);
		expect(p.game.drops.items.filter(({ ref }) => ref === 'potion').map(({ pile }) => pile)).toEqual([undefined, undefined]);
	});

	it('is the player’s where only the laying of what fell was refused, and lies there no more', () => {
		const diamond = 'diamond' as Ref;
		const ways: Record<string, (p: Play) => Play> = {
			'at once': (p) => (p.answers(Infinity, true), p),
			'in two sheets': (p) => (p.answers(1, true), p.answers(Infinity, true), p),
			'never, on the same page': (p) => (p.zone.answers(p.wire.splice(0), true), p.parts(), p),
			'never, by the next page': (p) => (p.zone.answers(p.wire.splice(0), true), loads(p, saves(p))),
			'the find never, the laying by the next page': (p) => (p.zone.answers(p.wire.splice(0, 1), true), loads(p, saves(p))),
		};
		for (const [heard, does] of Object.entries(ways)) {
			const p = play({ bread: 1 });
			p.joins();
			p.walks(30, 30);
			const weighs = p.zone.weighs.bind(p.zone);
			p.zone.weighs = (deed) => (deed.lain && deed.seq > (p.zone.acks.get(deed.page) ?? 0) ? (p.zone.acks.set(deed.page, deed.seq), 'too much lies about') : weighs(deed));
			p.game.drops.spill({ x: 5, z: 5 }, 0.3, out(null, [{ ref: diamond, count: 2 }]));
			const q = does(p);
			if (!tally.tells) q.joins();
			q.walks(30, 30);
			q.answers(Infinity, true);
			expect([q.pack.count(diamond), q.shown().diamond ?? 0, q.zone.have], heard).toEqual([2, 0, { bread: 1, diamond: 2 }]);
		}
	});

	it('is told by its own find whether the player found it, whatever else is refused beside it', () => {
		for (const [no, was] of [['bread', [2, 0, { diamond: 2 }]], ['diamond', [3, 2, { diamond: 3 }]]] as const) {
			const p = play(no === 'bread' ? {} : { diamond: 3 });
			p.joins();
			p.walks(30, 30);
			const weighs = p.zone.weighs.bind(p.zone);
			p.zone.weighs = (deed) => (deed.lain || deed.kind === 'sold' || (deed.kind === 'found' && deed.changes[0][0] === no) ? (p.zone.acks.set(deed.page, deed.seq), 'no') : weighs(deed));
			if (no === 'bread') tally.deed('found', '', () => p.pack.add('bread' as Ref, 1));
			p.game.drops.spill({ x: 5, z: 5 }, 0.3, out(null, [{ ref: 'diamond' as Ref, count: 2 }]));
			if (no === 'diamond') tally.deed('sold', 'smith', () => (p.pack.take('diamond'), p.pack.take('diamond')));
			tally.tick(1);
			for (const own of p.zone.answers(p.wire.splice(0), true)) tally.hears(own);
			expect([p.pack.count('diamond' as Ref), p.shown().diamond ?? 0, p.zone.have], no).toEqual(was);
		}
	});

	it('is had once where it fell, was heard of by nobody and is taken up by another page', () => {
		const p = play({ bread: 1 });
		p.joins();
		p.walks(30, 30);
		p.game.drops.spill({ x: 5, z: 5 }, 0.3, out(null, [{ ref: 'diamond' as Ref, count: 2 }]));
		p.zone.answers(p.wire.splice(0), true);
		const [was, owes] = [saves(p), tally.owes()];
		const q = loads(p, was, []);
		q.joins();
		gathers(q);
		expect(q.zone.have).toEqual({ bread: 1, diamond: 2 });
		const r = loads(q, was, owes);
		r.joins();
		gathers(r);
		expect([r.pack.count('diamond' as Ref), r.shown(), r.zone.have]).toEqual([2, {}, { bread: 1, diamond: 2 }]);
	});

	it('is of a shelf only where nobody has count of it', () => {
		const p = play({ diamond: 1 });
		p.joins();
		const was = saves(p);
		p.parts();
		const [asked, ledger] = [new Asked(p.pack), { ask: () => expect.unreachable() }];
		asked.ask(ledger as never, { house: 'h', put: { into: 1, slot: 0 } } as never, 'diamond' as Ref);
		expect(tally.owes().map(({ kind, to }) => [kind, to?.kind])).toEqual([['moved', 'shelf']]);
		let q = p;
		for (let i = 0; i < 3; i++) {
			q = loads(q, was);
			q.joins();
			q.runs(1);
			q.answers(Infinity, i > 0);
			expect([q.zone.have, q.pack.count('diamond' as Ref), q.shown(), q.zone.shelves.size]).toEqual([{}, 0, {}, 1]);
		}
	});

	it('is not lost where it was laid after that save', () => {
		const p = play({ bread: 3 });
		p.joins();
		p.answers(Infinity, true);
		const was = saves(p);
		tally.deed('laid', '', () => {
			for (let i = 0; i < 3; i++) p.pack.take('bread' as Ref);
		}, undefined, tally.calls());
		p.answers(Infinity, true);
		expect([p.zone.have, tally.owes()]).toEqual([{}, []]);
		const q = loads(p, was);
		q.joins();
		q.runs(1);
		gathers(q);
		expect([q.zone.have, q.pack.count('bread' as Ref)]).toEqual([{ bread: 3 }, 3]);
	});

	const falls: Record<string, [ref: Ref, how: (p: Play) => void]> = {
		'an egg out of a nest that was felled': ['egg' as Ref, (p) => p.game.drops.spill({ x: 5, z: 5 }, 0.3, [{ ref: 'egg' as Ref, count: 2 }])],
		'what a chest had that the zone has no list of': ['coin', (p) => p.game.drops.spill({ x: 5, z: 5 }, 0.3, out(null, [{ ref: 'coin', count: 2 }]))],
		'arrows of a dead archer that got up': [ARROW, (p) => p.game.drops.spill({ x: 5, z: 5 }, 0.3, out(null, [{ ref: ARROW, count: 2 }]))],
	};
	it.each(Object.entries(falls))('has %s once, which was never the player’s', (_, [ref, how]) => {
		const p = play();
		p.joins();
		p.walks(30, 30);
		how(p);
		p.runs(2);
		const was = saves(p);
		const picks = (q: Play) => {
			for (const a of [...q.game.arrows.list]) lifted(a.pile, () => q.pack.add(ARROW)) || q.game.arrows.take(a);
			gathers(q);
		};
		picks(p);
		const had = [p.zone.have[ref]];
		for (let i = 0, q = p; i < 2; i++) {
			q = loads(q, was);
			q.joins();
			q.runs(1);
			picks(q);
			had.push(q.zone.have[ref]);
		}
		expect(had).toEqual([2, 2, 2]);
	});

	describe('whose half an hour is up', () => {
		const bread = things[0];
		const EDGE = 'sigil-of-the-edge' as Ref;
		/** So long goes by on every clock, with nobody near. */
		const ages = (p: Play, seconds: number) => {
			for (const drops of new Set([p.game.lies.valley.drops, p.game.lies.dungeon.drops])) for (let left = seconds; left > 0; left -= 100) drops.update(Math.min(100, left), { x: 90, y: 0, z: 90 });
		};
		const goners = () => tally.owes().flatMap(({ gone = [] }) => gone.map(([, ref, count]) => [ref, count]));
		const told = (p: Play) => {
			tally.tidies();
			p.answers(Infinity, true);
		};
		const next = (p: Play, was = saves(p)) => {
			const q = loads(p, was);
			q.joins();
			q.runs(1);
			return q;
		};

		it('is told of as gone once, and does not lie there again at a load', () => {
			const p = thrown(bread);
			const old = saves(p);
			expect([p.zone.sheet.piles?.length, old.drops.every(({ lain, pile }) => pile && lain! > 1)]).toEqual([1, true]);
			ages(p, LIES);
			expect(p.shown()).toEqual({});
			tally.tidies();
			tally.tidies();
			expect(goners()).toEqual([['bread', 3]]);
			told(p);
			expect([p.refused, p.zone.sheet.piles, tally.owes()]).toEqual([[], [], []]);
			for (const was of [saves(p), old]) expect([next(p, was).shown(), p.zone.have]).toEqual([{}, {}]);
		});

		it('does not come back with a sheet that is heard before that was told, though it ran out right after the load', () => {
			for (const early of [false, true]) {
				const p = thrown(bread);
				const was = saves(p);
				if (early) for (const one of was.drops) one.lain = LIES - 0.5;
				const q = early ? loads(p, was) : p;
				tally.tick(1);
				if (!early) q.parts();
				ages(q, early ? 1 : LIES);
				expect(q.shown()).toEqual({});
				q.joins();
				q.runs(1);
				expect([q.shown(), q.pack.count('bread' as Ref)], `${early}`).toEqual([{}, 0]);
				told(q);
				expect([q.zone.piles.size, q.zone.have, q.refused]).toEqual([0, {}, []]);
			}
		});

		it('goes in the place the player is not in, and where it waits for its floor', () => {
			for (const waits of [false, true]) {
				const p = thrown(bread);
				const { drops } = p.game;
				const lies = p.game.lies.valley;
				const save = strewn(p.game, true).map((one) => ({ ...one, at: { ...one.at, y: 4 } }));
				if (waits) {
					drops.items.length = 0;
					const waiting = relays(lies, () => 4, () => false, save);
					Object.assign(lies, { lain: waiting.waits, relays: waiting.adds });
				}
				drops.clock.now += LIES;
				p.goes('dungeon');
				tally.hears(p.zone.meets().at(-1)!);
				told(p);
				expect([p.zone.piles.size, p.refused, lies.lain?.() ?? []]).toEqual([0, [], []]);
				p.goes('valley');
				p.walks(drops.items[0]?.at.x ?? 0, drops.items[0]?.at.z ?? 0);
				p.runs(1);
				expect([p.shown(), p.pack.count('bread' as Ref), p.zone.have]).toEqual([{}, 0, {}]);
			}
		});

		it('does not age in the dungeon that is put aside, and is there still', () => {
			const p = thrown(bread);
			p.game.aside = { drops: strewn(p.game).map((one) => ({ ...one, lain: LIES - 5 })) } as unknown as Game['aside'];
			p.game.drops.items.length = 0;
			ages(p, 2 * LIES);
			tally.hears(p.zone.meets().at(-1)!);
			told(p);
			expect([p.shown(), p.zone.piles.size, p.game.aside!.drops.map(({ lain, pile }) => [lain, !!pile])]).toEqual([{}, 1, Array(3).fill([LIES - 5, true])]);
		});

		/** One who threw it down with no line, and whose time ran out before there was one again. */
		const unheard = (some: Some) => {
			const { ref, count, ...of } = some;
			const p = play({ bread: 1 });
			p.pack.add(ref, count, undefined, some.wear, some.sigil);
			p.zone.have = { bread: 1, [ref]: (ref === 'bread' ? 1 : 0) + count };
			tally.opens(p.game);
			p.joins();
			p.parts();
			p.throws(ref, count, of);
			p.runs(12, false);
			p.walks(30, 30);
			ages(p, LIES);
			return p;
		};

		it('is gone where the zone never heard of it before', () => {
			for (const saved of [false, true]) {
				const p = unheard(bread);
				const q = saved ? loads(p, saves(p)) : p;
				q.joins();
				q.runs(1);
				told(q);
				expect([q.zone.have, q.zone.piles.size, q.refused, q.shown(), q.pack.count('bread' as Ref)]).toEqual([{ bread: 1 }, 0, [], {}, 1]);
			}
		});

		it.each([
			['before that was told, on the same page', false, false],
			['after that was told, on the same page', true, false],
			['by the next page', true, true],
		])('is in the pack once, as it was, where its laying is refused %s', (_, tidied, loaded) => {
			const sword: Some = { ref: 'iron-sword' as Ref, count: 1, wear: 4, sigil: EDGE };
			for (const some of [bread, sword]) {
				const p = unheard(some);
				if (tidied) tally.tidies();
				const weighs = p.zone.weighs.bind(p.zone);
				p.zone.weighs = (deed) => (deed.lain && deed.seq > (p.zone.acks.get(deed.page) ?? 0) ? (p.zone.acks.set(deed.page, deed.seq), 'too much lies about') : weighs(deed));
				const q = loaded ? loads(p, saves(p)) : p;
				q.joins();
				q.runs(1);
				told(q);
				q.answers(Infinity, true);
				const has = () => [q.zone.have, q.zone.piles.size, q.shown(), all(q).filter(({ ref }) => ref !== 'bread'), q.pack.count('bread' as Ref)];
				const once = some === bread ? [{ bread: 4 }, 0, {}, [], 4] : [{ bread: 1, 'iron-sword': 1 }, 0, {}, [sword], 1];
				expect(has(), some.ref).toEqual(once);
				q.parts();
				q.joins();
				expect(has(), `${some.ref}, by the next sheet`).toEqual(once);
			}
		});

		it.each([false, true])('is not taken out of the pack where it fell and its find is refused after (told: %s)', (tidied) => {
			const p = play({ diamond: 5 });
			p.joins();
			p.walks(30, 30);
			p.parts();
			p.game.drops.spill({ x: 5, z: 5 }, 0.3, out(null, [{ ref: 'diamond' as Ref, count: 2 }]));
			ages(p, LIES);
			if (tidied) tally.tidies();
			const weighs = p.zone.weighs.bind(p.zone);
			p.zone.weighs = (deed) => (deed.kind === 'found' && !deed.again && deed.seq > (p.zone.acks.get(deed.page) ?? 0) ? (p.zone.acks.set(deed.page, deed.seq), 'more than could be') : weighs(deed));
			p.joins();
			p.runs(1);
			told(p);
			p.answers(Infinity, true);
			expect([p.pack.count('diamond' as Ref), p.zone.have, p.shown(), p.zone.piles.size]).toEqual([5, { diamond: 5 }, {}, 0]);
		});

		it.each([
			['on the same page', false],
			['by the next page', true],
		])('leaves the player what they took up of a pile that fell with no line, though the rest ran out: %s', (_, loaded) => {
			for (const ref of ['diamond', ARROW] as Ref[]) {
				const p = play({ bread: 1 });
				p.joins();
				p.walks(30, 30);
				p.parts();
				p.game.drops.spill({ x: 5, z: 5 }, 0.3, out(null, [{ ref, count: ref === ARROW ? 3 : 2 }]));
				const [one] = p.game.drops.items;
				lifted(one.pile, () => p.pack.add(ref, 1));
				p.game.drops.take(one);
				// A single arrow has no end, but a bundle that broke has.
				if (ref === ARROW) Object.assign(p.game.drops.items[0], { ref: BROKEN, count: p.game.drops.items.splice(1).length + 1 });
				ages(p, LIES);
				const was = saves(p);
				const q = loaded ? loads(p, was) : p;
				q.joins();
				q.runs(1);
				told(q);
				q.parts();
				q.joins();
				expect([q.pack.count(ref), q.zone.have, q.zone.piles.size, q.shown(), q.refused], ref).toEqual([1, { bread: 1, [ref]: 1 }, 0, {}, []]);
			}
		});

		/** Refuses what is laid where `no` says so. */
		const denies = (p: Play, no: (deed: Deed) => boolean) => {
			const weighs = p.zone.weighs.bind(p.zone);
			p.zone.weighs = (deed) => (deed.lain && no(deed) && deed.seq > (p.zone.acks.get(deed.page) ?? 0) ? (p.zone.acks.set(deed.page, deed.seq), 'too much lies about') : weighs(deed));
		};

		it.each([
			['of a pile of its own', false],
			['of the very same pile', true],
		])('does not come back where the laying %s is refused, which was not heard as both were told of', (_, same) => {
			for (const [first, heard] of [[false, false], [true, false], [false, true], [true, true]]) {
				const p = play({ bread: 3, diamond: 5 });
				p.joins();
				p.walks(30, 30);
				const pile = tally.calls();
				const puts = (ref: Ref, on = tally.calls()) => {
					lays(() => p.pack.take(ref), on);
					p.game.drops.lay(ref, { x: 5, z: 5 }, undefined, undefined, undefined, undefined, 1, on);
				};
				for (const ref of ['diamond', same ? 'diamond' : 'bread'] as Ref[]) {
					puts(ref, same ? pile : undefined);
					tally.tick(1);
				}
				let n = 0;
				denies(p, () => (n++ === 0) === first);
				ages(p, LIES);
				tally.tidies();
				if (!heard) {
					// The zone has weighed it all, and the page hears of it by the next sheet.
					p.zone.answers(p.wire.splice(0), true);
					p.parts();
					p.joins();
				} else p.answers(Infinity, true);
				p.runs(1);
				told(p);
				const has = { bread: p.pack.count('bread' as Ref), diamond: p.pack.count('diamond' as Ref) };
				expect([p.shown(), p.zone.piles.size, has], `${first} ${heard}`).toEqual([{}, 0, p.zone.have]);
				expect(has, `${first} ${heard}`).toEqual(same ? { bread: 3, diamond: 4 } : first ? { bread: 2, diamond: 5 } : { bread: 3, diamond: 4 });
			}
		});

		it('does not come back where a save from before has something else run out that is not there since', () => {
			const p = play({ bread: 1, diamond: 1 });
			p.joins();
			p.walks(30, 30);
			for (const ref of ['bread', 'diamond'] as Ref[]) {
				const pile = tally.calls();
				lays(() => p.pack.take(ref), pile);
				p.game.drops.lay(ref, { x: 5, z: 5 }, undefined, undefined, undefined, undefined, 1, pile);
			}
			p.answers(Infinity, true);
			const q = loads(p, saves(p));
			// It was taken up in another browser.
			const [first] = q.zone.piles.keys();
			q.zone.piles.delete(first);
			q.zone.have = { bread: 1 };
			ages(q, LIES);
			tally.tidies();
			q.joins();
			q.runs(1);
			told(q);
			expect([q.shown(), q.zone.piles.size, q.zone.have, q.pack.count('bread' as Ref)]).toEqual([{}, 0, { bread: 1 }, 1]);
		});

		it('is told of in few deeds, however much runs out at once, but by itself where the zone may not have it', () => {
			for (const known of [true, false]) {
				Carries.length = 0;
				const p = play();
				p.joins();
				for (let i = 0; i < 299; i++) {
					const pile = tally.falls([{ ref: 'diamond' as Ref, count: 1 }]);
					p.game.lies.dungeon.drops.lay('diamond' as Ref, { x: 50, z: 50 }, undefined, undefined, undefined, undefined, 1, pile);
				}
				if (known) p.answers(Infinity, true);
				ages(p, LIES);
				tally.tidies();
				expect(tally.owes().filter(({ gone }) => gone)).toHaveLength(known ? 5 : 299);
				told(p);
				told(p);
				expect([p.zone.piles.size, p.refused, tally.owes(), p.shown()]).toEqual([0, [], [], {}]);
			}
		});

		it('is told of though it ran out before anything was looked at after the load', () => {
			const p = thrown(bread);
			const was = saves(p);
			for (const one of was.drops) one.lain = LIES - 0.1;
			const q = loads(p, was);
			ages(q, 0.1);
			q.joins();
			q.runs(1);
			expect([q.shown(), q.pack.count('bread' as Ref)]).toEqual([{}, 0]);
			told(q);
			expect([q.zone.piles.size, q.zone.have, q.refused, next(q).shown()]).toEqual([0, {}, [], {}]);
		});

		it.each(['valley', 'dungeon'] as const)('begins anew where only the sheet knows of it: in the %s', (place) => {
			const p = play({ bread: 3 });
			p.joins();
			p.answers(Infinity, true);
			const was = saves(p);
			tally.deed('laid', '', () => p.pack.grid.placed.splice(0), undefined, tally.calls());
			p.answers(Infinity, true);
			const q = loads(p, was);
			const { drops } = q.game.lies[place];
			const waiting = relays(q.game.lies.valley, () => 0, () => true);
			Object.assign(q.game.lies.valley, { lain: waiting.waits, relays: waiting.adds });
			drops.clock.now += 1000;
			q.joins(place);
			expect(drops.items.map((item) => [item.ref, item.count, drops.lain(item)])).toEqual([['bread', 3, 0]]);
			ages(q, LIES - 1);
			expect(q.shown()).toEqual({ bread: 3 });
			ages(q, 1);
			told(q);
			expect([q.shown(), q.zone.piles.size, q.zone.have]).toEqual([{}, 0, {}]);
		});

		it('is counted once where part of it was taken up and the rest ran out', () => {
			const p = thrown(bread);
			const [one] = p.game.drops.items;
			lifted(one.pile, () => p.pack.add('bread' as Ref, 1));
			p.game.drops.take(one);
			p.answers(Infinity, true);
			const was = saves(p);
			ages(p, LIES + SINKS);
			told(p);
			expect([p.zone.have, p.zone.piles.size, p.refused, p.shown()]).toEqual([{ bread: 1 }, 0, [], {}]);
			const q = next(p, was);
			expect([q.pack.count('bread' as Ref), q.shown(), q.zone.have]).toEqual([1, {}, { bread: 1 }]);
		});

		it('is told of as the one it was, where another of its kind lies there still', () => {
			const p = play();
			p.joins();
			p.walks(30, 30);
			p.game.drops.spill({ x: 5, z: 5 }, 0.3, [{ ref: 'iron-sword' as Ref, count: 1 }, { ref: 'iron-sword' as Ref, count: 1, wear: 4, sigil: EDGE }]);
			p.answers(Infinity, true);
			ages(p, LIES - 1);
			p.game.drops.items[0].since += SINKS;
			ages(p, 1);
			told(p);
			p.parts();
			p.joins();
			expect([p.refused, p.game.drops.items.map(({ sigil }) => sigil), [...p.zone.piles.values()].flat()]).toEqual([[], [undefined], [{ ref: 'iron-sword', count: 1 }]]);
		});

		it('is as old as it was after a save and a load, wherever it lay or waited, and what comes to wait later begins then', () => {
			const p = play();
			const at = { x: 5, y: 4, z: 5 };
			const lie = p.game.lies.valley;
			lie.drops.lay('coin', at, undefined, undefined, undefined, undefined, 2, '7.1', 300);
			const waiting = relays(lie, () => 4, () => false, [{ ref: 'potion' as Ref, pile: '7.2', lain: 100, at }]);
			lie.drops.clock.now += 50;
			waiting.adds([{ ref: 'bread' as Ref, pile: '7.3', at }]);
			lie.drops.clock.now += 10;
			const save = JSON.parse(JSON.stringify([...strewn(p.game, true), ...waiting.left()])) as ReturnType<typeof strewn>;
			expect(save.map(({ ref, pile, lain }) => [ref, pile, lain])).toEqual([['coin', '7.1', 360], ['potion', '7.2', 160], ['bread', '7.3', 10]]);
			const { drops } = play().game;
			strews({ arrows: p.game.arrows, drops }, () => 0, save);
			expect(drops.items.map((item) => [item.ref, item.count, item.pile, drops.lain(item)])).toEqual([['coin', 2, '7.1', 360], ['potion', 1, '7.2', 160], ['bread', 1, '7.3', 10]]);
			drops.clock.now += LIES - 300;
			expect(listed(strewn({ ...p.game, arrows: { list: [] } as never, drops })).map(({ pile }) => pile)).toEqual(['7.2', '7.3']);
		});

		it('is a deed or a ring last of all that gives way, and not to what else lies there', () => {
			Carries.length = 0;
			const p = play();
			p.joins();
			for (let i = 0; i < 299; i++) {
				const pile = tally.falls([{ ref: 'diamond' as Ref, count: 1 }]);
				p.game.lies.dungeon.drops.lay('diamond' as Ref, { x: 50, z: 50 }, undefined, undefined, undefined, undefined, 1, pile);
			}
			for (const ref of [TOKEN, DEED] as Ref[]) p.game.drops.spill({ x: 5, z: 5 }, 0.3, [{ ref, count: 1 }]);
			for (let i = 0; i < MOST + 5; i++) p.game.drops.spill({ x: 5, z: 5 }, 0.3, [{ ref: 'diamond' as Ref, count: 1 }]);
			tally.tidies();
			expect([p.shown()[TOKEN], p.shown()[DEED], p.pack.news.includes(words('news.too_much_lies'))]).toEqual([1, 1, true]);
			p.answers(Infinity, true);
			expect([...p.zone.piles.values()].flat().filter(({ ref }) => STAYS.has(ref))).toHaveLength(2);
		});

		it.each(['ran out', 'sinks'])('is nothing that a trade takes: what %s', (how) => {
			const p = thrown(bread);
			p.pack.add('bread' as Ref, 2);
			p.zone.have = { bread: 2 };
			tally.opens(p.game);
			tally.tick(1);
			ages(p, how === 'ran out' ? LIES : LIES - SINKS / 2 - p.game.drops.lain(p.game.drops.items[0]));
			p.parts();
			p.zone.deals = [{ table: 2, gave: [{ item: 'bread', count: 2 }], got: [{ item: 'coin', count: 1 }] }];
			p.zone.have = { coin: 1 };
			p.joins();
			expect([p.pack.count('bread' as Ref), p.pack.count('coin'), p.shown().bread ?? 0]).toEqual([0, 1, how === 'ran out' ? 0 : 3]);
			ages(p, SINKS);
			told(p);
			expect([p.shown(), p.zone.piles.size, p.zone.have, p.refused]).toEqual([{}, 0, { coin: 1 }, []]);
		});
	});
});
