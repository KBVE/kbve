import { describe, expect, it } from 'vitest';
import { FOLK } from './folk';
import { Reaching, mark, pocket } from './pocket';
import { itemdb } from './rows';
import { action } from './skill';

const DT = 1 / 60;
const run = (r: Reaching, holds: (r: Reaching) => boolean) => {
	let time = 0;
	for (; time < 60 && !r.finished && !r.seen; time += DT) r.step(DT, holds(r));
	return time;
};

describe('a pocket', () => {
	it('is a merchant\'s for those who sell and a commoner\'s for the rest', () => {
		const refs = FOLK.map((who) => mark(who).ref);
		expect(new Set(refs)).toEqual(new Set(['pickpocket-merchant', 'pickpocket-commoner']));
	});
	it('holds only what there is in this world, and always coin', () => {
		for (const ref of ['pickpocket-commoner', 'pickpocket-merchant'] as const) {
			const { outputs } = pocket(action('thievery', ref));
			expect(outputs!.every((o) => o.item_ref in itemdb)).toBe(true);
			expect(outputs!.some((o) => o.item_ref === 'coin')).toBe(true);
		}
	});
	it('is emptied unseen by a hand that is still when they stir', () => {
		const r = new Reaching(action('thievery', 'pickpocket-commoner'), 0, () => 0.3);
		expect(run(r, ({ does }) => does === 'easy')).toBeLessThan(8);
		expect(r.spotless).toBe(true);
	});
	it('is watched for a hand that never stops', () => {
		const r = new Reaching(action('thievery', 'pickpocket-merchant'), 20, () => 0);
		run(r, () => true);
		expect([r.seen, r.finished, r.flaws]).toEqual([true, false, 1]);
	});
});
