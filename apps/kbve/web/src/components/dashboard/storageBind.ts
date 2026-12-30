import { $auth } from '@kbve/droid/state/auth';
import { initSupa, getSupa } from '@/lib/supa';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import { placeholder, setRows, finder, clock } from './binder';
import { ago } from './clickhouseView';
import {
	DRIVE_QUERIES,
	HOST_QUERIES,
	BACKUP_QUERIES,
	BACKUP_TILES,
	driveRowHtml,
	driveSeenLine,
	hostReportLine,
	hostRowHtml,
	backupValues,
	toDriveReport,
	toHostReport,
	type DriveReport,
	type HostReport,
	type Backups,
} from './backupView';
import {
	DASH,
	TILES,
	diskRowHtml,
	filterVolumes,
	tileValues,
	toDisks,
	toVolume,
	volumeCounts,
	volumeRowHtml,
	type Disk,
	type RawNode,
	type RawVolume,
	type Volume,
	type VolumeFilter,
} from './storageView';

const PROXY = `${DASH_PROXY_BASE}/dashboard/storage/proxy`;
const POLL_MS = 30_000;
const TIMEOUT_MS = 15_000;
const CACHE_KEY = 'cache:storage:longhorn';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';

interface Snapshot {
	user_id: string;
	at: number;
	volumes: Volume[];
	disks: Disk[];
	/** When the disks were read, which a failed read leaves behind `at`. */
	disksAt?: number;
}

export class HttpError extends Error {
	constructor(public status: number) {
		super(`HTTP ${status}`);
	}
}

async function collection<T>(path: string, token: string): Promise<T[]> {
	const res = await fetch(`${PROXY}/${path}`, {
		headers: { Authorization: `Bearer ${token}` },
		signal: AbortSignal.timeout(TIMEOUT_MS),
	});
	if (!res.ok) throw new HttpError(res.status);
	const json = (await res.json()) as { data?: T[] };
	return Array.isArray(json?.data) ? json.data : [];
}

export interface StorageDeps {
	token: () => Promise<string | null>;
	volumes: (token: string) => Promise<RawVolume[]>;
	nodes: (token: string) => Promise<RawNode[]>;
	backups: (token: string) => Promise<Backups>;
	hosts: (token: string) => Promise<HostReport>;
	drives: (token: string) => Promise<DriveReport>;
}

async function readBackups(token: string): Promise<Backups> {
	const { promInstant } = await import('./grafanaService');
	const entries = await Promise.all(
		Object.entries(BACKUP_QUERIES).map(async ([k, q]) => [k, await promInstant(token, q)]),
	);
	return Object.fromEntries(entries) as Backups;
}

async function readHost(token: string): Promise<HostReport> {
	const { promInstant, promVector } = await import('./grafanaService');
	const { reportedAt, ...vectors } = HOST_QUERIES;
	const [at, ...rows] = await Promise.all([
		promInstant(token, reportedAt),
		...Object.values(vectors).map((q) => promVector(token, q)),
	]);
	const keys = Object.keys(vectors) as (keyof typeof vectors)[];
	return toHostReport(
		Object.fromEntries(keys.map((k, i) => [k, rows[i]])) as Parameters<typeof toHostReport>[0],
		at as number | null,
	);
}

async function readDrives(token: string): Promise<DriveReport> {
	const { promVector } = await import('./grafanaService');
	const keys = Object.keys(DRIVE_QUERIES) as (keyof typeof DRIVE_QUERIES)[];
	const rows = await Promise.all(keys.map((k) => promVector(token, DRIVE_QUERIES[k])));
	return toDriveReport(
		Object.fromEntries(keys.map((k, i) => [k, rows[i]])) as Parameters<typeof toDriveReport>[0],
	);
}

const liveDeps: StorageDeps = {
	token: async () => {
		const res = await Promise.race([
			getSupa().getSession(),
			new Promise<null>((r) => setTimeout(() => r(null), TIMEOUT_MS)),
		]).catch(() => null);
		return (res?.session?.access_token as string | undefined) ?? null;
	},
	volumes: (t) => collection<RawVolume>('volumes', t),
	nodes: (t) => collection<RawNode>('nodes', t),
	backups: readBackups,
	hosts: readHost,
	drives: readDrives,
};

function readCache(uid: string): Snapshot | null {
	try {
		const s = JSON.parse(localStorage.getItem(CACHE_KEY) || 'null');
		return s?.user_id === uid && Array.isArray(s.volumes) ? s : null;
	} catch {
		return null;
	}
}

function writeCache(s: Snapshot): void {
	try {
		localStorage.setItem(CACHE_KEY, JSON.stringify(s));
	} catch {
		/* quota */
	}
}

