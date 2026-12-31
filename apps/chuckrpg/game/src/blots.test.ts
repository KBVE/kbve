import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Blots, under } from './blots';

const slope = { ground: ({ x }: { x: number }) => x / 2 };

describe('a mark on the ground', () => {
	it('lies on what is under it, as that slopes', () => {
		const on = under(slope, new Vector3(2, 1.8, 0))!;
		expect(on.at.y).toBe(1);
		expect(on.normal.x / on.normal.y).toBeCloseTo(-0.5);
	});

	it('is not left far below, or on water', () => {
		expect(under(slope, new Vector3(2, 4, 0))).toBeNull();
		expect(under({ ...slope, wade: () => 0.3 }, new Vector3(2, 1.1, 0))).toBeNull();
	});

	it('is gone in time, and all at once where the player goes elsewhere', () => {
		const blots = new Blots();
		blots.lay('rime', new Vector3(), new Vector3(0, 1, 0), 1, 5);
		blots.show(6, true);
		expect(blots.mesh.visible).toBe(true);
		blots.show(60, true);
		expect(blots.mesh.visible).toBe(false);
		blots.lay('scorch', new Vector3(), new Vector3(1, 0, 0), 1, 60);
		blots.clear();
		blots.show(61, false);
		expect(blots.mesh.visible).toBe(false);
	});
});
