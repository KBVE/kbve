import { describe, expect, it } from 'vitest';
import { ago, recent, recentRows, surfaceFacts } from './mediaHub';
import type { ReelHealth, ReelTorrent } from './reelService';

const t = (id: string, state: ReelTorrent['state'], at: number | null) =>
	({
		id,
		name: `<${id}>`,
		size: 1048576,
		state,
		completed_at: at,
		last_access: 0,
	}) as ReelTorrent;

describe('media hub', () => {
	it('lists what finished, newest first', () => {
		const list = [
			t('a', 'Seeding', 10),
			t('b', 'Leeching', null),
			t('c', 'Seeding', 30),
			t('d', 'Failed', 40),
		];
		expect(recent(list).map((r) => r.id)).toEqual(['c', 'a']);
	});

	it('links each to the player and escapes its name', () => {
		const html = recentRows([t('x y', 'Seeding', 1000)], 1000 + 7200);
		expect(html).toContain('href="/media/reel/?id=x%20y"');
		expect(html).toContain('&lt;x y&gt;');
		expect(html).toContain('2 h ago');
	});

	it('says how long ago in the largest whole unit', () => {
		expect([ago(100, 130), ago(0, 600), ago(0, 90000)]).toEqual([
			'just now',
			'10 min ago',
			'1 d ago',
		]);
	});

	it('says nothing until it knows', () => {
		expect(surfaceFacts(null)).toEqual({ reel: '', live: '' });
		const h = {
			counts: { total: 3, seeding: 1, leeching: 2, failed: 0 },
		} as ReelHealth;
		expect(surfaceFacts(h)).toEqual({
			reel: '1 cached, 2 fetching',
			live: '1 reel to play',
		});
	});
});
