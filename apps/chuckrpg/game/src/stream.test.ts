import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { heavens } from './day';
import { Spray, Stream, falls } from './stream';

const DT = 1 / 60;

describe('water that runs out of a pipe', () => {
	it('lands once it has had time to fall, and is gone as long after it stops', () => {
		const s = new Stream(0.02);
		s.aim(0.3, 1);
		const lasts = (runs: boolean, until: () => boolean) => {
			let t = 0;
			for (; t < 3 && !until(); t += DT) s.update(DT, runs);
			return t;
		};
		expect(s.mesh.visible).toBe(false);
		expect(lasts(true, () => s.lands)).toBeCloseTo(falls(1), 1);
		for (let i = 0; i < 100; i++) s.update(DT, true);
		expect(s.lands).toBe(true);
		expect(lasts(false, () => !s.mesh.visible)).toBeCloseTo(falls(1), 1);
		s.update(DT, true);
		expect(s.lands).toBe(false);
	});
	it('throws up drops that are seen no longer than they last', () => {
		const spray = new Spray();
		heavens.uNow.value = 5;
		spray.burst(new Vector3(), new Vector3(0, 1, 0), 200, 1, 0.4);
		spray.update();
		expect(spray.mesh.visible).toBe(true);
		heavens.uNow.value = 5.5;
		spray.update();
		expect(spray.mesh.visible).toBe(false);
		heavens.uNow.value = 0;
	});
});
