import { expect, test } from 'vitest';
import { ART, EMBLEM, emblem } from './emblems';
import { SPELLS } from './sorcery';

test('each spell has a sign of its own shape', () => {
	const shapes = SPELLS.map((s) => {
		expect(ART[s], s).toHaveLength(EMBLEM - 2);
		for (const row of ART[s]) expect(row, s).toMatch(/^[.dml]{14}$/);
		return emblem(s).map((c) => c !== null);
	});
	shapes.forEach((a, i) => shapes.slice(0, i).forEach((b, j) => expect(a.filter((on, k) => on !== b[k]).length, `${SPELLS[i]} ${SPELLS[j]}`).toBeGreaterThan(24)));
	expect(new Set(emblem('heal', false)).size).toBe(5);
});
