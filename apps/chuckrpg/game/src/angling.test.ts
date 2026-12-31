import { describe, expect, it } from 'vitest';
import { Angling, BREEDS, CASTS, GIANT, Shoal, breed, reached, type Turn } from './angling';
import { dice } from './dungeon';

const rolls = (seed: number) => {
	const roll = dice(seed);
	return () => roll(1e6) / 1e6;
};
/** Goes on until something of these comes about. */
const until = (a: Angling, of: Turn[], reels: (a: Angling) => boolean = () => false, most = 60): Turn | null => {
	for (let t = 0; t < most; t += 1 / 60) {
		const how = a.update(1 / 60, reels(a));
		if (how && of.includes(how)) return how;
	}
	return null;
};
/** One who reels while the line is not yet too taut. */
const minds = (a: Angling) => a.strain < (a.band.low + a.band.high) / 2;

describe('angling', () => {
	it('casts the further the longer the rod is held back', () => {
		expect(reached(0)).toBe(CASTS.least);
		expect(reached(2)).toBe(CASTS.most);
	});

	it('nibbles before it bites, and only a true bite hooks it', () => {
		for (let seed = 1; seed < 20; seed++) {
			const a = new Angling(0, rolls(seed));
			a.comes();
			expect(until(a, ['nibble', 'bite'])).toBe('nibble');
			expect(a.dips).toBeLessThan(0.6);
			expect(until(a, ['bite'])).toBe('bite');
			expect(a.dips).toBe(1);
			expect(a.strike()).toBe('hooked');
			expect(until(a, ['landed', 'breaks', 'slips'], minds)).toBe('landed');
			expect(a.spotless).toBe(true);
		}
	});

	it('is off when struck at a nibble or left too long', () => {
		const a = new Angling(0, rolls(3));
		expect(a.strike()).toBe(null);
		a.comes();
		until(a, ['nibble']);
		expect(a.strike()).toBe('scared');
		a.comes();
		expect(until(a, ['missed'])).toBe('missed');
		expect([a.phase, a.flaws]).toEqual(['waits', 2]);
	});

	it('breaks the line of one who only reels, and slips from one who never does', () => {
		for (let seed = 1; seed < 20; seed++)
			for (const [reels, end] of [[true, 'breaks'], [false, 'slips']] as const) {
				const a = new Angling(0, rolls(seed));
				a.comes();
				until(a, ['bite']);
				a.strike();
				expect(until(a, ['landed', 'breaks', 'slips'], () => reels)).toBe(end);
			}
	});

	it('gives a master longer to strike and a wider band', () => {
		const lasts = (easy: number) => {
			const a = new Angling(easy, rolls(5));
			a.comes();
			until(a, ['bite']);
			let t = 0;
			while (a.phase === 'bites') {
				a.update(1 / 60, false);
				t++;
			}
			return t;
		};
		expect(lasts(1)).toBeGreaterThan(lasts(0));
		expect(new Angling(1, rolls(1)).band.high).toBeGreaterThan(new Angling(0, rolls(1)).band.high);
	});
});

describe('the fish of a water', () => {
	const roll = rolls(9);
	const deep = (x: number, z: number) => Math.hypot(x, z) < 12;
	const shoal = new Shoal(8, () => ({ x: (roll() - 0.5) * 30, z: (roll() - 0.5) * 30 }), deep, roll);

	it('stay where it is deep', () => {
		for (let k = 0; k < 3600; k++) shoal.update(1 / 60, null, null);
		expect(shoal.fish.every((f) => deep(f.x, f.z))).toBe(true);
	});

	it('come to a float near them, but not to one that falls on them', () => {
		const f = shoal.fish[0];
		const way = Math.hypot(f.x, f.z) || 1;
		const bait = { x: f.x - (f.x / way) * 1.6, z: f.z - (f.z / way) * 1.6 };
		const comes = shoal.drawn(bait)!;
		let there = false;
		for (let k = 0; k < 1200 && !there; k++) there = shoal.update(1 / 60, comes, bait);
		expect(there).toBe(true);
		expect(shoal.falls({ x: comes.x, z: comes.z })).toBe(true);
		expect(shoal.drawn(comes)).not.toBe(comes);
	});
});

describe('the kinds of fish', () => {
	it('are all in one water, and the giant once', () => {
		const all = Array.from({ length: 34 }, (_, i) => breed(i, 34));
		for (const b of BREEDS) expect(all.filter((a) => a === b).length, b.ref).toBeGreaterThan(5);
		expect(all.filter((a) => a === GIANT)).toHaveLength(1);
	});

	it('are each landed by whoever minds the line, the giant after the longest fight', () => {
		const lasts = [...BREEDS, GIANT].map((b) => {
			let all = 0;
			for (let seed = 1; seed < 12; seed++) {
				const a = new Angling(0, rolls(seed), b);
				a.comes();
				until(a, ['bite']);
				a.strike();
				for (; a.phase === 'plays' && all < 1e5; all++) a.update(1 / 60, minds(a));
				expect(a.phase, `${b.ref} ${seed}`).toBe('landed');
			}
			return all / 11 / 60;
		});
		expect(Math.max(...lasts)).toBe(lasts[3]);
		expect(lasts[3]).toBeGreaterThan(lasts[0] * 2.5);
		expect(lasts[3]).toBeLessThan(45);
	});

	it('leave a float alone that is not for them yet, and the giant keeps away once it was caught', () => {
		const roll = rolls(4);
		const shoal = new Shoal(2, () => ({ x: roll(), z: roll() }), () => true, roll);
		expect(shoal.fish.map((f) => f.breed.ref)).toEqual(['salmon', 'old-mossback']);
		shoal.fish[0].shy = 9;
		expect(shoal.drawn({ x: 0, z: 0 }, 9, GIANT.a.required_level - 1)).toBeNull();
		const giant = shoal.drawn({ x: 0, z: 0 }, 9, GIANT.a.required_level)!;
		expect(giant.breed).toBe(GIANT);
		shoal.gone(giant);
		expect(giant.shy).toBeGreaterThan(600);
	});
});
