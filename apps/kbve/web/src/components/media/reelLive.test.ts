import { describe, expect, it, vi } from 'vitest';

vi.mock('./reelService', () => ({ formatBytes: (n: number) => `${n} B` }));

import { after, buildQueue, queueRows } from './reelLive';
import type { ReelTorrent } from './reelService';

const t = (
	id: string,
	state: ReelTorrent['state'],
	done: number,
): ReelTorrent => ({
	id,
	name: id,
	size: 10,
	state,
	completed_at: done,
	last_access: 0,
});

describe('live channel', () => {
	it('airs finished reels, the first finished first', () => {
		const q = buildQueue([
			t('b', 'Seeding', 20),
			t('x', 'Leeching', 1),
			t('a', 'Seeding', 10),
		]);
		expect(q.map((r) => r.id)).toEqual(['a', 'b']);
	});

	it('goes on to the next, round to the head', () => {
		const q = [t('a', 'Seeding', 1), t('b', 'Seeding', 2)];
		expect(after(q, 'a')?.id).toBe('b');
		expect(after(q, 'b')?.id).toBe('a');
		expect(after(q, null)?.id).toBe('a');
		expect(after([], 'a')).toBeUndefined();
	});

	it('lists what is up next, escaped', () => {
		const html = queueRows([{ ...t('a', 'Seeding', 1), name: '<i>x</i>' }]);
		expect(html).toContain('data-tune="a"');
		expect(html).toContain('&lt;i&gt;x&lt;/i&gt;');
		expect(html).toContain('10 B');
	});
});
