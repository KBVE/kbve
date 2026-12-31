import { Mesh, Object3D, PerspectiveCamera } from 'three';
import { describe, expect, it } from 'vitest';
import { Forest } from './forest';
import type { Sun } from './day';
import { Sighted } from './sighted';
import type { Tree } from './valley';

describe('what is left out before it is made ready to be drawn', () => {
	it('is what a camera does not see, and only for that camera', () => {
		const all = new Sighted();
		const [ahead, always] = [new Mesh(), new Mesh()];
		all.put(ahead, (camera) => camera.position.x > 0);
		all.add(always);
		const seen = (x: number) => {
			const camera = new PerspectiveCamera();
			camera.position.x = x;
			// As the renderer does.
			expect(all.isLOD && all.autoUpdate).toBe(true);
			all.update(camera);
			return [ahead.visible, always.visible];
		};
		// All of it once, while the game is loading.
		expect(seen(-1)).toEqual([true, true]);
		expect(seen(-1)).toEqual([false, true]);
		expect(seen(1)).toEqual([true, true]);
	});

	it('is every kind of tree of which there are none, until there are', () => {
		const forest = new Forest({ uniforms: {} } as Sun);
		const shown = () => forest.children.filter((m: Object3D) => m.visible).length;
		const tree = { x: 0, y: 0, z: 0, yaw: 0, size: 1, kind: 0, from: 0, to: 0, turned: 0, own: 0, sunk: 0 } as unknown as Tree;
		forest.plant([{ ...tree, x: 5000 }]);
		forest.look(new Object3D().position, true);
		expect(shown()).toBe(0);
		forest.plant([tree]);
		forest.look(new Object3D().position, true);
		expect(shown()).toBeGreaterThan(0);
		expect(shown()).toBeLessThan(6);
	});
});
