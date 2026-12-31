import { describe, expect, it } from 'vitest';
import { turn } from './caster';

describe('a spell of another player', () => {
	const over = (spell: Parameters<typeof turn>[0], all: number[]) => all.slice(1).map((now, i) => turn(spell, all[i], now)).filter(Boolean);

	it('is thrown once as it is let go, if there was enough of it', () => {
		expect(over('fireball', [0, 0.2, 0.6, 1, 1, 0, 0])).toEqual(['throws']);
		expect(over('fireball', [0, 0.1, 0.2, 0])).toEqual([]);
		expect(over('blood-spike', [0, 0.1, 0])).toEqual(['throws']);
	});

	it('freezes once, as it is whole', () => {
		expect(over('frost-nova', [0, 0.4, 1, 1, 0, 0])).toEqual(['fills']);
	});

	it('mends once it is whole, and not when it is broken off', () => {
		expect(over('mending-light', [0, 0.5, 0.97, 1, 1, 0])).toEqual(['fills']);
		expect(over('mending-light', [0, 0.5, 0.97, 0])).toEqual([]);
	});
});
