import { expect, it } from 'vitest';
import { harm } from './harm';

it('is five from either kind, and from one who is gone', () => {
	expect([harm({ kind: 'bandit' }), harm({ kind: 'skeleton' }), harm()]).toEqual([5, 5, 5]);
});
