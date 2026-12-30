// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { DashGet } from '../client';
import { ROWS_POLL_MS, formatBucketTick, rowsCardStatus, type RowsTelemetryStore } from '../rowsTelemetry';
import { RowsTelemetry, usePollRowsTelemetry } from './RowsTelemetry';
import { DashProvider } from './provider';

let store: RowsTelemetryStore;
function Polled() {
	store = usePollRowsTelemetry();
	return <RowsTelemetry />;
}
const draw = (get: DashGet) =>
	render(
		<DashProvider get={get}>
			<Polled />
		</DashProvider>,
	);

const ROUTES = ['rows/requests', 'rows/status', 'rows/endpoints', 'rows/errors'];
const NONE = 'No requests traced in this window';
const request = { bucket: '2026-12-22 14:30:00', reqs: 3 };
const endpoint = { path: '/api/Users/Login', n: 7, p50: 1, p95: 2, p99: 3 };

/** Answers the named routes with rows and the rest with none. */
const answers =
	(by: Record<string, object[]>): DashGet =>
	async (path) => {
		const rows = by[ROUTES.find((r) => path.endsWith(r))!] ?? [];
		return Response.json({ rows, count: rows.length });
	};
const refused: DashGet = async () => new Response('', { status: 502 });

let warn: ReturnType<typeof vi.spyOn>;
beforeEach(() => {
	warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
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
	vi.useRealTimers();
	vi.restoreAllMocks();
	vi.unstubAllGlobals();
});

describe('RowsTelemetry', () => {
	it('is loading, not empty, before the first answer', () => {
		draw(() => new Promise(() => {}));
		expect(screen.getAllByText('Loading…')).toHaveLength(4);
		expect(screen.queryByText(NONE)).toBeNull();
	});

	it('does not report an error-free window when no request was traced', async () => {
		draw(answers({}));
		await waitFor(() => expect(screen.getAllByText(NONE)).toHaveLength(4));
		expect(screen.queryByText('No errors in window')).toBeNull();
	});

	it('reports an error-free window when requests were traced', async () => {
		draw(answers({ 'rows/requests': [request] }));
		expect(await screen.findByText('No errors in window')).toBeTruthy();
	});

	it("drops the last range's figures when the new range cannot be read", async () => {
		let get = answers({ 'rows/endpoints': [endpoint] });
		draw((...a) => get(...a));
		await screen.findByText(endpoint.path);
		get = refused;
		fireEvent.click(screen.getByText('24h'));
		expect(screen.queryByText(endpoint.path)).toBeNull();
		expect(screen.queryByText(NONE)).toBeNull();
		await waitFor(() => expect(screen.getAllByText('Could not load')).toHaveLength(4));
		expect(screen.queryByText(endpoint.path)).toBeNull();
		expect(warn.mock.calls.map(([m]) => m)).toEqual(ROUTES.map((r) => `[rows-telemetry] ${r} failed:`));
	});

	it('keeps the same range on screen through a failed poll, and says so', async () => {
		let get = answers({ 'rows/endpoints': [endpoint] });
		draw((...a) => get(...a));
		await screen.findByText(endpoint.path);
		get = refused;
		await act(() => store.refresh());
		expect(screen.getByText(endpoint.path)).toBeTruthy();
		expect(screen.getByText('Could not refresh')).toBeTruthy();
	});

	it('stops polling while the window is hidden', async () => {
		vi.useFakeTimers();
		const seen = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
		const get = vi.fn<DashGet>(answers({}));
		draw(get);
		await act(() => vi.advanceTimersByTimeAsync(10 * ROWS_POLL_MS));
		expect(get).toHaveBeenCalledTimes(4);
		seen.mockReturnValue('visible');
		await act(() => vi.advanceTimersByTimeAsync(ROWS_POLL_MS));
		expect(get).toHaveBeenCalledTimes(8);
	});

	it('does not warn about a visitor who is not signed in', async () => {
		draw(async () => new Response(null, { status: 401 }));
		await waitFor(() => expect(screen.getAllByText('Could not load')).toHaveLength(4));
		expect(warn).not.toHaveBeenCalled();
	});

	it('reads ClickHouse times as UTC', () => {
		const zone = process.env.TZ;
		process.env.TZ = 'America/New_York';
		try {
			expect(formatBucketTick('2026-12-22 14:30:00')).toBe(formatBucketTick('2026-12-22T14:30:00Z'));
		} finally {
			if (zone === undefined) delete process.env.TZ;
			else process.env.TZ = zone;
		}
	});
});

describe('rowsCardStatus', () => {
	it.each([
		['loading', null, null, 'loading'],
		['traced requests', [request], null, 'ok'],
		['a window without a request', [], null, 'unavailable'],
		['no session', null, { http: 401 }, 'denied'],
		['not staff', [request], { http: 403 }, 'denied'],
		['a failing server', [request], { http: 500 }, 'error'],
		['no upstream', null, { http: 503 }, 'unavailable'],
		['no answer', null, { http: null }, 'unavailable'],
	])('%s', (_name, rows, failure, status) => {
		expect(rowsCardStatus(rows, failure, true)).toBe(status);
	});
});
