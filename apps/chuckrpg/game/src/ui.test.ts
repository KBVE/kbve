import { AnimationClip, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Foe } from './foe';
import { body } from './skeleton.fixture';
import { SPAN, bearing, opened, seenOf, type View } from './ui';

describe('the compass', () => {
	it('has what is ahead in the middle, whichever way the player faces, and what is right of them to the right', () => {
		for (const yaw of [0, 1, 3, -2, 7]) {
			const [ahead, right] = [[-Math.sin(yaw), -Math.cos(yaw)], [Math.cos(yaw), -Math.sin(yaw)]];
			expect(bearing(yaw, ahead[0] * 4, ahead[1] * 4)).toBeCloseTo(0, 6);
			expect(bearing(yaw, ahead[0] + right[0] * 0.5, ahead[1] + right[1] * 0.5)).toBeCloseTo(Math.atan(0.5) / SPAN, 6);
			expect(bearing(yaw, -ahead[0], -ahead[1])).toBeNull();
		}
	});
});

describe('how far from falling someone is', () => {
	it('goes by the worst part they need to stand, and not by an arm', () => {
		const f = new Foe(body(), new AnimationClip('idle', 1, []));
		const limb = (name: string) => f.limbs.find((l) => l.name === name)!;
		expect(f.left).toBe(1);
		limb('upperarm_l').health = 0;
		expect(f.left).toBe(1);
		limb('thigh_l').health = 1;
		expect(f.left).toBeCloseTo(0.25, 6);
		f.cut(limb('thigh_l'), 0.5, new Vector3(1, 0, 0));
		f.cut(limb('thigh_l'), 0.5, new Vector3(1, 0, 0));
		expect(f.left).toBe(0);
	});
});

it('looks the same while whoever is about moves by less than a pixel of the compass, or is off it', () => {
	const view = (dx: number, behind = 5, kind: 'mount' | 'altar' = 'mount') =>
		JSON.stringify(seenOf({ yaw: 0, marks: [{ dx, dz: -20, kind }, { dx: 1, dz: behind, kind: 'mount' }], near: [{ dx, dz: -20, ally: true }], lairs: [] } as unknown as View));
	expect(view(1.02)).toBe(view(1));
	expect(view(1, 9)).toBe(view(1));
	expect(view(2)).not.toBe(view(1));
	expect(view(1, 5, 'altar')).not.toBe(view(1));
});

describe('an open window', () => {
	const view = (more: object) => ({ yaw: 0, marks: [], near: [], lairs: [], dead: false, rest: null, map: null, menu: null, book: null, pointer: null, ...more }) as unknown as View;
	const seen = (more: object) => JSON.stringify(seenOf(view(more)));

	it('has nothing else drawn again for the pointer, or for what changes in it', () => {
		const menu = { on: null };
		expect(seen({ menu, pointer: { x: 1, y: 2 } })).toBe(seen({ menu: { on: 'shut' }, pointer: { x: 9, y: 9 } }));
		expect(seen({ menu })).not.toBe(seen({}));
	});

	it('is told without the pointer, and is none under a map, a pause or death', () => {
		const menu = { on: null };
		expect(opened(view({ menu }))).toBe(menu);
		for (const over of [{ map: {} }, { rest: {} }, { dead: true }, { menu: null }]) expect(opened(view({ menu, ...over }))).toBeNull();
	});
});
