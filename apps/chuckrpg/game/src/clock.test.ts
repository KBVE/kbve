import { describe, expect, it } from 'vitest';
import { DOWNS, MORNING, UPS, hourly, way } from './clock';

describe('the sky', () => {
	const day = Array.from({ length: 24 * 60 }, (_, i) => i / 60);

	it('has the sun up by day and down by night', () => {
		expect(hourly(12).sunAt.y).toBeGreaterThan(0.85);
		expect(hourly(0).sunAt.y).toBeLessThan(-0.5);
		expect(hourly(MORNING).sunAt.y).toBeGreaterThan(0.3);
		expect(hourly(12).night).toBe(0);
		expect(hourly(0).night).toBe(1);
	});

	it('starts its path where the sun comes up', () => {
		for (const at of [UPS, DOWNS]) expect(way(at).y).toBeCloseTo(0, 1);
		for (const h of day) expect(way(hourly(h).angle).distanceTo(hourly(h).key)).toBeLessThan(1e-6);
	});

	it('changes without a jump, and shadows turn only when none is thrown', () => {
		for (const h of day) {
			const [a, b] = [hourly(h), hourly(h + 1 / 60)];
			for (const k of ['zenith', 'haze', 'glow', 'sun', 'sky', 'cloud'] as const) a[k].forEach((v, i) => expect(Math.abs(b[k][i] - v)).toBeLessThan(0.04));
			expect(Math.abs(a.cover - b.cover)).toBeLessThan(0.02);
			if (a.key.distanceTo(b.key) > 0.1) expect(Math.max(...a.sun, ...b.sun)).toBeLessThan(0.01);
		}
	});

	it('takes its time over dawn and dusk', () => {
		const light = (h: number) => hourly(h).haze.reduce((a, b) => a + b);
		const [least, most] = [light(0), light(12)];
		const between = day.filter((h) => light(h) > least + (most - least) * 0.03 && light(h) < least + (most - least) * 0.97);
		for (const half of [between.filter((h) => h < 12), between.filter((h) => h > 12)]) expect(half.length / 60).toBeGreaterThan(4);
	});

	it('is never so dark that nothing can be seen', () => {
		for (const h of day) expect(hourly(h).sky[1]).toBeGreaterThan(0.15);
	});

	it('leaves enough light in the shade to see by at dawn and dusk, and less at night, when it is blue', () => {
		const shade = (hours: number) => hourly(hours).sky.reduce((a, b) => a + b) / 3;
		for (const h of [6.5, 18]) expect(shade(h)).toBeGreaterThan(0.6);
		expect(shade(0)).toBeLessThan(shade(18) * 0.75);
		const [r, , b] = hourly(0).sky;
		expect(b).toBeGreaterThan(r * 1.5);
	});

	it('is the same a day later, but for its clouds', () => {
		const { cover: _, ...a } = hourly(5);
		const { cover: __, ...b } = hourly(29);
		expect(b.key.distanceTo(a.key)).toBeLessThan(1e-9);
		expect(b.sky[0]).toBeCloseTo(a.sky[0], 9);
	});
});
