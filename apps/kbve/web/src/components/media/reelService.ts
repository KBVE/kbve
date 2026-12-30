import { atom } from 'nanostores';
import { authedApiFetch, ApiError } from '@/lib/apiFetch';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import type { ReelStreamErrorCode, ReelStreamPayload } from '@kbve/droid';

export type ReelState =
	'idle' | 'loading' | 'probing' | 'hls' | 'reconnecting' | 'error';

export const $reelState = atom<ReelState>('idle');
export const $reelError = atom<string | null>(null);
export const $reelName = atom<string | null>(null);
export const $reelNotice = atom<string | null>(null);
export const $reelStatus = atom<ReelStreamPayload | null>(null);

// The reel the player is currently bound to. Clicking Play in the console sets
// this; the player island reacts and starts playback in place — no navigation,
// no second click.
export const $reelSelectedId = atom<string | null>(null);

export function selectReel(id: string): void {
	$reelSelectedId.set(id);
	if (typeof window !== 'undefined') {
		const url = new URL(window.location.href);
		url.searchParams.set('id', id);
		url.searchParams.delete('file');
		// Keep the URL shareable/refresh-safe without reloading the page.
		window.history.replaceState(null, '', url);
	}
}

export interface ReelDetail {
	id?: string;
	name?: string;
	state?: string;
	[key: string]: unknown;
}

export type ReelTorrentState = 'Leeching' | 'Seeding' | 'Reaped' | 'Failed';
export type ReelPhase =
	| 'resolving-metadata'
	| 'connecting'
	| 'downloading'
	| 'moving'
	| 'ready'
	| 'failed'
	| 'reaped';

export interface ReelTorrent {
	id: string;
	name: string;
	size: number;
	state: ReelTorrentState;
	phase?: ReelPhase;
	completed_at?: number | null;
	last_access: number;
	error?: string | null;
	/** Credits charged for pulling this fetch, once the sweep settles it. */
	billed_credits?: number | null;
	billed_at?: number | null;
	refunded_at?: number | null;
	billing_error?: string | null;
}

export interface ReelLive {
	id: string;
	progress_bytes: number;
	total_bytes: number;
	finished: boolean;
	download_mbps: number;
	upload_mbps: number;
	peers_live: number;
	peers_seen: number;
	peers_connecting: number;
}

export interface ReelCounts {
	total: number;
	leeching: number;
	seeding: number;
	failed: number;
}

export interface ReelStatusTorrent extends ReelTorrent {
	phase: ReelPhase;
	live?: ReelLive;
}

export interface ReelVpnExit {
	public_ip: string;
	country: string;
	city: string;
}

export interface ReelStatusReport {
	vpn_ok: boolean;
	trackers: number;
	bt_listen_port?: number;
	forwarded_port?: number;
	inbound_ready: boolean;
	port_rotations: number;
	vpn_fail_streak: number;
	vpn_exit?: ReelVpnExit;
	streams?: number;
	counts: ReelCounts;
	torrents: ReelStatusTorrent[];
}

export interface ReelHealth {
	vpn_ok: boolean;
	trackers: number;
	bt_listen_port?: number;
	forwarded_port?: number;
	inbound_ready: boolean;
	port_rotations: number;
	vpn_fail_streak: number;
	vpn_exit?: ReelVpnExit;
	streams?: number;
	counts: ReelCounts;
}

export const $reelList = atom<ReelTorrent[]>([]);
export const $reelListError = atom<string | null>(null);
export const $reelListLoading = atom<boolean>(false);
export const $reelLive = atom<Record<string, ReelLive>>({});
export const $reelHealth = atom<ReelHealth | null>(null);

export const REEL_PATH: string =
	(import.meta.env.PUBLIC_REEL_BASE as string | undefined) ?? '/api/v1/reel';
const MEDIA_BASE = `${DASH_PROXY_BASE}${REEL_PATH}`;

const BACKOFF_BASE_MS = 1000;
const BACKOFF_CAP_MS = 5000;

let mediaTokenCache: { token: string; expiresAtMs: number } | null = null;

// Why a token could not be minted. Only a real 401/403 means the viewer isn't
// signed in — every other failure (proxy 502, reel restart, offline) used to be
// reported as "sign in to watch", which sent signed-in users chasing an auth
// problem that didn't exist.
export interface MediaTokenResult {
	token: string | null;
	code: ReelStreamErrorCode;
	message: string;
}

