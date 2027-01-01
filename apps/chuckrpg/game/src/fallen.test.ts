import { addComponent, createWorld } from 'bitecs';
import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { GEAR, arrayed, bag, strips, sworded } from './ally';
import { Fray, type Fighter } from './fray';
import { Body, Carries, Enemy, type Game } from './game';
import { ARROW, BOW, Pack, type Ref } from './pack';
import { SHARED } from './save';
import { Skills } from './skill';
import { blocks } from './sources';
import { enlist, falls, lamented, quivered, remove, type Made } from './systems/foes';
import { lays, tally } from './tally';
import { Warren } from './warren';

const refs = (pack: Pack) => pack.grid.placed.map(({ item }) => item.item_ref).sort();

describe('an ally who falls', () => {
	it.each(['ally 0', 'ally 1'])('has all it had on its body, and nothing when it comes back (%s)', (id) => {
		const { kept } = new Pack();
		bag(kept, id).add(ARROW, 7);
		const had = [...arrayed(kept, id), bag(kept, id)].flatMap(refs).sort();
		const body = strips(kept, id);
		expect(refs(body)).toEqual(had);
		expect(body.count(ARROW)).toBe(7);
		const again = JSON.parse(JSON.stringify(kept)) as typeof kept;
		expect([...arrayed(again, id), bag(again, id)].flatMap(refs)).toEqual([]);
		expect(sworded(again, id)).toBeNull();
	});

	it('keeps on what it has a sigil or wear on', () => {
		const { kept } = new Pack();
		const [sword] = arrayed(kept, 'ally 0')[GEAR.indexOf('main_hand')].grid.placed;
		Object.assign(sword.item, { wear: 5, sigil: 'sigil-of-the-edge' });
		const { item } = strips(kept, 'ally 0').grid.placed.find((p) => p.item.item_ref === sword.item.item_ref)!;
		expect(item).toMatchObject({ wear: 5, sigil: 'sigil-of-the-edge' });
	});

	it('leaves what was not taken where it lay, once', () => {
		const laid: Ref[] = [];
		const lie = { gore: { forget: () => {} }, drops: { lay: (ref: Ref) => laid.push(ref) } };
		const pack = new Pack();
		const game = { ecs: createWorld(), pack, lies: { dungeon: lie, valley: { ...lie, drops: { lay: () => expect.unreachable() } } }, realm: { in: false }, outside: false } as unknown as Game;
		const foe = { kind: 'bandit', at: new Vector3(), middle: new Vector3(2, 0, 3), figure: { rotation: { y: 0 } }, limbs: [], gone: 0, print: null, fallen: null as object | null, dispose: () => {} };
		const e = enlist(game, { who: { id: 'ally 0' }, foe, body: { dispose: () => {} } } as unknown as Made, 'ally');
		expect([falls(e), lamented(game)]).toEqual([false, ['ally 1']]);
		foe.fallen = {};
		expect([falls(e), lamented(game)]).toEqual([true, ['ally 0', 'ally 1']]);
		addComponent(game.ecs, e, Carries);
		Carries[e] = strips(pack.kept, 'ally 0');
		const [taken] = Carries[e].grid.placed;
		Carries[e].give(taken, pack);
		const left = refs(Carries[e]);
		remove(game, e);
		expect([laid.sort(), Enemy[e], Body[e], Carries[e]]).toEqual([left, undefined, undefined, undefined]);
	});
});

describe('the cold', () => {
	const blow = (brisk?: number) => {
		let [frames, done] = [0, false];
		const body: Fighter = {
			at: new Vector3(0, 0, 1.2), figure: { rotation: { y: Math.PI } }, hits: 0, by: null, armed: true, reach: 1.2, blows: 1, stopped: 0, brisk,
			walk: () => {}, face: () => {},
			raise: (t) => {
				if (t === null) done ||= frames > 0;
				else if (!done) frames++;
			},
		};
		const fray = new Fray(() => 'foe', { sees: () => true, way: () => null }, () => 0.5);
		for (let i = 0; i < 60 * 20 && !done; i++) fray.update(1 / 60, new Map([[0, body]]), { at: new Vector3(), yaw: 0, dead: false });
		return frames;
	};
	it('has a blow take twice as long', () => {
		const plain = blow();
		expect(plain).toBeGreaterThan(20);
		expect(blow(0.5) / plain).toBeCloseTo(2, 1);
	});
});

describe('a dead archer', () => {
	const archer = (id: string, seed = SHARED) => {
		const game = { ecs: createWorld(), warren: { seed } } as unknown as Game;
		const foe = { kind: 'bandit', at: new Vector3(), figure: { rotation: { y: 0 } }, spoils: { bow: {}, arrows: 5 }, fallen: {} };
		return { game, e: enlist(game, { who: { id }, foe, body: {} } as unknown as Made, 'foe') };
	};
	const known = () => {
		for (const [bx, bz, { foes }] of blocks(new Warren(SHARED))) if (foes.length) return `${bx},${bz},0`;
		throw new Error('nobody is there');
	};

	it('has a bow and arrows that are from them, if the zone knows them', () => {
		const id = known();
		const from = { kind: 'foe', id };
		const { game, e } = archer(id);
		expect(quivered(game, e)).toEqual([{ ref: BOW, count: 1, from }, { ref: ARROW, count: 5, from }]);
		for (const [far, seed] of [['9999,9999,0', SHARED], [id, 5]] as const) {
			const { game, e } = archer(far, seed);
			expect(quivered(game, e)).toEqual([{ ref: BOW, count: 1 }, { ref: ARROW, count: 5 }]);
		}
	});

	it('has the arrows that the player put there still be of that pile', () => {
		const id = known();
		const { game, e } = archer(id);
		const pack = new Pack({ grids: { pack: { width: 10, height: 6, placed: [] } }, worn: { by_slot: {} } });
		pack.add(ARROW, 2);
		tally.strays = () => [];
		tally.opens({ pack, skills: new Skills() });
		addComponent(game.ecs, e, Carries);
		Carries[e] = Object.assign(new Pack(), { pile: tally.calls() });
		for (const [ref, count] of [[BOW, 1], [ARROW, 3]] as const) Carries[e].add(ref, count);
		lays(() => (pack.take(ARROW), pack.take(ARROW), Carries[e].add(ARROW, 2)), Carries[e].pile);
		expect(quivered(game, e).slice(1)).toEqual([{ ref: ARROW, count: 2, pile: Carries[e].pile }, { ref: ARROW, count: 3, from: { kind: 'foe', id } }]);
		delete Carries[e];
	});
});