export function bindStorage(
	root: HTMLElement,
	deps: StorageDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);
	const $$ = <T extends Element>(s: string) =>
		Array.from(root.querySelectorAll<T>(s));

	let view: View = 'loading';
	let filter: VolumeFilter = 'all';
	let query = '';
	let snap: Snapshot | null = null;
	let fromCache = false;
	let busy = false;
	let error: string | null = null;
	let disksError: string | null = null;
	let backups: Backups | null = null;
	let backupsError: string | null = null;
	let hosts: HostReport | null = null;
	let hostError: string | null = null;
	let drives: DriveReport | null = null;
	let driveError: string | null = null;
	let uid: string | null = null;
	let disposed = false;

	const setView = (v: View) => {
		view = v;
		if (v === 'unauthenticated' || v === 'forbidden')
			document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['stView'] = v;
	};

	const paintToolbar = () => {
		const label = $<HTMLElement>('[data-st-updated]');
		if (label) {
			label.style.color = error ? 'var(--kbve-status-critical)' : '';
			label.title = error ?? '';
			const text = error
				? snap
					? `Fetch failed, from ${ago(snap.at, Date.now())}`
					: 'Fetch failed'
				: fromCache && snap
					? `Cached ${ago(snap.at, Date.now())}`
					: snap
						? `Updated ${clock(snap.at)}`
						: DASH;
			if (label.textContent !== text) label.textContent = text;
		}
		const btn = $<HTMLButtonElement>('[data-st-refresh]');
		if (btn) {
			btn.disabled = view !== 'ready' || busy;
			btn.toggleAttribute('data-busy', busy);
		}
	};

	const paintTiles = () => {
		const vals = tileValues(snap?.volumes ?? null);
		for (const t of TILES) {
			const el = $<HTMLElement>(`[data-st-tile="${t.id}"]`);
			if (!el) continue;
			el.dataset['tone'] = vals[t.id].tone;
			const v = el.querySelector('[data-v]');
			if (v && v.textContent !== vals[t.id].value)
				v.textContent = vals[t.id].value;
		}
	};

	const paintBackups = () => {
		const vals = backupValues(backups, Date.now());
		for (const t of BACKUP_TILES) {
			const el = $<HTMLElement>(`[data-st-backup="${t.id}"]`);
			if (!el) continue;
			el.dataset['tone'] = vals[t.id].tone;
			const v = el.querySelector('[data-v]');
			if (v && v.textContent !== vals[t.id].value)
				v.textContent = vals[t.id].value;
		}
		const note = $<HTMLElement>('[data-st-backups-error]');
		if (note) {
			note.hidden = !backupsError;
			note.textContent = backupsError ?? '';
		}
		const now = Date.now();
		const line = $<HTMLElement>('[data-st-host-report]');
		if (line) {
			const r = hostReportLine(hosts, now);
			line.dataset['tone'] = hostError ? 'crit' : r.tone;
			line.textContent = hostError ?? r.text;
		}
		const list = $('[data-st-host]');
		const rows = hosts?.targets ?? [];
		if (list) setRows(list, rows.map((t) => hostRowHtml(t, now)).join(''));
		placeholder(
			list,
			$<HTMLElement>('[data-st-host-empty]'),
			!hosts && !hostError,
			rows.length,
			hostError ?? 'No host copies reported yet',
		);
		const seen = $<HTMLElement>('[data-st-drive-report]');
		if (seen) {
			const r = driveSeenLine(drives, now);
			seen.dataset['tone'] = driveError ? 'crit' : r.tone;
			seen.textContent = driveError ?? r.text;
		}
		const driveList = $('[data-st-drive]');
		const copies = drives?.copies ?? [];
		if (driveList) setRows(driveList, copies.map((c) => driveRowHtml(c, now)).join(''));
		placeholder(
			driveList,
			$<HTMLElement>('[data-st-drive-empty]'),
			!drives && !driveError,
			copies.length,
			driveError ?? 'No drive copies reported yet: run backup drive-report with a drive plugged in',
		);
	};

	const loadBackups = async (token: string, id: string) => {
		try {
			const b = await deps.backups(token);
			if (disposed || uid !== id) return;
			backups = b;
			backupsError = null;
		} catch (e) {
			if (disposed || uid !== id) return;
			backups = null;
			backupsError = `Could not read the backups (${e instanceof Error ? e.message : 'failed'}).`;
		}
		paintBackups();
	};

	const loadHost = async (token: string, id: string) => {
		try {
			const r = await deps.hosts(token);
			if (disposed || uid !== id) return;
			hosts = r;
			hostError = null;
		} catch (e) {
			if (disposed || uid !== id) return;
			hosts = null;
			hostError = `Could not read the host copies (${e instanceof Error ? e.message : 'failed'}).`;
		}
		paintBackups();
	};

	const loadDrives = async (token: string, id: string) => {
		try {
			const r = await deps.drives(token);
			if (disposed || uid !== id) return;
			drives = r;
			driveError = null;
		} catch (e) {
			if (disposed || uid !== id) return;
			drives = null;
			driveError = `Could not read the drive copies (${e instanceof Error ? e.message : 'failed'}).`;
		}
		paintBackups();
	};

	const paintDisks = () => {
		const list = $('[data-st-disks]');
		const disks = snap?.disks ?? [];
		if (list) setRows(list, disks.map(diskRowHtml).join(''));
		const note = $<HTMLElement>('[data-st-disks-empty]');
		const asOf =
			disks.length && snap ? ` Shown as of ${ago(snap.disksAt ?? snap.at, Date.now())}.` : '';
		placeholder(
			list,
			note,
			!snap && !error,
			disks.length,
			!snap ? (error ?? '') : disksError ? `${disksError}${asOf}` : 'No disks reported',
		);
		if (note && snap && disksError) note.hidden = false;
	};

	const paintVolumes = () => {
		const vols = snap?.volumes ?? [];
		const counts = volumeCounts(vols);
		for (const b of $$<HTMLButtonElement>('[data-st-filter]')) {
			const id = b.dataset['stFilter'] as VolumeFilter;
			b.setAttribute('aria-pressed', String(id === filter));
			const c = b.querySelector('[data-st-count]');
			const text = snap ? String(counts[id]) : DASH;
			if (c && c.textContent !== text) c.textContent = text;
		}
		const rows = filterVolumes(vols, filter, query);
		const list = $('[data-st-volumes]');
		if (list) setRows(list, rows.map(volumeRowHtml).join(''));
		placeholder(
			list,
			$<HTMLElement>('[data-st-volumes-empty]'),
			!snap && !error,
			rows.length,
			!snap
				? (error ?? '')
				: query || filter !== 'all'
					? 'No volumes match'
					: 'No volumes',
		);
	};

	const paint = () => {
		paintToolbar();
		paintTiles();
		paintBackups();
		paintDisks();
		paintVolumes();
	};

	const load = async () => {
		if (busy || !uid || disposed) return;
		const id = uid;
		busy = true;
		error = null;
		paintToolbar();
		try {
			const token = await deps.token();
			if (!token) throw new Error('Could not read your session');
			void loadBackups(token, id);
			void loadHost(token, id);
			void loadDrives(token, id);
			const [vols, nodes] = await Promise.all([
				deps.volumes(token),
				deps.nodes(token).then(
					(n) => ({ n, failed: null }),
					(e) => ({ n: null, failed: e instanceof Error ? e.message : 'failed' }),
				),
			]);
			if (disposed || uid !== id) return;
			disksError = nodes.failed && `Could not read the disks (${nodes.failed}).`;
			const now = Date.now();
			snap = {
				user_id: id,
				at: now,
				volumes: vols
					.map(toVolume)
					.sort((a, b) => a.claim.localeCompare(b.claim)),
				disks: nodes.n ? toDisks(nodes.n) : (snap?.disks ?? []),
				disksAt: nodes.n ? now : (snap?.disksAt ?? snap?.at),
			};
			fromCache = false;
			writeCache(snap);
		} catch (e) {
			if (e instanceof HttpError && e.status === 403) {
				setView('forbidden');
			} else {
				error =
					e instanceof HttpError && e.status === 503
						? 'Longhorn proxy not configured'
						: e instanceof HttpError && e.status === 401
							? 'Session rejected, sign in again'
							: e instanceof Error
								? e.message
								: 'Failed to load storage';
			}
		} finally {
			busy = false;
			if (!disposed) paint();
		}
	};

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			snap = null;
			backups = null;
			hosts = null;
			drives = null;
			setView('unauthenticated');
			paint();
			return;
		}
		if (uid === id) return;
		uid = id;
		if (view !== 'forbidden') setView('ready');
		const cached = readCache(id);
		if (cached) {
			snap = cached;
			fromCache = true;
		}
		paint();
		void load();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const f = t.closest<HTMLElement>('[data-st-filter]');
		if (f) {
			filter = f.dataset['stFilter'] as VolumeFilter;
			return paintVolumes();
		}
		if (t.closest('[data-st-refresh]')) void load();
	};
	const onInput = (e: Event) => {
		const t = e.target as HTMLInputElement;
		if (!t.matches('[data-st-search]')) return;
		query = t.value;
		paintVolumes();
	};
	root.addEventListener('click', onClick);
	root.addEventListener('input', onInput);

	const { id } = $auth.get();
	const early = id ? readCache(id) : null;
	if (early) {
		snap = early;
		fromCache = true;
	}
	paint();

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (disposed) return;
			off = $auth.subscribe(applyAuth);
		});

	const timer = window.setInterval(() => {
		if (document.visibilityState === 'visible' && view === 'ready') void load();
	}, POLL_MS);

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('input', onInput);
		off?.();
		window.clearInterval(timer);
	};
}
