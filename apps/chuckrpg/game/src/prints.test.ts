import { describe, expect, it } from 'vitest';
import { PRINTS, Prints } from './prints';

const at = (p: Prints, x: number, z: number) => p.data[((Math.floor(z / (PRINTS.span / PRINTS.side)) & (PRINTS.side - 1)) * PRINTS.side) + (Math.floor(x / (PRINTS.span / PRINTS.side)) & (PRINTS.side - 1))];

describe('a print', () => {
	it('is pressed where the foot came down, as long as a boot and no further', () => {
		const p = new Prints();
		p.press(5.02, 7.01, 0, 'boot');
		expect(at(p, 5.02, 7.01 + 0.08)).toBeGreaterThan(200);
		expect(at(p, 5.02, 7.01 - 0.1)).toBeGreaterThan(200);
		expect(at(p, 5.02, 7.01 + 0.25)).toBe(0);
		expect(at(p, 5.02 + 0.12, 7.01)).toBe(0);
	});

	it('fills in again over some minutes, and not at once', () => {
		const p = new Prints();
		p.press(1.01, 1.01, 0, 'hoof');
		for (let i = 0; i < 60 * 30; i++) p.fill(1 / 60);
		expect(at(p, 1.01, 1.01)).toBeGreaterThan(150);
		for (let i = 0; i < 60 * 450; i++) p.fill(1 / 60);
		expect(at(p, 1.01, 1.01)).toBe(0);
	});
});
