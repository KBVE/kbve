// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { DashGet } from '../client';
import { Alerts, usePollAlerts } from './Alerts';
import { DashProvider } from './provider';

function Polled() {
	usePollAlerts();
	return <Alerts />;
}
const draw = (get: DashGet) =>
	render(
		<DashProvider get={get}>
			<Polled />
		</DashProvider>,
	);

const at = (ms: number) => new Date(ms).toISOString().replace('T', ' ').replace('Z', '');
const alert = (over: object) => ({
	timestamp: at(Date.now()),
	status: 'firing',
	alertname: 'Watchdog',
	severity: 'none',
	namespace: '',
	pod: '',
	service: '',
	summary: '',
	starts_at: at(Date.now()),
	fingerprint: 'f',
	...over,
});
const firing =
	(rows: object[]): DashGet =>
	async (path) =>
		path.endsWith('/alerts/firing')
			? Response.json({ rows, count: rows.length })
			: new Response('', { status: 502 });

const CLEAR = '✓ No alerts firing in window';

beforeEach(() => {
	vi.spyOn(console, 'warn').mockImplementation(() => {});
	vi.stubGlobal(
		'ResizeObserver',
		class {
			observe() {}
			unobserve() {}
			disconnect() {}
		},
	);
});
afterEach(() => {
	cleanup();
	vi.restoreAllMocks();
	vi.unstubAllGlobals();
});

describe('Alerts', () => {
	it('is loading, not all clear, before the first answer', () => {
		draw(() => new Promise(() => {}));
		expect(screen.getAllByText('Loading…')).toHaveLength(4);
		expect(screen.queryByText(CLEAR)).toBeNull();
	});

	it('says all clear once the feed itself answers, and Unavailable for what did not', async () => {
		draw(firing([alert({})]));
		expect(await screen.findByText(CLEAR)).toBeTruthy();
		expect(screen.getAllByText('Unavailable')).toHaveLength(3);
	});

	it('lists what fires', async () => {
		draw(firing([alert({}), alert({ alertname: 'NodeDown', severity: 'critical', fingerprint: 'n' })]));
		expect(await screen.findByText('NodeDown')).toBeTruthy();
		expect(screen.queryByText('Watchdog')).toBeNull();
	});

	it('gives Currently firing one height whatever it shows, so nothing below it moves', async () => {
		const style = document.createElement('style');
		style.textContent = readFileSync('src/react/alerts.css', 'utf8');
		document.head.append(style);
		const height = () => {
			const body = screen.getByText('Currently firing').parentElement!.nextElementSibling!;
			return getComputedStyle(body).height;
		};
		const down = alert({ alertname: 'NodeDown', severity: 'critical', fingerprint: 'n' });
		try {
			let answer: (r: Response) => void = () => {};
			draw((path) =>
				path.endsWith('/alerts/firing')
					? new Promise((r) => (answer = r))
					: Promise.resolve(new Response('', { status: 502 })),
			);
			expect(height()).toBe('288px');
			answer(Response.json({ rows: [alert({}), down], count: 2 }));
			await screen.findByText('NodeDown');
			expect(height()).toBe('288px');
			cleanup();

			draw(firing([alert({})]));
			await screen.findByText(CLEAR);
			expect(height()).toBe('288px');
			cleanup();

			draw(async () => new Response('', { status: 502 }));
			await waitFor(() => expect(screen.getAllByText('Unavailable')).toHaveLength(4));
			expect(height()).toBe('288px');
		} finally {
			style.remove();
		}
	});

	it('shows Unavailable everywhere when nothing answers', async () => {
		draw(async () => new Response('', { status: 502 }));
		await waitFor(() => expect(screen.getAllByText('Unavailable')).toHaveLength(4));
	});

	it('asks again for a newly picked range', async () => {
		const get = vi.fn<DashGet>(firing([alert({})]));
		draw(get);
		await screen.findByText(CLEAR);
		fireEvent.click(screen.getByText('24h'));
		await waitFor(() =>
			expect(get.mock.calls.some(([, i]) => String(i?.body).includes('"minutes":1440'))).toBe(true),
		);
		expect(screen.getByText('24h').getAttribute('aria-pressed')).toBe('true');
	});
});
