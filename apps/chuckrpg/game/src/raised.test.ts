import { createWorld } from 'bitecs';
import { Vector3 } from 'three';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { belongings } from './belongings';
import { Carries, Enemy, In, Struck, type Game } from './game';
import { Haunts, archer, quiverful } from './haunts';
import { Drops, LIES } from './loot';
import { ARROW, BOW, Pack, own, type Ref } from './pack';
import { Skills } from './skill';
import { Dead } from './spells/raise-dead';
import { SHARED } from './save';
import { clears, enlist, quivered, type Made } from './systems/foes';
import { bare as shows, carried } from './systems/spoils';
import { foe as source } from './sources';
import { lays, takes, tally, type Place } from './tally';
import { Wolf } from './wolf';
import { Held } from './zone.fixture';

vi.mock('./spells/raised-wolf', () => ({ RaisedWolf: class { hound = { fallen: false }; } }));
vi.mock('./systems/foes', async (real) => ({
	...(await real<object>()),
	remove: () => {},
	faced: () => undefined,
	muster: () => {
		throw new Error('gets up');
	},
}));

const ARCHER = '-22,-20,0';
const [PELT, POTION] = ['wolf-pelt', 'potion'] as Ref[];
const bare = () => new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });

/** One of the few whose bag has no room for all their arrows. */
function short(): string {
	for (let x = -22; x <= 22; x++) for (let z = -22; z <= 22; z++) for (let i = 0; i < 5; i++) {
		const id = `${x},${z},${i}`;
		if (source(SHARED, id) && archer(id) && belongings('bandit', id, { arrows: quiverful(id), bow: true }).count(ARROW) < quiverful(id)) return id;
	}
	throw new Error('there is none');
}

/** One of the dead with what is theirs, and as many potions of the player's on it. */
function body(named: boolean) {
	const [pack, theirs, feet] = [bare(), bare(), new Vector3()];
	pack.add(POTION, 2);
	theirs.add(PELT, 1);
	const drops = new Drops({ ground: () => 0, collide: () => {} } as never);
	const zone = new Held({ [POTION]: 2 });
	tally.strays = () => drops.items.map(({ pile, ref, count }) => ({ pile, some: { ref, count }, frees: () => {}, be: () => {} }));
	tally.opens({ pack, skills: new Skills() });
	theirs.pile = named ? tally.calls() : 'theirs';
	lays(() => pack.give(pack.grid.placed[0], theirs), theirs.pile);
	const game = { pack, feet, drops, life: { now: 90 }, stage: {}, fed: new Map(), stains: { about: () => 9, pool: () => null }, skills: new Skills(), outside: true } as unknown as Game;
	const weighed = () => tally.owes().map((deed) => zone.weighs(deed));
	const lies = () => drops.items.map(({ ref, pile, from }) => [ref, pile, from?.id]).sort();
	return { game, theirs, weighed, lies, zone };
}

beforeEach(() => () => {
	tally.tells = null;
	tally.strays = () => [];
	for (const all of [Struck, Enemy, Carries, In]) all.length = 0;
});

