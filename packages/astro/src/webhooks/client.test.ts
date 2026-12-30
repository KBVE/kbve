import { describe, expect, it } from 'vitest';
import { WebhooksUnavailable, createWebhooksClient } from './client';

describe('createWebhooksClient', () => {
	it('reads the deliveries of one endpoint', async () => {
		const calls: [string, unknown][] = [];
		const row = {
			id: 'd1',
			event_id: 'e1',
			type: 'ping',
			created_at: '2026-12-10T10:00:00Z',
			status: 'delivered',
			attempt: 1,
			next_at: '2026-12-10T10:05:00Z',
			response_status: 200,
		};
		const hooks = createWebhooksClient(async (fn, args) => {
			calls.push([fn, args]);
			return [row];
		});
		await expect(hooks.deliveries('w1')).resolves.toEqual([row]);
		expect(calls).toEqual([['kbve_webhook_deliveries', { p_endpoint: 'w1' }]]);
	});

	it('calls the events functions with their parameter names', async () => {
		const calls: [string, unknown][] = [];
		const hooks = createWebhooksClient(async (fn, args) => {
			calls.push([fn, args]);
			return fn === 'kbve_webhook_list' ? [] : true;
		});
		await hooks.list();
		await hooks.create('https://h.example/x', ['mail.message.received']);
		await hooks.update('w1', 'https://h.example/y', ['*'], false);
		await hooks.rotate('w1');
		await hooks.test('w1');
		await hooks.remove('w1');
		expect(calls).toEqual([
			['kbve_webhook_list', undefined],
			['kbve_webhook_create', { p_url: 'https://h.example/x', p_types: ['mail.message.received'] }],
			['kbve_webhook_update', { p_id: 'w1', p_url: 'https://h.example/y', p_types: ['*'], p_active: false }],
			['kbve_webhook_rotate', { p_id: 'w1' }],
			['kbve_webhook_test', { p_id: 'w1' }],
			['kbve_webhook_delete', { p_id: 'w1' }],
		]);
	});

	it('reads a database without events, or no session, as unavailable', async () => {
		for (const code of ['PGRST202', '28000']) {
			const hooks = createWebhooksClient(async () => {
				throw { code, message: 'x' };
			});
			await expect(hooks.list()).rejects.toBeInstanceOf(WebhooksUnavailable);
			await expect(hooks.deliveries('w1')).rejects.toBeInstanceOf(WebhooksUnavailable);
		}
	});

	it('passes a refused URL through for the panel to show', async () => {
		const hooks = createWebhooksClient(async () => {
			throw { code: '23514', message: 'violates check constraint "endpoints_url_check"' };
		});
		await expect(hooks.create('http://x', ['*'])).rejects.toMatchObject({ code: '23514' });
	});
});
