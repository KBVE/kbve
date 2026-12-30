// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { atom } from 'nanostores';

const { firing, status } = vi.hoisted(() => {
	// eslint-disable-next-line @typescript-eslint/no-require-imports
	const { atom: make } = require('nanostores') as typeof import('nanostores');
	return {
		firing: make<unknown[] | null>(null),
		status: make<'idle' | 'loading' | 'ok' | 'error'>('idle'),
	};
});

vi.mock('./alertsService', () => ({
	$alertsFiring: firing,
	$alertsFiringStatus: status,
	$alertsRange: atom('1h'),
	fetchAlertsFiring: vi.fn(),
	severityColor: () => 'currentColor',
	severityTextClass: () => '',
}));
vi.mock('./homeService', () => ({
	homeService: { $authState: atom('anonymous'), $isStaff: atom(false) },
}));
vi.mock('./chartTheme', () => ({ POLL_MS: 60_000 }));

import { bindAlertsStrip } from './alertsBind';
import { fetchAlertsFiring } from './alertsService';
import { homeService } from './homeService';

function strip(): HTMLElement {
	document.body.innerHTML = `<div data-home-alerts>
		<span data-alerts-total>0</span><span data-alerts-levels></span><span data-alerts-status></span></div>`;
	return document.querySelector('[data-home-alerts]')!;
}

const alert = (severity: string) => ({ severity, alertname: 'a' });

describe('bindAlertsStrip', () => {
	it('starts at zero, not a dash, before the alerts arrive', () => {
		firing.set(null);
		status.set('loading');
		const root = strip();
		const off = bindAlertsStrip(root);
		expect(root.querySelector('[data-alerts-total]')!.textContent).toBe('0');
		off();
	});

	it('breaks the total into parts that add back up to it', () => {
		status.set('ok');
		firing.set([
			alert('warning'),
			alert('warning'),
			alert('info'),
			alert('none'),
			alert(''),
			alert('error'),
		]);
		const root = strip();
		const off = bindAlertsStrip(root);
		expect(root.querySelector('[data-alerts-total]')!.textContent).toBe('6');
		const parts = [...root.querySelectorAll('.hal__level')].map(
			(l) => `${l.querySelector('.hal__level-count')!.textContent} ${l.querySelector('.hal__level-name')!.textContent}`,
		);
		expect(parts).toEqual(['2 warning', '1 info', '3 other']);
		off();
	});

	it('writes a dash, not zero, when the alerts cannot be read', () => {
		firing.set(null);
		status.set('error');
		const root = strip();
		const off = bindAlertsStrip(root);
		expect(root.querySelector('[data-alerts-total]')!.textContent).toBe('—');
		off();
	});

	it('keeps the dash while it retries after a failure', () => {
		firing.set(null);
		status.set('error');
		const root = strip();
		const off = bindAlertsStrip(root);
		const total = root.querySelector('[data-alerts-total]')!;
		status.set('loading');
		expect(total.textContent).toBe('—');
		firing.set([]);
		status.set('ok');
		expect(total.textContent).toBe('0');
		off();
	});

	it('rests while the tab is hidden and asks again when it is shown', () => {
		vi.useFakeTimers();
		const shown = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('visible');
		const ask = vi.mocked(fetchAlertsFiring);
		ask.mockClear();
		(homeService.$authState as unknown as { set(v: string): void }).set('authenticated');
		(homeService.$isStaff as unknown as { set(v: boolean): void }).set(true);
		const off = bindAlertsStrip(strip());
		expect(ask).toHaveBeenCalledTimes(1);
		vi.advanceTimersByTime(60_000);
		expect(ask).toHaveBeenCalledTimes(2);

		shown.mockReturnValue('hidden');
		document.dispatchEvent(new Event('visibilitychange'));
		vi.advanceTimersByTime(600_000);
		expect(ask).toHaveBeenCalledTimes(2);

		shown.mockReturnValue('visible');
		document.dispatchEvent(new Event('visibilitychange'));
		expect(ask).toHaveBeenCalledTimes(3);
		off();
		document.dispatchEvent(new Event('visibilitychange'));
		vi.advanceTimersByTime(60_000);
		expect(ask).toHaveBeenCalledTimes(3);

		(homeService.$isStaff as unknown as { set(v: boolean): void }).set(false);
		const guest = bindAlertsStrip(strip());
		document.dispatchEvent(new Event('visibilitychange'));
		expect(ask).toHaveBeenCalledTimes(3);
		guest();
		shown.mockRestore();
		vi.useRealTimers();
	});
});
