import { createWorld } from 'bitecs';
import { PerspectiveCamera, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Boons } from '../boons';
import { DAY } from '../clock';
import type { Game } from '../game';
import { Life } from '../health';
import { spelldb } from '../rows';
import { VENOM } from '../spider';
import { Skin } from './barrier';
import { HOLDS, Shelter, holyShield } from './holy-shield';
import { looked, share } from './laid';
import { runs, unseen } from './rally';

describe('whom a spell is laid on', () => {
	const from = { x: 0, z: 0 };
	const way = { x: 0, z: -2 };
	it('is the one nearest the middle of the view', () => expect(looked(from, way, [{ x: 0.5, z: -2 }, { x: -0.1, z: -3 }], 4)).toBe(1));
	it('is nobody who is too far off, to the side or behind', () => expect(looked(from, way, [{ x: 0, z: -4.5 }, { x: 1, z: -2 }, { x: 0, z: 2 }], 4)).toBe(-1));
	it('mends an ally by as much of them as a draught would', () => {
		expect(share(0)).toBe(0);
		expect(share(3)).toBeGreaterThan(0);
		expect(share(1000)).toBe(1);
	});
});

describe('a barrier', () => {
	const { power } = spelldb.barrier;
	it('takes blows whole until it is spent, and lets through what is over', () => {
		const skin = new Skin(power, 15);
		expect(skin.softens(power - 5)).toBe(0);
		expect(skin.share()).toBeCloseTo(5 / power);
		expect(skin.broken).toBe(false);
		expect(skin.softens(8)).toBe(3);
		expect([skin.broken, skin.left, skin.share(), skin.hits]).toEqual([true, 0, 0, 2]);
	});
	it('keeps the player from being hurt while it holds, and no longer', () => {
		const life = new Life();
		const was = life.now;
		life.wards.set('barrier', new Skin(power, 1));
		expect(life.hurt(power)).toBe(false);
		expect(life.now).toBe(was);
		life.hurt(4);
		expect(life.now).toBe(was - 4);
	});
	it('knows where the blow came from', () => {
		const skin = new Skin(power, 15, () => new Vector3(1, 0, 0));
		skin.softens(1);
		expect(skin.way.x).toBe(1);
	});
});

describe('a holy shield', () => {
	it('softens each blow by its power, and never all of it', () => {
		const ward = new Shelter(4, 10);
		expect([10, 5, 4, 1, 0.5, 0].map((harm) => ward.softens(harm))).toEqual([6, 1, 1, 1, 0.5, 0]);
	});
	it('keeps weak venom from taking hold for as long as it lasts, and not what is worse', () => {
		const life = new Life();
		expect(life.shuns(VENOM)).toBe(false);
		life.wards.set('holy-shield', new Shelter(4, 10));
		expect([VENOM, { much: 2, left: 6 }, { much: 2.1, left: 6 }].map((v) => life.shuns(v))).toEqual([true, true, false]);
		life.fades(10);
		expect(life.shuns(VENOM)).toBe(false);
	});
	it('ends weak venom that already works in whom it is laid on, and nothing else that ails them', () => {
		const game = { life: new Life(), boons: new Boons(), ecs: createWorld(), feet: new Vector3(), fellows: [], stage: { camera: new PerspectiveCamera() } } as unknown as Game;
		game.boons.ails.set('venom', { ...VENOM }).set('raw', { much: 0.4, left: 25 });
		holyShield.does(game, null as never, null as never).looses!({ own: true, power: 1, foot: game.feet } as never, null as never);
		expect([...game.boons.ails.keys()]).toEqual(['raw']);
	});
	it('shows how much of its time is left', () => {
		const ward = new Shelter(4, 10);
		ward.left = 2.5;
		expect(ward.share()).toBe(0.25);
	});
	it('holds for the hours of its row by the world\'s clock', () => {
		expect(HOLDS).toBeCloseTo((spelldb['holy-shield'].duration_ms / 3_600_000) * (DAY / 24));
	});
});

describe('a call to the camp', () => {
	const from = { x: 0, z: 0 };
	it('is answered from out of sight, by the first way there is', () => expect(unseen([null, { x: 9, z: 0 }, { x: 0, z: 8 }, { x: 0, z: 9 }], from, (at) => at.x > 0)).toEqual({ x: 0, z: 8 }));
	it('is never answered from right beside the player if there is further', () => expect(unseen([{ x: 1, z: 0 }, { x: 7, z: 0 }], from, () => false)).toEqual({ x: 7, z: 0 }));
	it('is answered from furthest off if all is in sight', () => expect(unseen([{ x: 5, z: 0 }, { x: 9, z: 0 }, { x: 6, z: 0 }], from, () => true)).toEqual({ x: 9, z: 0 }));
	it('has nowhere to be answered from if there is no way', () => expect(unseen([null], from, () => false)).toBeNull());
	it('rings out and never back', () => {
		const all = [-1, 0, 0.2, 0.5, 0.9, 1, 2].map(runs);
		expect(all).toEqual([...all].sort((a, b) => a - b));
		expect([all[0], all[6]]).toEqual([0, 1]);
	});
});
