import { esc } from '../dashboard/html';
import { formatBytes, type ReelHealth, type ReelTorrent } from './reelService';

export const RECENT = 6;

export function ago(secs: number, now: number): string {
	const d = Math.max(0, now - secs);
	if (d < 60) return 'just now';
	if (d < 3600) return `${Math.floor(d / 60)} min ago`;
	if (d < 86400) return `${Math.floor(d / 3600)} h ago`;
	return `${Math.floor(d / 86400)} d ago`;
}

/** Finished reels, the newest first. */
export function recent(list: ReelTorrent[]): ReelTorrent[] {
	return list
		.filter((t) => t.state === 'Seeding')
		.sort((a, b) => (b.completed_at ?? 0) - (a.completed_at ?? 0))
		.slice(0, RECENT);
}

export function recentRows(list: ReelTorrent[], now: number): string {
	return recent(list)
		.map((t) => {
			const when = t.completed_at ? ago(t.completed_at, now) : '';
			return `<li class="rl-row"><div class="rl-row__main"><span class="rl-row__name">${esc(t.name || t.id)}</span><span class="rl-row__facts"><span>${esc(formatBytes(t.size))}</span><span>${esc(when)}</span></span></div><div class="rl-row__actions"><a class="bd-btn" href="/media/reel/?id=${encodeURIComponent(t.id)}">Play</a></div></li>`;
		})
		.join('');
}

export interface SurfaceFacts {
	reel: string;
	live: string;
}

export function surfaceFacts(h: ReelHealth | null): SurfaceFacts {
	if (!h) return { reel: '', live: '' };
	const { seeding, leeching } = h.counts;
	return {
		reel: `${seeding} cached, ${leeching} fetching`,
		live: seeding
			? `${seeding} reel${seeding === 1 ? '' : 's'} to play`
			: 'Waiting for a reel to finish',
	};
}