export async function mediaToken(force = false): Promise<MediaTokenResult> {
	const ok = (token: string): MediaTokenResult => ({
		token,
		code: 'unknown',
		message: '',
	});
	const dev = import.meta.env.PUBLIC_REEL_TOKEN as string | undefined;
	if (dev) return ok(dev);
	if (!force && mediaTokenCache && mediaTokenCache.expiresAtMs > Date.now()) {
		return ok(mediaTokenCache.token);
	}
	try {
		const res = await authedApiFetch<{ token: string; exp: number }>(
			`${REEL_PATH}/media-token`,
		);
		mediaTokenCache = {
			token: res.token,
			expiresAtMs: Date.now() + Math.max(0, res.exp - 30) * 1000,
		};
		return ok(res.token);
	} catch (e) {
		const status = e instanceof ApiError ? e.status : 0;
		if (status === 401 || status === 403) {
			mediaTokenCache = null;
			return {
				token: null,
				code: 'sign-in',
				message: 'sign in to watch',
			};
		}
		// Transient: keep a still-valid cached token so playback survives a
		// blip instead of tearing down over a failed refresh.
		if (mediaTokenCache && mediaTokenCache.expiresAtMs > Date.now()) {
			return ok(mediaTokenCache.token);
		}
		mediaTokenCache = null;
		return {
			token: null,
			code: 'network',
			message: status
				? `reel access service returned ${status} — retrying`
				: 'cannot reach the reel access service — retrying',
		};
	}
}

export function formatEta(secs: number | null | undefined): string {
	if (secs == null || !Number.isFinite(secs) || secs < 0) return '';
	if (secs < 1) return 'almost done';
	if (secs < 60) return `~${Math.round(secs)}s left`;
	if (secs < 3600) {
		const m = Math.floor(secs / 60);
		const s = Math.round(secs % 60);
		return s > 0 ? `~${m}m ${s}s left` : `~${m}m left`;
	}
	const h = Math.floor(secs / 3600);
	const m = Math.round((secs % 3600) / 60);
	return m > 0 ? `~${h}h ${m}m left` : `~${h}h left`;
}

// librqbit reports speed in MiB/s
export function downloadEtaSecs(
	progressBytes: number,
	totalBytes: number,
	mibps: number,
): number | null {
	const remaining = totalBytes - progressBytes;
	const bytesPerSec = mibps * 1024 * 1024;
	if (remaining <= 0 || bytesPerSec <= 0) return null;
	return remaining / bytesPerSec;
}

export function mediaUrl(
	id: string,
	suffix: string,
	token: string | null,
): string {
	const base = `${MEDIA_BASE}/torrents/${encodeURIComponent(id)}${suffix}`;
	if (!token) return base;
	const sep = suffix.includes('?') ? '&' : '?';
	return `${base}${sep}access_token=${encodeURIComponent(token)}`;
}

// Native <video> HLS (iOS Safari) can't send an Authorization header, and the
// relative child-playlist/segment URLs drop the query-string token — so scope
// the media token into a cookie the browser sends with every media subrequest.
export function setMediaCookie(token: string): void {
	if (typeof document === 'undefined') return;
	const maxAge = mediaTokenCache
		? Math.max(0, Math.floor((mediaTokenCache.expiresAtMs - Date.now()) / 1000))
		: 300;
	const secure = location.protocol === 'https:' ? '; Secure' : '';
	document.cookie = `reel_media_token=${token}; Path=${MEDIA_BASE}; Max-Age=${maxAge}; SameSite=Lax${secure}`;
}

export interface ReelFile {
	index: number;
	name: string;
	size: number;
	content_type: string;
}

export interface ReelFileListing {
	id: string;
	name: string;
	archive_name: string;
	total_bytes: number;
	/** Unix seconds. Reel reaps a torrent this long after its last access, and
	 * every listing or download pushes the window forward. */
	expires_at: number;
	files: ReelFile[];
}

export class ReelFilesNotReady extends Error {
	constructor(message: string) {
		super(message);
		this.name = 'ReelFilesNotReady';
	}
}

export async function fetchReelFiles(id: string): Promise<ReelFileListing> {
	try {
		return await authedApiFetch<ReelFileListing>(
			`${REEL_PATH}/torrents/${encodeURIComponent(id)}/files`,
		);
	} catch (e) {
		// 425 is the server saying "still downloading", not a failure — the
		// panel polls through it instead of showing an error.
		if (e instanceof ApiError && e.status === 425) {
			throw new ReelFilesNotReady(
				'still downloading — files can be saved once it completes',
			);
		}
		throw e;
	}
}

