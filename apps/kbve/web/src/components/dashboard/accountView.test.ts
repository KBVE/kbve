import { describe, expect, it } from 'vitest';
import type { CurrencyKindValue, LedgerRow } from '@kbve/proto/wallet-schema';
import {
	balanceSeries,
	browserName,
	deviceRows,
	formatBytes,
	excerpt,
	ledgerLabel,
	ledgerRowHtml,
	replyHref,
	threadHref,
} from './accountView';

const row = (
	id: number,
	cur: CurrencyKindValue,
	delta: number,
	after: number,
	at: string,
): LedgerRow => ({
	ledger_id: id,
	currency: cur,
	delta,
	balance_after: after,
	source_kind: 'coupon',
	reason: null,
	ref_type: null,
	ref_id: null,
	created_at: at,
});

describe('accountView', () => {
	it('orders a balance series oldest first per currency', () => {
		const rows = [
			row(3, 'credits', 5, 15, '2026-11-03T00:00:00Z'),
			row(1, 'credits', 10, 10, '2026-11-01T00:00:00Z'),
			row(2, 'khash', 1, 1, '2026-11-02T00:00:00Z'),
		];
		expect(balanceSeries(rows, 'credits')).toEqual([10, 15]);
		expect(balanceSeries(rows, 'khash')).toEqual([1]);
	});

	it('names common browsers from the user agent', () => {
		expect(
			browserName(
				'Mozilla/5.0 (Macintosh) AppleWebKit/537.36 Chrome/142.0.1 Safari/537.36',
			),
		).toBe('Chrome 142');
		expect(
			browserName(
				'Mozilla/5.0 (Macintosh) AppleWebKit/605 Version/26.1 Safari/605',
			),
		).toBe('Safari 26');
		expect(browserName('Mozilla/5.0 Firefox/144.0')).toBe('Firefox 144');
	});

	it('fills every device row even when the browser hides some', () => {
		const rows = deviceRows({ userAgent: 'x Firefox/1.0', onLine: false });
		expect(rows.map((r) => r[0])).toEqual([
			'Browser',
			'Platform',
			'Language',
			'CPU / memory',
			'Network',
		]);
		expect(rows[3][1]).toBe('—');
		expect(rows[4][1]).toBe('Offline');
	});

	it('formats bytes and escapes ledger text', () => {
		expect(formatBytes(0)).toBe('0 B');
		expect(formatBytes(1536)).toBe('1.5 KB');
		const html = ledgerRowHtml({
			...row(1, 'credits', -3, 7, '2026-11-01T00:00:00Z'),
			reason: '<b>buy</b>',
		});
		expect(html).toContain('&lt;b&gt;buy');
		expect(html).toContain('data-tone="crit"');
	});

	it('sets a ledger job id apart from the words', () => {
		expect(
			ledgerLabel({
				...row(1, 'credits', -1, 1, '2026-11-01T00:00:00Z'),
				reason: 'Reel Fetch Caa510202e42b45e27455d398c5ffca6d9fc394f',
			}),
		).toEqual({ text: 'Reel fetch', ref: 'caa5102' });
		expect(
			ledgerLabel({ ...row(1, 'credits', 1, 1, '2026-11-01T00:00:00Z'), reason: 'Referral_click' }),
		).toEqual({ text: 'Referral click', ref: '' });
	});

	it('links threads and replies the way the forum routes them', () => {
		expect(threadHref({ id: 'a1', slug: 'hi-there' })).toBe('/forum/t/a1/hi-there');
		expect(threadHref({ id: 'a1', slug: null })).toBe('/forum/t/a1');
		expect(replyHref({ id: '01a9', thread_id: 'a1' })).toBe('/forum/t/a1#c01a9');
	});

	it('reads a markdown body as one plain line', () => {
		expect(excerpt('# Title\n\n- a **bold** [link](https://x.y) well-known')).toBe(
			'Title a bold link well-known',
		);
		expect(excerpt('x'.repeat(200), 10)).toBe('xxxxxxxxx…');
	});
});
