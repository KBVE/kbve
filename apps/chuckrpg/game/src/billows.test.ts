import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { BILLOWS, Billows } from './billows';

describe('the billows of a fireball', () => {
	it('stand on the ground under where it burst, swell and are gone', () => {
		const b = new Billows();
		b.update(0.1);
		expect(b.blast.visible).toBe(false);
		b.bursts(new Vector3(1, 3, 0), 0.8, 0.6);
		b.update(0.05);
		const { uBall, uMiddle } = b.blast.material.uniforms;
		expect(uMiddle.value.y).toBeCloseTo(2.4);
		const was = uBall.value.x;
		b.update(0.4);
		expect(uBall.value.x).toBeGreaterThan(was);
		b.update(BILLOWS);
		expect(b.blast.visible).toBe(false);
	});

	it('hang in the air where the ground is far below', () => {
		const b = new Billows();
		b.bursts(new Vector3(0, 9, 0), 0.8, 9);
		expect(b.blast.material.uniforms.uMiddle.value.y).toBeGreaterThan(7.5);
	});

	it('are a ball that rolls until it lands', () => {
		const b = new Billows();
		b.rolls(new Vector3(), new Vector3(0, 0, 1), 0.17, 1);
		expect(b.ball.visible).toBe(true);
		b.rolls(null);
		expect(b.ball.visible).toBe(false);
	});
});
