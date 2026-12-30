import { describe, expect, it } from 'vitest';
import { describeError } from './describe-error';

describe('describeError', () => {
	it('keeps a PostgrestError-shaped object readable, code and all', () => {
		expect(
			describeError({
				message: 'permission denied for function kbve_api_key_list',
				code: '42501',
				details: null,
			}),
		).toEqual({
			error: 'permission denied for function kbve_api_key_list',
			code: '42501',
		});
	});

	it('names the code when the message is empty', () => {
		expect(describeError({ message: '', code: 'PGRST202' })).toEqual({
			error: 'Request failed (PGRST202)',
			code: 'PGRST202',
		});
	});

	it('passes Errors and strings through', () => {
		expect(describeError(new Error('boom'))).toEqual({ error: 'boom' });
		expect(describeError('nope')).toEqual({ error: 'nope' });
	});
});
