import { describe, expect, it } from 'vitest';
import { currentAlerts, type FiringAlert } from './alerts';
import { dropPolledCopies } from './polledAlerts';

const row = (over: object) =>
	({
		timestamp: '2026-12-22 22:15:04.972',
		status: 'firing',
		alertname: 'KubeJobFailed',
		severity: 'warning',
		namespace: 'kbve',
		pod: 'ksm',
		service: 'ksm',
		summary: 'Job failed to complete.',
		starts_at: '2026-12-22 06:14:18.312',
		fingerprint: 'fa4faeaccce7d5d8',
		...over,
	}) as unknown as FiringAlert;
const POLL_FP = 'a'.repeat(63);
const poll = (n: number, over: object = {}) => row({ fingerprint: `${POLL_FP}${n}`, ...over });
const prints = (rows: FiringAlert[]) => rows.map((a) => a.fingerprint);

describe('dropPolledCopies', () => {
	it('counts an alert once when the poller and Alertmanager both stored it', () => {
		const rows = [
			poll(1),
			row({ fingerprint: 'webhook-late', starts_at: '2026-12-22 06:29:18.312' }),
			poll(2, { starts_at: '2026-11-25 03:01:18.312' }),
			row({ fingerprint: 'webhook-early', starts_at: '2026-11-25 03:16:18.312' }),
		];
		expect(prints(dropPolledCopies(rows))).toEqual(['webhook-late', 'webhook-early']);
		expect(prints(currentAlerts(rows))).toEqual(['webhook-late', 'webhook-early']);
	});

	it('keeps a polled alert Alertmanager has not sent, beside a like one it has', () => {
		const rows = [
			poll(1),
			poll(2, { starts_at: '2026-11-25 03:01:18.312' }),
			row({ fingerprint: 'webhook-early', starts_at: '2026-11-25 03:16:18.312' }),
			poll(3, { namespace: 'other' }),
		];
		expect(prints(dropPolledCopies(rows))).toEqual([`${POLL_FP}1`, 'webhook-early', `${POLL_FP}3`]);
	});

	it('drops a polled alert the latest poll no longer found', () => {
		const rows = [poll(0), poll(1, { timestamp: '2026-12-22 22:05:04.943' })];
		expect(prints(dropPolledCopies(rows))).toEqual([`${POLL_FP}0`]);
	});
});
