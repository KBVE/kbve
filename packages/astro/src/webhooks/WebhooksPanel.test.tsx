import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { WebhooksPanel } from './WebhooksPanel';
import { createWebhooksClient, type Webhook, type WebhookDelivery } from './client';

afterEach(cleanup);

const hook = (over: Partial<Webhook> = {}): Webhook => ({
	id: 'w1',
	url: 'https://h.example/one',
	types: ['mail.message.received'],
	active: true,
	failures: 0,
	last_status: 200,
	last_at: '2026-12-10T10:00:00Z',
	created_at: '2026-12-10T09:00:00Z',
	...over,
});

const delivery = (over: Partial<WebhookDelivery> = {}): WebhookDelivery => ({
	id: 'd1',
	event_id: 'e1',
	type: 'mail.message.received',
	created_at: '2026-12-10T10:00:00Z',
	status: 'delivered',
	attempt: 1,
	next_at: '2026-12-10T10:05:00Z',
	response_status: 200,
	...over,
});

function panel(hooks: Webhook[], log: () => Promise<unknown>) {
	const reads: unknown[] = [];
	const rpc = vi.fn(async (fn: string, args?: Record<string, unknown>) => {
		if (fn === 'kbve_webhook_list') return structuredClone(hooks);
		if (fn !== 'kbve_webhook_deliveries') return true;
		reads.push(args?.p_endpoint);
		return log();
	});
	render(<WebhooksPanel client={createWebhooksClient(rpc)} />);
	return reads;
}

const toggles = () => screen.findAllByRole('button', { name: 'Deliveries' });

describe('endpoint health', () => {
	const at = '2026-12-10T10:00:00Z';
	it.each<[string, string, Partial<Webhook>]>([
		['was never tried', 'No deliveries yet', { last_status: null, last_at: null }],
		['never answered', 'Failing (3)', { last_status: null, last_at: at, failures: 3 }],
		['answered with an error', 'Failing (1)', { last_status: 503, last_at: at, failures: 1 }],
		['took its last delivery', 'Last delivery 204', { last_status: 204, last_at: at }],
		['is off', 'Off', { active: false, last_status: null, last_at: at, failures: 50 }],
	])('of one that %s reads "%s"', async (_, text, over) => {
		panel([hook(over)], async () => []);
		expect(await screen.findByText(text)).toBeTruthy();
	});
});

describe('delivery log', () => {
	it('reads an endpoint only once it is opened, and closes again', async () => {
		const reads = panel([hook(), hook({ id: 'w2', url: 'https://h.example/two' })], async () => [delivery()]);
		const [, second] = await toggles();
		expect(reads).toEqual([]);
		fireEvent.click(second);
		const log = await screen.findByRole('region', { name: 'Deliveries to https://h.example/two' });
		await within(log).findByText('HTTP 200');
		expect(reads).toEqual(['w2']);
		expect(second.getAttribute('aria-expanded')).toBe('true');
		expect(second.getAttribute('aria-controls')).toBe(log.id);
		fireEvent.click(second);
		expect(screen.queryByRole('region')).toBeNull();
	});

	it('says what became of each delivery', async () => {
		panel([hook()], async () => [
			delivery({ id: 'a', type: 'ping' }),
			delivery({ id: 'b', status: 'pending', attempt: 0, response_status: null }),
			delivery({ id: 'c', status: 'pending', attempt: 2, response_status: 503 }),
			delivery({ id: 'd', status: 'failed', attempt: 6, response_status: null }),
		]);
		fireEvent.click((await toggles())[0]);
		const log = await screen.findByRole('region');
		const rows = (await within(log).findAllByRole('listitem')).map((li) => li.textContent);
		expect(rows[0]).toMatch(/Test event.*Delivered.*HTTP 200/);
		expect(rows[1]).toContain('Queued');
		expect(rows[1]).not.toContain('No response');
		expect(rows[2]).toMatch(/Retrying after .*HTTP 503.*2 attempts/);
		expect(rows[3]).toMatch(/Failed.*No response.*6 attempts/);
	});

	it('shows a waiting delivery to an endpoint that is off as paused', async () => {
		panel([hook({ active: false })], async () => [delivery({ status: 'pending', response_status: 500 })]);
		fireEvent.click((await toggles())[0]);
		expect(await screen.findByText('Paused')).toBeTruthy();
	});

	it('shows only the fields it knows, as text', async () => {
		panel([hook()], async () => [
			{ ...delivery({ type: '<img src=x>' as never }), secret: 'whsec_x', signature: 'sig_x', payload: 'body_x' },
		]);
		fireEvent.click((await toggles())[0]);
		const log = await screen.findByRole('region');
		await within(log).findByText('<img src=x>');
		expect(log.querySelector('img')).toBeNull();
		expect(log.textContent).not.toMatch(/whsec_x|sig_x|body_x/);
	});

	it('keeps the panel when the log cannot be read, and reads it on refresh', async () => {
		let up = false;
		panel([hook()], async () => {
			if (!up) throw { code: 'PGRST202', message: 'x' };
			return [];
		});
		fireEvent.click((await toggles())[0]);
		const log = await screen.findByRole('region');
		await within(log).findByRole('alert');
		expect(screen.getByRole('button', { name: 'Add endpoint' })).toBeTruthy();
		up = true;
		fireEvent.click(within(log).getByRole('button', { name: 'Refresh' }));
		await within(log).findByText('No deliveries yet.');
		expect(within(log).queryByRole('alert')).toBeNull();
	});

	it('reads the open log again after a test event', async () => {
		const reads = panel([hook()], async () => []);
		fireEvent.click((await toggles())[0]);
		await waitFor(() => expect(reads).toEqual(['w1']));
		fireEvent.click(screen.getByRole('button', { name: 'Send test' }));
		await waitFor(() => expect(reads).toEqual(['w1', 'w1']));
	});
});
