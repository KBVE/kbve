import { AnimationClip, Object3D, PerspectiveCamera, Vector3 } from 'three';
import { expect, it, vi } from 'vitest';
import { Foe } from '../foe';
import type { Game } from '../game';
import { body } from '../skeleton.fixture';
import { muster } from './foes';

vi.mock('../shadow', async (real) => ({ ...(await real<typeof import('../shadow')>()), ghost: () => new Object3D() }));
vi.mock('../sever', async (real) => ({
	...(await real<typeof import('../sever')>()),
	Remains: class {
		show() {}
		dress() {}
	},
}));

// Another player's facing is as unbounded: the zone lets through what is under 1e4.
it.each([0, 3, 63.7, -105.6, -9999, 9999, NaN, null as unknown as number])('has one who faces %d stand where they are, as fit to go on as any', (yaw) => {
	const asked: number[] = [];
	const game = {
		fights: undefined, kinds: { bandit: {} }, hands: { left: { fist: [] }, right: { fist: [] } }, stage: { world: new Object3D(), camera: new PerspectiveCamera() },
		ground: { ground: () => 0, collide: ({ x, z }: { x: number; z: number }) => void asked.push(x, z), struck: () => null },
		figures: { copy: () => body(), clip: (name: string) => new AnimationClip(name, 1, []), clothe: () => ({ worn: [], covers: new Set() }) },
	} as unknown as Game;
	const passes = vi.spyOn(Foe.prototype, 'update');
	const { foe } = muster(game, { id: 'ally 0', kind: 'bandit', at: { x: -13.1, z: 94.8 }, yaw, gone: 0 }, 'ally', [], { skin: null } as never);
	const [[dt]] = passes.mock.calls;
	passes.mockRestore();
	expect(dt).toBeGreaterThanOrEqual(0);
	expect(dt).toBeLessThan(5);
	for (let i = 0; i < 60; i++) {
		foe.face(new Vector3(-13.1 + Math.sin(i), 1.6, 94.8 + Math.cos(i)));
		foe.update(1 / 60, new Vector3(0, 1.6, 90));
	}
	const heads = foe.figure.getObjectByName('head')!.getWorldPosition(new Vector3()).toArray();
	expect([...asked, ...foe.at.toArray(), ...heads].every(Number.isFinite)).toBe(true);
	expect(Math.hypot(foe.at.x + 13.1, foe.at.z - 94.8)).toBeLessThan(0.5);
	expect(Math.abs(foe.figure.rotation.y)).toBeLessThanOrEqual(Math.PI);
});
