import { esc } from '../dashboard/html';
import {
	downloadEtaSecs,
	formatCredits,
	formatEta,
	type ReelLive,
	type ReelTorrent,
} from './reelService';

const STATE_TONE: Record<string, string> = {
	Leeching: 'warn',
	Seeding: 'ok',
	Failed: 'crit',
};

const PHASE_LABEL: Record<string, string> = {
	'resolving-metadata': 'resolving metadata',
	connecting: 'connecting to peers',
	downloading: 'downloading',
	moving: 'moving to library',
	ready: 'ready',
	failed: 'failed',
	reaped: 'reaped',
};

export function fmtSize(bytes: number): string {
	if (!bytes) return '—';
	const units = ['B', 'KB', 'MB', 'GB', 'TB'];
	let v = bytes;
	let i = 0;
	while (v >= 1024 && i < units.length - 1) {
		v /= 1024;
		i++;
	}
	return `${v.toFixed(v < 10 && i > 0 ? 1 : 0)} ${units[i]}`;
}

/** What a fetch will cost before the sweep settles it: reel bills `ceil(bytes / MiB)`. */
export function estimatedCredits(
	t: ReelTorrent,
	live: ReelLive | undefined,
): number | null {
	const bytes = t.size > 0 ? t.size : (live?.total_bytes ?? 0);
	return bytes > 0 ? Math.ceil(bytes / (1024 * 1024)) : null;
}

const kept = (parts: (string | null | undefined)[]): string[] =>
	parts.filter((p): p is string => !!p);

interface Bar {
	/** Null while it cannot be told how far along it is. */
	pct: number | null;
	primary: string[];
	secondary: string[];
}

export function progress(
	t: ReelTorrent,
	live: ReelLive | undefined,
): Bar | null {
	if (t.state !== 'Leeching') return null;
	if (live && live.total_bytes > 0) {
		const pct = Math.min(
			100,
			Math.floor((live.progress_bytes / live.total_bytes) * 100),
		);
		const eta = downloadEtaSecs(
			live.progress_bytes,
			live.total_bytes,
			live.download_mbps,
		);
		return {
			pct,
			primary: [
				`${pct}%`,
				`${fmtSize(live.progress_bytes)} of ${fmtSize(live.total_bytes)}`,
			],
			secondary: kept([
				live.download_mbps ? `${live.download_mbps.toFixed(1)} MiB/s` : null,
				`${live.peers_live} peer${live.peers_live === 1 ? '' : 's'}`,
				eta != null ? formatEta(eta) : null,
			]),
		};
	}
	const seen = live?.peers_seen ?? 0;
	return {
		pct: null,
		primary: [seen > 0 ? 'resolving metadata' : 'searching for peers…'],
		secondary: seen > 0 ? [`${seen} seen`] : [],
	};
}

function idle(t: ReelTorrent, live: ReelLive | undefined): string[] {
	if (t.state === 'Seeding' && live?.upload_mbps)
		return [
			'seeding',
			`${live.upload_mbps.toFixed(1)} MiB/s up`,
			`${live.peers_live} peer${live.peers_live === 1 ? '' : 's'}`,
		];
	return t.size ? [fmtSize(t.size)] : [];
}

const facts = (of: string[]) =>
	`<span>${of.map((f) => `<span>${esc(f)}</span>`).join('')}</span>`;

function bar(b: Bar): string {
	const open = b.pct == null;
	return `<div class="reel-bar__track${open ? ' reel-bar__track--indeterminate' : ''}" role="progressbar" aria-label="${esc(b.primary.join(', '))}" aria-valuemin="0" aria-valuemax="100"${open ? '' : ` aria-valuenow="${b.pct}"`}><div class="reel-bar__fill"${open ? '' : ` style="transform: scaleX(${b.pct! / 100})"`}></div></div><div class="reel-bar__meta">${facts(b.primary)}${facts(b.secondary)}</div>`;
}

function cost(t: ReelTorrent, live: ReelLive | undefined): string {
	if (t.refunded_at)
		return `<span title="This fetch failed, so the credits were returned.">refunded ${esc(formatCredits(t.billed_credits))}</span>`;
	if (t.billed_credits != null)
		return `<span title="Charged once when reel pulled this fetch. Re-downloads and streams are free while it stays cached.">${esc(formatCredits(t.billed_credits))}</span>`;
	const est = estimatedCredits(t, live);
	return est == null
		? ''
		: `<span title="Estimated from the torrent size. The charge lands once the fetch is settled.">~${esc(formatCredits(est))}</span>`;
}

/** The library's rows, written as markup for its binder. */
export function libraryRows(
	list: ReelTorrent[],
	live: Record<string, ReelLive>,
	selected: string | null,
	busy: string | null,
): string {
	return list
		.map((t) => {
			const l = live[t.id];
			const b = progress(t, l);
			const playable = t.state === 'Seeding' || t.state === 'Leeching';
			const on = selected === t.id;
			const state = t.phase ? (PHASE_LABEL[t.phase] ?? t.phase) : t.state;
			return `<li class="rl-row"><div class="rl-row__main"><span class="rl-row__name">${esc(t.name || t.id)}</span><span class="rl-row__facts"><span class="bd-pill" data-tone="${STATE_TONE[t.state] ?? ''}">${esc(state)}</span>${cost(t, l)}</span>${t.state !== 'Failed' ? `<div class="rl-row__progress">${b ? bar(b) : `<div class="reel-bar__meta">${facts(idle(t, l))}</div>`}</div>` : ''}${t.error ? `<p class="rl-error">${esc(t.error)}</p>` : ''}</div><div class="rl-row__actions"><button type="button" class="bd-btn" aria-pressed="${on}" data-play="${esc(t.id)}"${playable ? '' : ' disabled'}>${on ? 'Playing' : 'Play'}</button><button type="button" class="bd-btn bd-btn--danger" data-delete="${esc(t.id)}"${busy === t.id ? ' disabled' : ''}>Delete</button></div></li>`;
		})
		.join('');
}
