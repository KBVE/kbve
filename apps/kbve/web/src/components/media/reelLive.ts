import { esc } from '../dashboard/html';
import { formatBytes, type ReelTorrent } from './reelService';

const airTime = (t: ReelTorrent) => t.completed_at ?? t.last_access ?? 0;

/** What airs, in order: finished reels, the first finished first; one that
 * finishes while the channel runs joins the tail. */
export function buildQueue(list: ReelTorrent[]): ReelTorrent[] {
	return list
		.filter((t) => t.state === 'Seeding')
		.sort((a, b) => airTime(a) - airTime(b));
}

/** The one after `id`, round to the head, so the channel never runs dry. */
export function after(
	queue: ReelTorrent[],
	id: string | null,
): ReelTorrent | undefined {
	if (!queue.length) return undefined;
	const at = queue.findIndex((t) => t.id === id);
	return queue[(at + 1) % queue.length];
}

export function queueRows(upNext: ReelTorrent[]): string {
	return upNext
		.map(
			(t) =>
				`<li><button type="button" class="rl-queue__btn" data-tune="${esc(t.id)}"><span>${esc(t.name || t.id)}</span><span>${t.size ? formatBytes(t.size) : '—'}</span></button></li>`,
		)
		.join('');
}
