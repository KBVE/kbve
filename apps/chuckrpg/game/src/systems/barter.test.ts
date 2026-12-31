import { PerspectiveCamera } from 'three';
import { describe, expect, it, vi } from 'vitest';
import type { Game } from '../game';
import { partner, proposes } from './barter';

const torch = vi.hoisted(() => ({ hangs: null as object | null }));
vi.mock('./torch', () => ({ hanging: () => torch.hangs }));

function make(others: Partial<Game['others'][number]>[] = [{}], more: object = {}) {
	const camera = new PerspectiveCamera();
	camera.position.set(0, 1.7, 0);
	camera.updateMatrixWorld();
	const asked: unknown[][] = [];
	const walls = { hit: null as object | null };
	const game = {
		barter: { ask: (...all: unknown[]) => asked.push(all) }, feet: { x: 0, y: 0, z: 0 }, hands: {}, fray: { calm: true }, carries: null, rides: false, outside: true, steed: false,
		stage: { camera }, ground: { struck: () => walls.hit },
		others: others.map((one, i) => ({ id: i + 1, x: 0, y: 0, z: -4, name: `P${i + 1}`, dead: false, ...one })), ...more,
	} as unknown as Game;
	return { asked, game, walls };
}
const who = (...of: Parameters<typeof make>) => partner(make(...of).game)?.name ?? null;

describe('whom the player could trade with', () => {
	it('is another player who is looked at within six metres', () => {
		expect([who(), who([{ z: -5.9 }]), who([{ z: -6.1 }]), who([{ z: 4 }]), who([{ x: 2 }]), who([{ y: 5, z: -4 }]), who([{ dead: true }])]).toEqual(['P1', 'P1', null, null, null, null, null]);
	});

	it('is the one looked at most squarely', () => {
		expect(who([{ x: 0.5, z: -2 }, { x: 0.1, z: -4 }])).toBe('P2');
	});

	it('is nobody for a guest or without a line, in a fight, with full hands, beside a horse or a torch, or through a wall', () => {
		for (const no of [{ barter: null }, { fray: { calm: false } }, { carries: {} }, { hands: { gathers: {} } }, { hands: { works: {} } }, { rides: true }, { steed: true }]) expect(who([{}], no), JSON.stringify(no)).toBeNull();
		torch.hangs = {};
		expect(who()).toBeNull();
		torch.hangs = null;
		const { game, walls } = make();
		walls.hit = {};
		expect(partner(game)).toBeNull();
	});

	it('is asked by their number', () => {
		const { asked, game } = make();
		expect([proposes(game), asked]).toEqual([true, [[1, 'P1']]]);
		expect(proposes(make([]).game)).toBe(false);
	});
});
