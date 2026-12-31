import { describe, expect, it } from 'vitest';
import baked from './reeds.json';
import { reeds } from './reeds';
import { flooded, shore, tarn } from './valley';

describe('what grows in the tarn', () => {
	it('has bulrushes in patches along its edge, their roots in shallow water or by it', () => {
		const all = reeds('bulrush');
		expect(all.length).toBeGreaterThan(120);
		expect(all.length).toBeLessThan(500);
		for (const { x, z, y } of all) {
			expect(shore(x, z)).toBeLessThan(1);
			expect(flooded(x, z)).toBeLessThan(0.7);
			expect(y).toBeLessThan(tarn() + 0.8);
		}
	});

	it('leaves much of the shore open to whoever wants to wade in', () => {
		const all = reeds('bulrush');
		const open = Array.from({ length: 72 }, (_, i) => (i / 72) * Math.PI * 2).filter((a) => {
			let r = 5;
			const at = () => ({ x: -66 + Math.sin(a) * r, z: -600 + Math.cos(a) * r });
			while (shore(at().x, at().z) < -1) r += 0.5;
			return !all.some((b) => Math.hypot(b.x - at().x, b.z - at().z) < 1.2);
		});
		expect(open.length).toBeGreaterThan(18);
		expect(open.length).toBeLessThan(60);
	});

	it('has lilies that float where it is deep enough', () => {
		const all = reeds('lily');
		expect(all.length).toBeGreaterThan(20);
		for (const { x, y, z } of all) {
			expect(flooded(x, z)).toBeGreaterThan(0.1);
			expect(y).toBeCloseTo(tarn(), 1);
		}
	});

	it('is light to draw', () => {
		for (const { index, name } of baked) expect(index.length / 3, name).toBeLessThan(260);
	});
});
