import { addComponent, addEntity, createWorld } from 'bitecs';
import { PerspectiveCamera, Vector3 } from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Bulk, Enemy, Hide, In, Side, Struck, type Game } from '../game';
import { suffered, suffers } from '../hurts';
import { Tallies } from '../tallies';
import { rig } from '../rig.fixture';
import { Spider } from '../spider';
import { tallies } from './tallies';

const model = await rig('spider');

type Who = { at: Vector3; left: number };
let drawn: Tallies;
beforeEach(() => {
	vi.spyOn(Tallies.prototype, 'ready').mockImplementation(() => {});
	vi.spyOn(Tallies.prototype, 'update').mockImplementation(function (this: Tallies) {
		drawn = this;
	});
});
afterEach(() => {
	vi.restoreAllMocks();
	suffered();
	for (const c of [Struck, Enemy, Side, In, Hide, Bulk]) c.length = 0;
});

function set(wall = false) {
	const ecs = createWorld();
	const game = { ecs, feet: new Vector3(), stage: { camera: new PerspectiveCamera(), under: null }, outside: true, realm: { in: false }, minions: [], sights: null, awake: true, map: null, life: { dead: null }, ground: { struck: () => (wall ? { at: new Vector3() } : null) } } as unknown as Game;
	const put = (z: number, side: 'foe' | 'ally' | undefined) => {
		const e = addEntity(ecs);
		const who: Who = { at: new Vector3(0, 0, z), left: 1 };
		for (const c of [Struck, Enemy, Side, In]) addComponent(ecs, e, c);
		Struck[e] = Enemy[e] = who as never;
		In[e] = 'valley';
		if (side) Side[e] = side;
		return { e, who };
	};
	const run = tallies(game);
	const go = (s: number) => {
		for (let i = 0; i < s * 60; i++) run(1 / 60, 0);
	};
	const cut = (who: Who, much: number, left: number) => {
		who.left = left;
		suffers(who, much, who.at);
	};
	return { game, put, go, cut };
}

describe('what everyone has left', () => {
	it('is seen once they are hurt, and not long after that', () => {
		const { put, go, cut } = set();
		const [a, b] = [put(4, 'foe'), put(5, 'foe')];
		go(1);
		expect(drawn.bars).toEqual([]);
		cut(a.who, 4, 0.6);
		go(0.02);
		expect(drawn.bars).toMatchObject([{ left: 0.6, was: 1 }]);
		expect(drawn.numbers).toMatchObject([{ of: a.who, much: 4 }]);
		expect(b.who.left).toBe(1);
		go(7);
		expect(drawn.bars).toEqual([]);
	});

	it('is seen when another player hurts them, which nothing here tells of', () => {
		const { put, go } = set();
		const { who } = put(4, 'foe');
		go(0.1);
		who.left = 0.8;
		go(0.02);
		expect(drawn.bars).toMatchObject([{ left: 0.8, was: 1 }]);
		expect(drawn.numbers).toEqual([]);
	});

	it('is not taken for a fresh hurt on one who was hurt before they were met', () => {
		const { put, go } = set();
		put(4, 'foe').who.left = 0.5;
		go(0.1);
		expect(drawn.bars).toEqual([]);
	});

	it('is seen on whoever is looked at', () => {
		const { game, put, go } = set();
		const { e } = put(4, 'foe');
		game.sights = e;
		go(0.1);
		expect(drawn.bars).toMatchObject([{ left: 1 }]);
	});

	it('is under the ceiling over a spider that hangs there, and over it all the way down', () => {
		const { game, put, go } = set();
		const ROOF = 3.4;
		game.ground.struck = (_, to) => (to.y > ROOF ? { at: new Vector3() } : null) as never;
		const { e } = put(4, 'foe');
		const land = { ground: () => 0, reach: (at: Vector3) => at, step: (at: Vector3) => at, toward: () => null, clear: () => true, sees: () => true };
		const s = new Spider(model.body(), model.clips, land as never, ROOF);
		Struck[e] = Enemy[e] = s as never;
		game.sights = e;
		let was = Infinity;
		for (const prey of [null, new Vector3(0, 0, 1)])
			for (let i = 0; i < 90; i++) {
				s.update(1 / 60, prey);
				go(0.03);
				expect(drawn.bars.length, `${prey && 'as it falls'} ${s.at.y}`).toBe(1);
				const { y } = drawn.bars[0].at;
				expect(y).toBeLessThan(ROOF);
				expect(y).toBeLessThanOrEqual(was);
				was = y;
			}
		expect([s.at.y, was]).toEqual([0, expect.closeTo(0.6)]);
	});

	it('is not told of friends, those who live there or horses, though what they lose is', () => {
		const { game, put, go, cut } = set();
		cut(put(4, 'ally').who, 4, 0.5);
		cut(put(4, undefined).who, 4, 0.5);
		const horse = addEntity(game.ecs);
		for (const c of [Hide, Bulk, In]) addComponent(game.ecs, horse, c);
		[Hide[horse], Bulk[horse], In[horse]] = [{ bones: [], low: 0, high: 2, dead: () => false, hurt() {} }, { at: new Vector3(1, 0, 3), r: 1, weight: 1 }, 'valley'];
		suffers(Hide[horse], 6, Bulk[horse].at);
		go(0.02);
		expect(drawn.bars).toEqual([]);
		expect(drawn.numbers.map((n) => n.whose)).toEqual(['friend', 'friend', 'friend']);
	});

	it('is not seen through walls, from far off or once they are down', () => {
		const hid = set(true);
		hid.cut(hid.put(4, 'foe').who, 4, 0.5);
		hid.go(0.02);
		expect([drawn.bars, drawn.numbers]).toEqual([[], []]);
		const { put, go, cut } = set();
		cut(put(40, 'foe').who, 4, 0.5);
		go(0.02);
		expect([drawn.bars, drawn.numbers]).toEqual([[], []]);
		cut(put(4, 'foe').who, 12, 0);
		go(0.02);
		expect(drawn.bars).toMatchObject([{ left: 0, was: 1 }]);
		go(1);
		expect(drawn.bars).toEqual([]);
	});

	it('is let go of when the player goes to another place', () => {
		const { game, put, go, cut } = set();
		cut(put(4, 'foe').who, 4, 0.5);
		go(0.02);
		game.outside = false;
		go(0.02);
		expect([drawn.bars, drawn.numbers]).toEqual([[], []]);
	});
});
