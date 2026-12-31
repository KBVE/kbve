import { describe, expect, it } from 'vitest';
import { EARLY, Kept, kick } from './castfeel';

describe('the kick of a spell let go', () => {
	it('is harder for one gathered than for one thrown at once, and least for one that helps', () => {
		expect(kick('fireball', 1)).toBeGreaterThan(kick('ice-shard'));
		expect(kick('ice-shard')).toBeGreaterThan(kick('mending-light'));
		expect(kick('fireball', 0.4)).toBeCloseTo(kick('fireball', 1) * 0.4);
	});
});

describe('a press that comes too early', () => {
	it('is cast once, as soon as it can be', () => {
		const kept = new Kept();
		expect(kept.press('heal', 10, 0.3)).toBe(true);
		expect(kept.due('heal', 10.1, 0.2)).toBe(false);
		expect(kept.due('heal', 10.3, 0)).toBe(true);
		expect(kept.due('heal', 10.4, 0)).toBe(false);
	});

	it('is not kept when it is far too early, or not early at all', () => {
		const kept = new Kept();
		expect(kept.press('heal', 10, EARLY + 0.1)).toBe(false);
		expect(kept.press('heal', 10, 0)).toBe(false);
		expect(kept.due('heal', 10, 0)).toBe(false);
	});

	it('is dropped when another spell is chosen or it has waited too long', () => {
		const kept = new Kept();
		kept.press('heal', 10, 0.3);
		expect(kept.due('barrier', 10.3, 0)).toBe(false);
		expect(kept.due('heal', 10.3, 0)).toBe(false);
		kept.press('heal', 10, 0.3);
		expect(kept.due('heal', 10 + EARLY * 2 + 0.1, 0)).toBe(false);
	});
});