/// A download is a top-level navigation, so it cannot carry an Authorization
/// header — the media token rides in the query string exactly like playback.
async function downloadHref(id: string, suffix: string): Promise<string> {
	const minted = await mediaToken();
	if (!minted.token) throw new Error(minted.message || 'sign in to download');
	setMediaCookie(minted.token);
	return mediaUrl(id, suffix, minted.token);
}

export function fileDownloadHref(id: string, index: number): Promise<string> {
	return downloadHref(id, `/files/${index}`);
}

export function archiveDownloadHref(id: string): Promise<string> {
	return downloadHref(id, '/archive.zip');
}

export function clipDownloadHref(id: string, path: string): Promise<string> {
	return downloadHref(id, path);
}

/** Reel bills one credit per MiB, once, when it has to pull the bytes. */
export function formatCredits(n: number | null | undefined): string {
	if (n == null || !Number.isFinite(n) || n < 0) return '';
	return `${n.toLocaleString()} cr`;
}

export function formatBytes(n: number | null | undefined): string {
	if (n == null || !Number.isFinite(n) || n < 0) return '';
	if (n < 1024) return `${n} B`;
	const units = ['KB', 'MB', 'GB', 'TB'];
	let v = n / 1024;
	let i = 0;
	while (v >= 1024 && i < units.length - 1) {
		v /= 1024;
		i++;
	}
	return `${v.toFixed(v < 10 ? 1 : 0)} ${units[i]}`;
}

export function formatExpiry(
	expiresAtSecs: number | null | undefined,
	nowMs: number = Date.now(),
): string {
	if (!expiresAtSecs || !Number.isFinite(expiresAtSecs)) return '';
	const left = expiresAtSecs * 1000 - nowMs;
	if (left <= 0) return 'expired';
	const mins = Math.round(left / 60000);
	if (mins < 60) return `${mins}m left`;
	const h = Math.floor(mins / 60);
	const m = mins % 60;
	return m > 0 ? `${h}h ${m}m left` : `${h}h left`;
}

export async function listTorrents(): Promise<ReelTorrent[]> {
	return authedApiFetch<ReelTorrent[]>(`${REEL_PATH}/torrents`);
}

export async function addTorrent(source: string): Promise<string> {
	const res = await authedApiFetch<{ id: string }>(`${REEL_PATH}/torrents`, {
		method: 'POST',
		body: JSON.stringify({ source }),
	});
	return res.id;
}

export async function deleteTorrent(id: string): Promise<void> {
	await authedApiFetch<void>(
		`${REEL_PATH}/torrents/${encodeURIComponent(id)}`,
		{ method: 'DELETE' },
	);
}

export async function fetchStatus(): Promise<ReelStatusReport> {
	return authedApiFetch<ReelStatusReport>(`${REEL_PATH}/status`);
}

export async function refreshReelList(): Promise<void> {
	$reelListLoading.set(true);
	try {
		const report = await fetchStatus();
		$reelList.set(report.torrents);
		$reelLive.set(
			Object.fromEntries(
				report.torrents
					.filter((t) => t.live)
					.map((t) => [t.id, t.live as ReelLive]),
			),
		);
		$reelHealth.set({
			vpn_ok: report.vpn_ok,
			trackers: report.trackers,
			bt_listen_port: report.bt_listen_port,
			forwarded_port: report.forwarded_port,
			inbound_ready: report.inbound_ready,
			port_rotations: report.port_rotations,
			vpn_fail_streak: report.vpn_fail_streak,
			vpn_exit: report.vpn_exit,
			streams: report.streams,
			counts: report.counts,
		});
		$reelListError.set(null);
	} catch (e) {
		// While polling (we already have a snapshot), a transient auth gap
		// (401 during a token refresh) or an upstream blip (502/503 while the
		// reel pod rolls) shouldn't wipe the view or flash an error — keep the
		// last good data and let the next tick recover.
		const status = e instanceof ApiError ? e.status : 0;
		const transient = status === 401 || status === 502 || status === 503;
		if (transient && $reelList.get().length > 0) {
			return;
		}
		$reelListError.set(
			status === 401
				? 'sign in as staff to manage reels'
				: e instanceof Error
					? e.message
					: String(e),
		);
	} finally {
		$reelListLoading.set(false);
	}
}

export function backoffMs(attempt: number): number {
	return Math.min(BACKOFF_BASE_MS * Math.pow(1.5, attempt), BACKOFF_CAP_MS);
}