describe('what is on a body that gets up', () => {
	it.each([true, false])('is of the player’s pile only as far as they put it there: a wolf (%s)', (named) => {
		const { game, theirs, weighed, lies, zone } = body(named);
		const wolf = Object.create(Wolf.prototype, { middle: { get: () => new Vector3() }, blood: { value: { load: 9 } } }) as Wolf;
		[Struck[0], Carries[0]] = [wolf, theirs];
		new Dead(game).raise(wolf, 1);
		const [[, potion], [, again], [, pelt]] = lies();
		expect(lies().map(([ref]) => ref)).toEqual([POTION, POTION, PELT]);
		expect(pelt).toMatch(/^\d+\.\d+$/);
		if (named) expect([potion, again]).toEqual([theirs.pile, theirs.pile]);
		expect(pelt).not.toBe(theirs.pile);
		expect(weighed().filter(Boolean)).toEqual([]);
		expect([...zone.piles.values()].flat().map(({ ref, count }) => [ref, count]).sort()).toEqual([[POTION, 2], [PELT, 1]]);
	});

	it.each([[true, true], [false, true], [true, false]])('is as it was, each of two of a kind of who had it (an archer: %s, by the player: %s)', (archer, ours) => {
		const [pack, theirs, feet] = [bare(), bare(), new Vector3()];
		const EDGE = 'sigil-of-the-edge' as Ref;
		pack.add(BOW, 1, undefined, 0, EDGE);
		pack.add(ARROW, 2);
		pack.add('iron-sword', 1, undefined, 3);
		if (archer) for (const [ref, count, wear] of [[BOW, 1, 9], [ARROW, 5, 0], ['iron-sword', 1, 0]] as const) theirs.add(ref, count, undefined, wear);
		const drops = new Drops({ ground: () => 0, collide: () => {} } as never);
		tally.strays = () => [];
		tally.opens({ pack, skills: new Skills() });
		theirs.pile = tally.calls();
		takes({ kind: 'foe', id: ARCHER, most: { [BOW]: 1, [ARROW]: 5, 'iron-sword': 1 } }, () => [...pack.grid.placed].forEach((laid) => pack.give(laid, theirs)), '', theirs.pile);
		const spoils = archer ? { bow: {}, arrows: 7 } : { bow: null, arrows: 0 };
		const foe = { kind: 'skeleton', fallen: {}, middle: new Vector3(), figure: { rotation: { y: 0 } }, at: new Vector3(), limbs: [], print: null, dispose: () => {}, blood: { load: 9 }, gone: 0, spoils };
		const game = { ecs: createWorld(), lies: {}, pack, feet, drops, claims: [] as number[], life: { now: 90 }, stage: {}, fed: new Map(), stains: { about: () => 9, pool: () => null }, skills: new Skills(), outside: true, warren: { seed: SHARED }, hunts: { of: () => null } } as unknown as Game;
		const e = enlist(game, { who: { id: ARCHER }, foe, body: { dispose: () => {} } } as unknown as Made, 'foe');
		Carries[e] = theirs;
		game.claims.push(e);
		if (ours) expect(() => new Dead(game).raise(foe as never, 1)).toThrow('gets up');
		clears(game);
		const lies = drops.items.map(({ ref, count, pile, from, ...is }) => [ref, count, JSON.stringify(own({ ref, count, ...is })), pile ?? from?.id].join(' ')).sort();
		const mine = [`${BOW} 1 {"sigil":"${EDGE}"} ${theirs.pile}`, ...Array(2).fill(`${ARROW} 1 {} ${theirs.pile}`), `iron-sword 1 {"wear":3} ${theirs.pile}`];
		// A rival's gets up with all that is on it but the bow and arrows.
		const all = [...mine, ...(archer ? [`${BOW} 1 {"wear":9} ${ARCHER}`, ...Array(5).fill(`${ARROW} 1 {} ${ARCHER}`), `iron-sword 1 {} ${ARCHER}`] : [])].sort();
		expect(lies).toEqual(all.filter((some) => ours || !some.startsWith('iron-sword')));
		expect(theirs.grid.placed.map(({ item }) => item.item_ref)).toEqual(ours ? [] : ['iron-sword', 'iron-sword']);
	});

	/** A dead archer, whose bow does or does not go in the bag with all else, and the player with a bow of their own. */
	const fallen = (id: string, kind = 'bandit') => {
		const [pack, feet] = [bare(), new Vector3()];
		pack.add(BOW, 1, undefined, 0, 'sigil-of-the-edge' as Ref);
		const drops = new Drops({ ground: () => 0, collide: () => {} } as never);
		tally.strays = () => [];
		tally.opens({ pack, skills: new Skills() });
		const spoils = { bow: {} as object | null, arrows: quiverful(id) };
		const foe = { kind, fallen: {}, middle: new Vector3(), figure: { rotation: { y: 0 } }, at: new Vector3(), limbs: [], print: null, dispose: () => {}, blood: { load: 9 }, gone: 0, spoils, disarm: () => (spoils.bow = null), plunder: (n: number) => (spoils.arrows = n) };
		const game = { ecs: createWorld(), lies: {}, pack, feet, drops, claims: [] as number[], life: { now: 90 }, stage: {}, fed: new Map(), stains: { about: () => 9, pool: () => null }, skills: new Skills(), outside: true, warren: { seed: SHARED }, hunts: { of: () => null }, figures: { clothe: () => ({ worn: [], covers: new Set() }) } } as unknown as Game;
		const e = enlist(game, { who: { id }, foe, body: { dispose: () => {}, dress: () => {} } } as unknown as Made, 'foe');
		const ends = (ours: boolean) => {
			if (ours) expect(() => new Dead(game).raise(foe as never, 1)).toThrow('gets up');
			const theirs = Carries[e];
			game.claims.push(e);
			clears(game);
			if (!ours) {
				// One a rival got up has the same bag on it, and falls again.
				const up = enlist(game, { who: { id: 'roused' }, foe: { ...foe, spoils: { bow: null, arrows: 0 } }, body: { dispose: () => {} } } as unknown as Made, 'foe');
				Carries[up] = theirs;
				game.claims.push(up);
				clears(game);
			}
			const count = (ref: Ref) => drops.items.filter((i) => i.ref === ref).reduce((n, i) => n + i.count, 0);
			return [count(BOW), count(ARROW)];
		};
		const searches = (does: (theirs: Pack) => void = () => {}) => {
			const theirs = carried(game, e);
			theirs.pile ??= tally.calls();
			takes(source(SHARED, id), () => does(theirs), '', theirs.pile);
			shows(game, e);
			return theirs;
		};
		return { pack, drops, e, game, searches, ends, n: quiverful(id) };
	};
	const [FULL, ROOM, SHORT] = ['-2,-1,1', '-2,0,1', short()];

	it.each([true, false])('leaves the bow and arrows of an archer whose bag has no room for them, once (by the player: %s)', (ours) => {
		for (const [id, kind] of [[FULL, 'bandit'], [ROOM, 'skeleton'], [SHORT, 'bandit']]) {
			const o = fallen(id, kind);
			const theirs = belongings(kind as 'bandit', id, { arrows: o.n, bow: true });
			expect([theirs.count(BOW), theirs.count(ARROW) < o.n], id).toEqual([id === ROOM ? 1 : 0, id === SHORT]);
			if (!ours) carried(o.game, o.e);
			const saved = () => quivered(o.game, o.e).filter(({ count }) => count).map(({ ref, count }) => [ref, count]);
			const all = [[BOW, 1], [ARROW, o.n]];
			const sums = (some: unknown[][]) => all.map(([ref]) => [ref, some.filter(([r]) => r === ref).reduce((n, [, count]) => n + (count as number), 0)]);
			expect(sums(saved()), 'as a save has it').toEqual(all);
			expect(o.ends(ours), id).toEqual([1, o.n]);
			const bow = o.drops.items.find(({ ref }) => ref === BOW)!;
			expect([bow.from?.id, bow.pile, bow.sigil]).toEqual([id, undefined, undefined]);
		}
	});

	it.each([true, false])('begins to count its half an hour as it falls, and a single arrow has no end (by the player: %s)', (ours) => {
		const id = short();
		const { drops, e, ends, game } = fallen(id);
		expect(carried(game, e).lacks.map(({ ref }) => ref)).toContain(ARROW);
		drops.clock.now += 5000;
		const [bows, arrows] = ends(ours);
		expect([bows, arrows, drops.items.every((item) => drops.lain(item) === 0)]).toEqual([1, quiverful(id), true]);
		drops.update(LIES - 1, { x: 90, y: 0, z: 90 });
		expect(drops.items.some(({ ref }) => ref === BOW)).toBe(true);
		drops.update(1, { x: 90, y: 0, z: 90 });
		expect(drops.items.filter(({ ref }) => ref === ARROW)).toHaveLength(quiverful(id));
		expect(drops.items.filter(({ ref }) => ref !== ARROW)).toEqual([]);
	});

	it('begins to count what one of the player’s own had on them as their body goes', async () => {
		const { remove } = await vi.importActual<typeof import('./systems/foes')>('./systems/foes');
		const [pack, theirs] = [bare(), bare()];
		theirs.add(POTION, 2);
		const drops = new Drops({ ground: () => 0, collide: () => {} } as never);
		tally.opens({ pack, skills: new Skills() });
		theirs.pile = tally.calls();
		const foe = { kind: 'bandit', fallen: {}, middle: new Vector3(), figure: { rotation: { y: 0 } }, at: new Vector3(), limbs: [], print: null, dispose: () => {}, gone: 0 };
		const game = { ecs: createWorld(), lies: { dungeon: { drops, gore: { forget: () => {} } } }, pack, drops } as unknown as Game;
		const e = enlist(game, { who: { id: 'ally 0' }, foe, body: { dispose: () => {} } } as unknown as Made, 'ally');
		Carries[e] = theirs;
		drops.clock.now += 5000;
		remove(game, e);
		expect(drops.items.map((item) => [item.ref, item.pile, drops.lain(item)])).toEqual(Array(2).fill([POTION, theirs.pile, 0]));
		drops.update(LIES, { x: 90, y: 0, z: 90 });
		expect(drops.items).toEqual([]);
	});

	it('has no body of an archer who was killed after a load', () => {
		const first = fallen(FULL);
		expect(first.ends(true)).toEqual([1, first.n]);
		const [x, z] = FULL.split(',').map(Number);
		const who = { id: FULL, kind: 'bandit' as const, at: { x: 0, z: 0 }, yaw: 0, gone: 0 };
		const near = { near: () => [{ bx: x, bz: z }], block: () => ({ foes: [{ x: 9, z: 0 }, { x: 0, z: 0 }] }) } as never;
		const alive = new Haunts(near);
		expect(alive.next(who.at, new Set())?.id).toBe(FULL);
		expect(new Haunts(near, alive.keep([{ who, dead: true }])).next(who.at, new Set())?.id).not.toBe(FULL);
	});

	it('has no second bow of an archer whose own was taken, or was there to be taken and seen', () => {
		const took = fallen(ROOM, 'skeleton');
		took.searches((theirs) => theirs.give(theirs.grid.placed.find(({ item }) => item.item_ref === BOW)!, took.pack));
		expect(took.ends(true)).toEqual([0, took.n]);
		const changed = fallen(ROOM, 'skeleton');
		changed.searches((theirs) => {
			const [mine] = changed.pack.grid.placed;
			theirs.give(theirs.grid.placed.find(({ item }) => item.item_ref === BOW)!, changed.pack);
			changed.pack.give(mine, theirs);
		});
		expect(changed.ends(true)).toEqual([1, changed.n]);
		expect(changed.drops.items.find(({ ref }) => ref === BOW)!.sigil).toBe('sigil-of-the-edge');
		const seen = fallen(ROOM, 'skeleton');
		seen.searches();
		expect(seen.ends(true)).toEqual([1, seen.n]);
	});

	it.each([true, false])('has what had no room in the bag still show and lie there once somebody has looked (by the player: %s)', (ours) => {
		for (const [id, kind] of [[FULL, 'bandit'], [SHORT, 'bandit']]) {
			const o = fallen(id, kind);
			const { spoils } = Enemy[o.e];
			const theirs = o.searches();
			o.searches();
			expect([!!spoils.bow, spoils.arrows], id).toEqual([true, o.n]);
			// What was in the bag is taken, and what was not stays.
			const n = theirs.count(ARROW);
			const laid = theirs.grid.placed.find(({ item }) => item.item_ref === ARROW);
			if (laid) o.searches(() => theirs.give(laid, o.pack));
			const left = o.n - (n - theirs.count(ARROW));
			expect([!!spoils.bow, spoils.arrows], id).toEqual([true, left]);
			expect(o.ends(ours), id).toEqual([1, left]);
		}
	});

	it.each([[true, null], [true, { kind: 'foe', id: '1 x' }], [false, { kind: 'foe', id: '1 x' }]] as [boolean, Place | null][])('and so where it falls again and is gone (%s, %j)', (named, from) => {
		const { game, theirs, lies } = body(named);
		const dead = new Dead(game);
		const foe = { fallen: {}, middle: new Vector3(), figure: {} };
		Enemy[3] = foe as never;
		In[3] = 'valley';
		dead.all.push({ foe, pack: theirs, from, place: 'valley', e: 3, left: 0, lies: 9 } as never);
		dead.update(0.1);
		expect(dead.all).toEqual([]);
		const pelt = lies().find(([ref]) => ref === PELT)!;
		expect(pelt.slice(1)).toEqual(from ? [undefined, from.id] : [expect.not.stringMatching(theirs.pile!), undefined]);
		expect(lies().filter(([, pile]) => pile === theirs.pile)).toHaveLength(named ? 2 : 0);
	});
});
