import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { brawls } from './brawls';

const HINT = 'run node bake/brawls.mjs in apps/chuckrpg/game, then make sim/src/brawl.rs fight as src/fray.ts does';

it('is fought in the zone as raiders fight here', () => {
	const had = readFileSync(new URL('../../sim/tests/brawls.json', import.meta.url)).toString();
	// Two kinds of processor do not round their last digits alike.
	const NUMBER = /-?\d+(\.\d+)?(e-?\d+)?/g;
	const [now, was] = [brawls(), had].map((all) => ({ words: all.replace(NUMBER, '#'), numbers: all.match(NUMBER)!.map(Number) }));
	expect(now.words === was.words, HINT).toBe(true);
	expect(now.numbers.reduce((most, v, i) => Math.max(most, Math.abs(v - was.numbers[i])), 0), HINT).toBeLessThan(0.002);
});
