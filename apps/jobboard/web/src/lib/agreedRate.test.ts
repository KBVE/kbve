import { describe, expect, it } from 'vitest';
import { isUserId, namedTotal, toCents } from './agreedRate';

describe('the agreed rate', () => {
	it('starts from a total the applicant named', () => {
		expect(namedTotal({ proposed_rate: 32050, proposed_rate_type: 1 })).toBe(
			'320.5',
		);
		expect(namedTotal({ proposed_rate: 5000, proposed_rate_type: 3 })).toBe('');
		expect(namedTotal({ proposed_rate: 0, proposed_rate_type: 1 })).toBe('');
	});

	it('reads dollars as whole cents', () => {
		expect(toCents('19.99')).toBe(1999);
		expect(toCents(' 320 ')).toBe(32000);
		for (const bad of ['', '0', '-5', '1e3', '1.999', 'ten', '9'.repeat(20)])
			expect(toCents(bad), bad).toBeNull();
	});

	it('takes only a user id for the arbiter', () => {
		expect(isUserId('c0354000-0000-4000-8000-000000000003')).toBe(true);
		expect(isUserId('@judge')).toBe(false);
	});
});
