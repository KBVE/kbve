import { describe, expect, it } from 'vitest';
import type { Claimed } from '../claims';
import { holds, type Dug } from './ores';

describe('a vein two work at', () => {
	const make = () => {
		const d = { gone: false } as Dug;
		const rubble = new Set<Dug>();
		const asked: ((how: Claimed) => void)[] = [];
		const game = { apart: false, arbiter: { claim: (_: string, done: (how: Claimed) => void) => void asked.push(done) }, pack: { news: [] as string[] } };
		const all = holds(game as unknown as Parameters<typeof holds>[0], () => 'vein 1,2', (d) => rubble.has(d), (d) => void rubble.add(d));
		const got: number[] = [];
		return { d, rubble, asked, game, all, got, frees: (n: number) => all.yields(d, () => got.push(n)) };
	};

	it('is whose the zone says it is, for all they get out of it', () => {
		const { d, asked, all, got, frees } = make();
		frees(1);
		frees(2);
		expect([asked.length, got]).toEqual([1, []]);
		asked[0]('made');
		frees(3);
		expect([asked.length, got, all.spent(d)]).toEqual([1, [1, 2, 3], false]);
		d.gone = true;
		all.works(d);
		expect(all.spent(d)).toBe(true);
	});

	it('gives nothing to another, nor while the zone cannot be asked', () => {
		const { d, rubble, asked, game, all, got, frees } = make();
		frees(1);
		rubble.add(d);
		asked[0]('taken');
		expect([got, all.spent(d)]).toEqual([[], true]);
		rubble.clear();
		Object.assign(game, { arbiter: null, apart: true });
		frees(2);
		expect([got, all.spent(d)]).toEqual([[], false]);
	});

	it('stays rubble if it was worked out before the zone answered', () => {
		const { d, asked, all, got, frees } = make();
		frees(1);
		d.gone = true;
		all.works(d);
		expect(all.spent(d)).toBe(true);
		asked[0]('made');
		expect([got, all.spent(d)]).toEqual([[1], true]);
	});

	it('is asked for anew once it has grown whole', () => {
		const { rubble, asked, got, frees } = make();
		frees(1);
		asked[0]('made');
		rubble.clear();
		frees(2);
		expect([asked.length, got]).toEqual([2, [1]]);
	});
});
