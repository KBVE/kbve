import { describe, expect, it } from 'vitest';
import { Cipher, DESK, READS, SIGNS, WHEELS, compare } from './ciphers';
import { HAMLET, ground, woods } from './valley';

const dice = (seed: number) => () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const all = Array.from({ length: SIGNS ** WHEELS }, (_, n) => Array.from({ length: WHEELS }, (_, k) => Math.floor(n / SIGNS ** k) % SIGNS));
const sets = (c: Cipher, key: readonly number[]) => key.forEach((s, k) => { while (c.wheels[k] !== s) c.turn(k); });

describe('a letter in cipher', () => {
	it('says how much of a key is right, and counts no sign twice', () => {
		expect(compare([0, 1, 2, 3], [0, 1, 2, 3])).toEqual({ right: 4, near: 0 });
		expect(compare([0, 0, 1, 2], [0, 3, 0, 4])).toEqual({ right: 1, near: 1 });
		expect(compare([5, 5, 5, 5], [5, 0, 0, 0])).toEqual({ right: 1, near: 0 });
	});
	it('is read by whoever only tries what may still be the key', () => {
		let spotless = 0;
		for (let seed = 1; seed <= 40; seed++) {
			const c = new Cipher(READS, 0, dice(seed * 77));
			let may = all;
			while (!c.finished && !c.spoiled) {
				sets(c, may[Math.floor(may.length / 2)]);
				const t = c.tries()!;
				may = may.filter((k) => { const { right, near } = compare(t.key, k); return right === t.right && near === t.near; });
			}
			expect(c.finished).toBe(true);
			spotless += Number(c.spotless);
		}
		expect(spotless).toBeGreaterThan(28);
	});
	it('is spoiled by guessing, and a key tried before costs nothing', () => {
		const c = new Cipher(READS, 0, () => 0.99);
		for (let n = 0; n < 40 && !c.spoiled; n++) {
			sets(c, all[n]);
			c.tries();
			expect(c.tries()).toBeNull();
		}
		expect([c.spoiled, c.tried.length]).toEqual([true, 9]);
	});
	it('is read at a desk that stands clear on level ground', () => {
		const { x, z } = DESK;
		for (const [a, b] of [[0.35, 0], [-0.35, 0], [0, 0.35], [0, -0.35]]) expect(Math.abs(ground({ x: x + a, z: z + b }) - ground({ x, z }))).toBeLessThan(0.1);
		expect(HAMLET.some((h) => h.walls.some((w) => Math.abs(x - w.x) < w.w / 2 + 0.4 && Math.abs(z - w.z) < w.d / 2 + 0.4))).toBe(false);
		expect(woods().every((t) => Math.hypot(t.x - x, t.z - z) > 1.5)).toBe(true);
	});
});
