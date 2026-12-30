import { describe, expect, it } from 'vitest';
import { describeRpcError } from './rpcErrors';

describe('describeRpcError', () => {
	it('names the cause and the fix', () => {
		expect(describeRpcError({ code: '42501', message: 'permission denied for function kbve_webhook_list' }, 'load your webhooks')).toBe(
			'KBVE refused to load your webhooks: your sign-in did not reach it. Sign out and back in, then try again (42501).',
		);
		expect(describeRpcError({ code: '54000', message: 'too many endpoints; delete one first' }, 'add the endpoint')).toBe(
			'Too many endpoints; delete one first (54000).',
		);
		expect(describeRpcError(new TypeError('Failed to fetch'), 'add the endpoint')).toBe(
			'Could not reach KBVE to add the endpoint. Check your connection and try again.',
		);
		expect(describeRpcError({ code: 'XX000', message: 'boom' }, 'rotate the secret')).toBe('Could not rotate the secret: boom (XX000).');
	});
});
