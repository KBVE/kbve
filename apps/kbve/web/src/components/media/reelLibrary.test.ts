import { describe, expect, it, vi } from 'vitest';

vi.mock('./reelService', () => ({
	formatCredits: (n: number | null | undefined) => `${n} cr`,
	formatEta: (s: number) => `${Math.round(s)}s left`,
	downloadEtaSecs: (p: number, t: number, m: number) =>
		m ? (t - p) / (m * 1048576) : null,
}));

import { estimatedCredits, libraryRows, progress } from './reelLibrary';
import type { ReelLive, ReelTorrent } from './reelService';

const t = (o: Partial<ReelTorrent> = {}): ReelTorrent => ({
	id: 'a',
	name: 'A',
	size: 0,
	state: 'Seeding',
	last_access: 0,
	...o,
});
const live = (o: Partial<ReelLive> = {}) =>
	({
		id: 'a',
		progress_bytes: 0,
		total_bytes: 0,
		finished: false,
		download_mbps: 0,
		upload_mbps: 0,
		peers_live: 0,
		peers_seen: 0,
		peers_connecting: 0,
		...o,
	}) as ReelLive;

describe('reel library', () => {
	it('bills a fetch as reel does, a credit a MiB rounded up', () => {
		expect(estimatedCredits(t({ size: 1 }), undefined)).toBe(1);
		expect(
			estimatedCredits(t({ size: 0 }), live({ total_bytes: 3 * 1048576 + 1 })),
		).toBe(4);
		expect(estimatedCredits(t(), undefined)).toBeNull();
	});

	it('shows how far a download has come, or that it is still looking', () => {
		const b = progress(
			t({ state: 'Leeching' }),
			live({
				total_bytes: 200,
				progress_bytes: 50,
				download_mbps: 2,
				peers_live: 1,
			}),
		);
		expect(b?.pct).toBe(25);
		expect(b?.secondary).toContain('1 peer');
		expect(progress(t({ state: 'Leeching' }), undefined)).toEqual({
			pct: null,
			primary: ['searching for peers…'],
			secondary: [],
		});
		expect(progress(t(), undefined)).toBeNull();
	});

	it('writes rows, escaped, with play held for what cannot play', () => {
		const html = libraryRows(
			[
				t({ id: 'a', name: '<x>', billed_credits: 5 }),
				t({ id: 'b', state: 'Failed', error: 'no seeders' }),
			],
			{},
			'a',
			'b',
		);
		expect(html).toContain('&lt;x&gt;');
		expect(html).toContain('5 cr');
		expect(html).toContain('>Playing<');
		expect(html).toMatch(/data-play="b" disabled/);
		expect(html).toMatch(/data-delete="b" disabled/);
		expect(html).toContain('no seeders');
		expect(html).not.toContain(
			'rl-row__progress"><div class="reel-bar__meta"><span></span><span></span>',
		);
	});
});
