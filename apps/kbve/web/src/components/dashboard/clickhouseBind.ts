import { $auth } from '@kbve/droid/state/auth';
import { initSupa } from '@/lib/supa';
import type {
	ErrorGroup,
	FiringAlert,
	LogLine,
	LogStat,
	LogVolumeBucket,
} from '@kbve/proto/clickhouse-schema';
import { countTo, setFigure } from './countUp';
import {
	ForbiddenError,
	fetchErrorGroups,
	fetchFiringAlerts,
	fetchIndexedLogs,
	fetchStats,
	fetchVolume,
} from './clickhouseService';
import {
	DASH,
	RANGES,
	alertsHtml,
	comparable,
	delta,
	axisTimes,
	filterChipsHtml,
	logKey,
	type ChipKey,
	bucketFor,
	bucketLabel,
	compact,
	shapeVolume,
	timeTick,
	volumeSvg,
	volumeTableHtml,
	type Bucket,
	errorGroupsHtml,
	fmt,
	logRowsHtml,
	minutesOf,
	mixShares,
	namespaceRowsHtml,
	readFilters,
	shapeStats,
	writeFilters,
	type Filters,
	type LevelId,
	type RangeId,
	type StatsView,
} from './clickhouseView';
import { sessionToken } from './sessionFetch';
import { activeView, dropView, loadViews, saveView, storeViews, viewsHtml } from './clickhouseViews';
import { finder, setText } from './binder';

type View = 'loading' | 'unauthenticated' | 'forbidden' | 'ready';
type Part = 'stats' | 'groups' | 'feed' | 'volume' | 'alerts';

const POLL_MS = 60_000;
const TONE_LABEL = { error: 'Error', warn: 'Warn', info: 'Info', other: 'Heartbeat & other' } as const;
const FEED_LIMIT = 300;
const TAIL_MS = 5_000;

export interface ClickHouseDeps {
	token: () => Promise<string | null>;
	stats: typeof fetchStats;
	groups: typeof fetchErrorGroups;
	feed: typeof fetchIndexedLogs;
	volume: typeof fetchVolume;
	alerts: typeof fetchFiringAlerts;
	now: () => number;
	storage?: Pick<Storage, 'getItem' | 'setItem'> | null;
}

const liveDeps: ClickHouseDeps = {
	token: sessionToken,
	stats: fetchStats,
	groups: fetchErrorGroups,
	feed: fetchIndexedLogs,
	volume: fetchVolume,
	alerts: fetchFiringAlerts,
	now: () => Date.now(),
};

export function bindClickHouse(
	root: HTMLElement,
	deps: ClickHouseDeps = liveDeps,
	boot: () => Promise<void> = initSupa,
): () => void {
	const $ = finder(root);

	let filters: Filters = readFilters(location.search);
	let views = loadViews(deps.storage);
	let viewsPainted = '';
	let uid: string | null = null;
	let disposed = false;
	let stats: StatsView | null = null;
	let groups: ErrorGroup[] | null = null;
	let statsPrev: StatsView | null = null;
	let feed: LogLine[] | null = null;
	let volume: Bucket[] | null = null;
	let alerts: FiringAlert[] | null = null;
	let live = false;
	let seen: Set<string> | null = null;
	let volumeFor = '';
	let updated: number | null = null;
	const busy: Record<Part, boolean> = { stats: false, groups: false, feed: false, volume: false, alerts: false };
	const errors: Record<Part, string | null> = { stats: null, groups: null, feed: null, volume: null, alerts: null };
	const inflight: Partial<Record<Part, AbortController>> = {};

	const setView = (v: View) => {
		if (v === 'unauthenticated' || v === 'forbidden')
			document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['chView'] = v;
	};

	const noLogs = () => stats?.all.total === 0;

	const setState = (part: Part) => {
		const els = root.querySelectorAll<HTMLElement>(`[data-ch-part="${part}"]`);
		const data = { stats, groups, feed, volume, alerts }[part];
		const has = data !== null;
		const empty =
			part === 'stats'
				? !stats?.namespaces.length
				: part === 'volume'
					? !volume?.some((b) => b.total > 0)
					: !(data as unknown[] | null)?.length;
		// The cluster always logs: a window without a line says nothing about errors.
		const error =
			errors[part] ??
			(part === 'groups' && has && empty && noLogs() ? 'No log lines in this window' : null);
		const state = error
			? 'error'
			: !has
				? 'loading'
				: empty
					? 'empty'
					: 'full';
		els.forEach((el) => {
			el.dataset['state'] = state;
			el.toggleAttribute('data-busy', busy[part]);
			setText(el.querySelector('[data-ch-error]'), error ?? '');
		});
	};

	const paintControls = () => {
		root.querySelectorAll<HTMLButtonElement>('[data-ch-range]').forEach((b) =>
			b.setAttribute('aria-pressed', String(b.dataset['chRange'] === filters.range)),
		);
		root.querySelectorAll<HTMLButtonElement>('[data-ch-level]').forEach((b) =>
			b.setAttribute('aria-pressed', String(b.dataset['chLevel'] === filters.level)),
		);
		const q = $<HTMLInputElement>('[data-ch-q]');
		if (q && document.activeElement !== q && q.value !== filters.q) q.value = filters.q;
		const scope = $<HTMLElement>('[data-ch-scope]');
		const narrowed = isNarrowed();
		if (scope) {
			scope.hidden = !narrowed;
			const chips = scope.querySelector('[data-ch-chips]');
			if (chips) {
				const html = filterChipsHtml(filters);
				if (chips.innerHTML !== html) chips.innerHTML = html;
			}
		}
		root.toggleAttribute('data-scoped', !!filters.ns);
		const viewList = $<HTMLElement>('[data-ch-views]');
		const viewHtml = viewsHtml(views, activeView(views, filters)?.id);
		if (viewList && viewHtml !== viewsPainted) {
			const focused = viewList.contains(document.activeElement)
				? (document.activeElement as HTMLElement).dataset['chSaved']
				: undefined;
			viewList.innerHTML = viewHtml;
			viewsPainted = viewHtml;
			if (focused) viewList.querySelector<HTMLElement>(`[data-ch-saved="${CSS.escape(focused)}"]`)?.focus();
		}
		const hb = $<HTMLButtonElement>('[data-ch-hb]');
		if (hb) hb.setAttribute('aria-pressed', String(filters.hb));
		const tail = $<HTMLButtonElement>('[data-ch-live]');
		if (tail) {
			tail.setAttribute('aria-pressed', String(live));
			setText(tail.querySelector('[data-ch-live-label]'), live ? (paused() ? 'Paused' : 'Live') : 'Live tail');
			tail.toggleAttribute('data-paused', live && paused());
		}
		const refresh = $<HTMLButtonElement>('[data-ch-refresh]');
		if (refresh) {
			const any = busy.stats || busy.groups || busy.feed || busy.volume || busy.alerts;
			refresh.disabled = !uid || any;
			refresh.toggleAttribute('data-busy', any);
		}
		setText(
			$('[data-ch-updated]'),
			updated
				? `Updated ${new Date(updated).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false })}`
				: DASH,
		);
	};

	const paintStats = () => {
		const failed = !!errors.stats || noLogs();
		const all = stats?.all;
		const scoped = filters.ns
			? stats?.namespaces.find((n) => n.name === filters.ns)
			: undefined;
		const m = scoped ?? all;
		// Figures climb from zero in place; only a failed or empty answer writes a dash.
		const tile = (id: string, v: number | null) => {
			const el = $(`[data-ch-tile="${id}"] [data-v]`);
			if (failed) setFigure(el, DASH);
			else if (v !== null) countTo(el, v);
		};
		tile('total', m ? m.total : null);
		tile('error', m ? m.error : null);
		tile('warn', m ? m.warn : null);
		const before = filters.ns
			? (statsPrev?.namespaces.find((n) => n.name === filters.ns) ?? (statsPrev ? { total: 0, error: 0, warn: 0 } : null))
			: (statsPrev?.all ?? null);
		const period = RANGES.find((r) => r.id === filters.range)?.label ?? '';
		for (const id of ['total', 'error', 'warn'] as const) {
			const el = $<HTMLElement>(`[data-ch-tile="${id}"] [data-d]`);
			if (!el) continue;
			const d = m && before && !failed ? delta(m[id], before[id], period) : null;
			el.hidden = !d;
			setText(el, d?.text ?? '');
			if (d) el.dataset['dir'] = d.dir;
		}
		tile('ns', stats ? stats.namespaces.length : null);
		tile('svc', stats ? stats.services : null);
		const shares = m ? mixShares(m) : null;
		const mix = $<HTMLElement>('[data-ch-mix]');
		if (mix && failed)
			for (const t of ['error', 'warn', 'info', 'other'] as const) {
				mix.style.removeProperty(`--chx-${t}`);
				setText(mix.querySelector(`[data-ch-mix-n="${t}"]`), DASH);
			}
		else if (mix && shares)
			for (const t of ['error', 'warn', 'info', 'other'] as const) {
				mix.style.setProperty(`--chx-${t}`, `${shares[t]}%`);
				setText(mix.querySelector(`[data-ch-mix-n="${t}"]`), m ? compact(m[t]) : DASH);
			}
		const list = $<HTMLElement>('[data-ch-ns]');
		if (list && stats) {
			const html = namespaceRowsHtml(stats.namespaces, filters.ns);
			// Keep any open service list open across a refresh.
			const open = [...list.querySelectorAll('.chx-ns details[open]')].map(
				(d) => d.closest<HTMLElement>('.chx-ns')?.dataset['ns'],
			);
			list.innerHTML = html;
			for (const name of open)
				list
					.querySelector(`.chx-ns[data-ns="${CSS.escape(name ?? '')}"] details`)
					?.setAttribute('open', '');
		}
		setText(
			$('[data-ch-ns-count]'),
			stats && !failed ? `${stats.namespaces.length} namespaces, ${stats.services} services` : '',
		);
		setState('stats');
		setState('groups');
	};

	const paintGroups = () => {
		const list = $<HTMLElement>('[data-ch-groups]');
		if (list && groups) list.innerHTML = errorGroupsHtml(groups, deps.now(), minutesOf(filters.range));
		setText(
			$('[data-ch-groups-count]'),
			groups && !errors.groups ? `${groups.length} ${groups.length === 1 ? 'signature' : 'signatures'}` : '',
		);
		setState('groups');
	};

	const paintFeed = () => {
		const list = $<HTMLElement>('[data-ch-feed]');
		if (list && feed) {
			list.innerHTML = logRowsHtml(feed);
			// Lines that arrived since the last paint are marked once, so a tail
			// shows what is new without moving what was already read.
			if (seen && live)
				list.querySelectorAll<HTMLElement>('.chx-log').forEach((li) => {
					if (!seen!.has(li.dataset['key'] ?? '')) li.setAttribute('data-new', '');
				});
			seen = new Set(feed.map(logKey));
		}
		setText(
			$('[data-ch-feed-count]'),
			feed
				? feed.length >= FEED_LIMIT
					? `Newest ${FEED_LIMIT}`
					: `${feed.length} ${feed.length === 1 ? 'line' : 'lines'}`
				: '',
		);
		setState('feed');
	};

	const paintAlerts = () => {
		const list = $<HTMLElement>('[data-ch-alerts]');
		if (list && alerts) list.innerHTML = alertsHtml(alerts, deps.now());
		setText(
			$('[data-ch-alerts-count]'),
			alerts && !errors.alerts ? `${alerts.length} firing` : '',
		);
		setState('alerts');
	};

	const paintVolume = () => {
		const frame = $<HTMLElement>('[data-ch-vol]');
		const minutes = minutesOf(filters.range);
		if (frame && volume) {
			const { svg, max, clipped } = volumeSvg(volume);
			const note = frame.querySelector<HTMLElement>('[data-ch-vol-note]');
			if (note) {
				note.hidden = !clipped;
				setText(note, clipped ? `Bursts above ${compact(max)} are cut at the top; hover one for its count.` : '');
			}
			const plot = frame.querySelector<HTMLElement>('[data-ch-vol-plot]');
			// Bars grow in once per view; a background refresh only swaps values.
			const key = `${filters.range}|${filters.ns}`;
			if (plot) {
				plot.innerHTML = svg;
				plot.toggleAttribute('data-enter', key !== volumeFor);
				volumeFor = key;
			}
			const y = frame.querySelector('[data-ch-vol-y]');
			if (y)
				y.innerHTML = [1, 0.5, 0]
					.map((f) => `<span style="--at:${f}">${compact(Math.round(max * f))}</span>`)
					.join('');
			const x = frame.querySelector('[data-ch-vol-x]');
			if (x)
				x.innerHTML = axisTimes(volume)
					.map((t) => `<span style="left:${t.left.toFixed(2)}%">${timeTick(t.at, minutes)}</span>`)
					.join('');
			const table = frame.querySelector('[data-ch-vol-table]');
			if (table) table.innerHTML = volumeTableHtml(volume, minutes);
		}
		setText($('[data-ch-vol-meta]'), bucketLabel(bucketFor(minutes)));
		setState('volume');
	};

	const hover = (e: PointerEvent) => {
		const plot = (e.target as Element).closest<HTMLElement>('[data-ch-vol-plot]');
		const tip = $<HTMLElement>('[data-ch-vol-tip]');
		const cross = $<HTMLElement>('[data-ch-vol-cross]');
		if (!tip || !cross) return;
		if (!plot || !volume?.length) {
			tip.hidden = true;
			cross.hidden = true;
			return;
		}
		const r = plot.getBoundingClientRect();
		const f = Math.min(Math.max((e.clientX - r.left) / r.width, 0), 0.9999);
		const i = Math.floor(f * volume.length);
		const b = volume[i];
		const left = ((i + 0.5) / volume.length) * 100;
		cross.style.left = `${left}%`;
		cross.style.width = `${100 / volume.length}%`;
		cross.hidden = false;
		const step = bucketFor(minutesOf(filters.range)) * 1000;
		const span = `${timeTick(b.at, 0)}–${timeTick(b.at + step, 0)}`;
		tip.innerHTML = `<strong>${span}</strong>${(['error', 'warn', 'info', 'other'] as const)
			.map((t) => `<span data-tone="${t}"><i></i>${TONE_LABEL[t]}<b>${fmt(b[t])}</b></span>`)
			.join('')}<span class="chx-vol__tip-total">Total<b>${fmt(b.total)}</b></span>`;
		tip.style.left = `${left}%`;
		tip.dataset['side'] = left > 70 ? 'left' : 'right';
		tip.hidden = false;
	};

	const leave = () => {
		if (hovering) {
			hovering = false;
			paintControls();
		}
		const tip = $<HTMLElement>('[data-ch-vol-tip]');
		const cross = $<HTMLElement>('[data-ch-vol-cross]');
		if (tip) tip.hidden = true;
		if (cross) cross.hidden = true;
	};

	const run = async <T>(
		part: Part,
		work: (token: string, signal: AbortSignal) => Promise<T>,
		done: (v: T) => void,
	) => {
		inflight[part]?.abort();
		const ctl = new AbortController();
		inflight[part] = ctl;
		busy[part] = true;
		errors[part] = null;
		setState(part);
		paintControls();
		try {
			const token = await deps.token();
			if (!token) throw new Error('Could not read your session');
			const v = await work(token, ctl.signal);
			if (ctl.signal.aborted || disposed) return;
			done(v);
			updated = deps.now();
		} catch (e) {
			if (ctl.signal.aborted || disposed) return;
			if (e instanceof ForbiddenError) return setView('forbidden');
			errors[part] = e instanceof Error ? e.message : 'Query failed';
		} finally {
			if (inflight[part] === ctl) {
				busy[part] = false;
				delete inflight[part];
			}
			if (!disposed) {
				if (part === 'stats') paintStats();
				else if (part === 'groups') paintGroups();
				else if (part === 'volume') paintVolume();
				else if (part === 'alerts') paintAlerts();
				else paintFeed();
				paintControls();
			}
		}
	};

	const loadStats = () => {
		const m = minutesOf(filters.range);
		const hideHeartbeat = !filters.hb;
		return run<{ cur: LogStat[]; prev: LogStat[] | null }>(
			'stats',
			async (t, s) => {
				// The window before only adds context; losing it keeps the page.
				const [cur, prev] = await Promise.all([
					deps.stats(t, m, { hideHeartbeat }, s),
					comparable(m)
						? deps.stats(t, m, { offset: m, hideHeartbeat }, s).catch(() => null)
						: Promise.resolve(null),
				]);
				return { cur, prev };
			},
			({ cur, prev }) => {
				stats = shapeStats(cur);
				statsPrev = prev ? shapeStats(prev) : null;
			},
		);
	};
	const loadGroups = () =>
		run<ErrorGroup[]>(
			'groups',
			(t, s) => deps.groups(t, minutesOf(filters.range), filters.ns, s),
			(rows) => (groups = rows),
		);
	const loadAlerts = () =>
		run<FiringAlert[]>(
			'alerts',
			(t, s) => deps.alerts(t, minutesOf(filters.range), s),
			(rows) => (alerts = rows),
		);

	const loadFeed = () =>
		run<LogLine[]>(
			'feed',
			(t, s) =>
				deps.feed(
					t,
					{
						minutes: minutesOf(filters.range),
						namespace: filters.ns || undefined,
						service: filters.svc || undefined,
						podName: filters.pod || undefined,
						fromTs: filters.from || undefined,
						toTs: filters.to || undefined,
						hideHeartbeat: !filters.hb,
						level: filters.level || undefined,
						search: filters.q || undefined,
						limit: FEED_LIMIT,
					},
					s,
				),
			(rows) => (feed = rows),
		);

	const loadVolume = () => {
		const minutes = minutesOf(filters.range);
		return run<LogVolumeBucket[]>(
			'volume',
			(t, s) => deps.volume(t, minutes, bucketFor(minutes), filters.ns, !filters.hb, s),
			(rows) => (volume = shapeVolume(rows, minutes, bucketFor(minutes), deps.now())),
		);
	};

	const loadAll = () => {
		if (!uid) return;
		void loadVolume();
		void loadAlerts();
		void loadStats();
		void loadGroups();
		if (!paused()) void loadFeed();
	};

	const commit = (next: Partial<Filters>, reload: Part[]) => {
		if (next.range && next.range !== filters.range) {
			stats = null;
			statsPrev = null;
		}
		filters = { ...filters, ...next };
		history.replaceState(history.state, '', `${location.pathname}${writeFilters(filters)}${location.hash}`);
		paintControls();
		paintStats();
		if (!uid) return;
		if (reload.includes('stats')) void loadStats();
		if (reload.includes('groups')) void loadGroups();
		if (reload.includes('feed')) void loadFeed();
		if (reload.includes('volume')) void loadVolume();
		if (reload.includes('alerts')) void loadAlerts();
	};

	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		const range = t.closest<HTMLElement>('[data-ch-range]');
		if (range) {
			const id = range.dataset['chRange'] as RangeId;
			if (id !== filters.range) {
				volume = null;
				commit({ range: id, from: 0, to: 0 }, ['stats', 'groups', 'feed', 'volume', 'alerts']);
			}
			return;
		}
		const level = t.closest<HTMLElement>('[data-ch-level]');
		if (level) {
			const id = (level.dataset['chLevel'] ?? '') as LevelId;
			if (id !== filters.level) commit({ level: id }, ['feed']);
			return;
		}
		const pick = t.closest<HTMLElement>('[data-pick-ns]');
		if (pick) {
			const ns = pick.dataset['pickNs'] ?? '';
			commit({ ns: ns === filters.ns ? '' : ns, svc: '', pod: '' }, ['groups', 'feed', 'volume']);
			return;
		}
		const filter = t.closest<HTMLElement>('[data-ch-filter]');
		if (filter) {
			const kind = filter.dataset['chFilter'];
			const ns = filter.dataset['ns'] ?? '';
			const value = filter.dataset['value'] ?? '';
			const moved = ns !== filters.ns;
			const next: Partial<Filters> =
				kind === 'svc'
					? { ns, svc: value, pod: '' }
					: kind === 'pod'
						? { ns, pod: value }
						: { ns: value, svc: moved ? '' : filters.svc, pod: moved ? '' : filters.pod };
			commit(next, moved ? ['groups', 'feed', 'volume'] : ['feed']);
			$('[data-ch-part="feed"]')?.scrollIntoView?.({ block: 'start' });
			return;
		}
		const plot = t.closest<HTMLElement>('[data-ch-vol-plot]');
		if (plot && volume?.length) {
			const r = plot.getBoundingClientRect();
			const f = Math.min(Math.max((e.clientX - r.left) / (r.width || 1), 0), 0.9999);
			const b = volume[Math.floor(f * volume.length)];
			const step = bucketFor(minutesOf(filters.range));
			commit({ from: Math.floor(b.at / 1000), to: Math.floor(b.at / 1000) + step }, ['feed']);
			$('[data-ch-part="feed"]')?.scrollIntoView?.({ block: 'start' });
			return;
		}
		const pickView = t.closest<HTMLElement>('[data-ch-saved]');
		if (pickView) {
			const v = views.find((x) => x.id === pickView.dataset['chSaved']);
			if (!v) return;
			const next = readFilters(v.query);
			if (next.range !== filters.range || next.hb !== filters.hb || next.ns !== filters.ns) volume = null;
			commit(next, []);
			loadAll();
			return;
		}
		const dropBtn = t.closest<HTMLElement>('[data-ch-saved-drop]');
		if (dropBtn) {
			views = dropView(views, dropBtn.dataset['chSavedDrop'] ?? '');
			storeViews(views, deps.storage);
			paintControls();
			return;
		}
		if (t.closest('[data-ch-hb]')) {
			volume = null;
			commit({ hb: !filters.hb }, ['stats', 'feed', 'volume']);
			return;
		}
		const unset = t.closest<HTMLElement>('[data-ch-unset]');
		if (unset) {
			const k = unset.dataset['chUnset'] as ChipKey;
			const next: Partial<Filters> =
				k === 'ns' ? { ns: '', svc: '', pod: '' } : k === 'time' ? { from: 0, to: 0 } : { [k]: '' };
			commit(next, k === 'ns' ? ['groups', 'feed', 'volume'] : ['feed']);
			return;
		}
		const copy = t.closest<HTMLButtonElement>('[data-ch-copy]');
		if (copy) {
			const src = copy.closest('li')?.querySelector('pre');
			void copyText(copy, src?.textContent ?? '');
			return;
		}
		if (t.closest('[data-ch-live]')) {
			live = !live;
			seen = feed ? new Set(feed.map(logKey)) : null;
			paintControls();
			if (live) void loadFeed();
			return;
		}
		const trace = t.closest<HTMLElement>('[data-ch-trace]');
		if (trace) {
			commit(
				{ ns: trace.dataset['ns'] ?? '', level: 'error', q: trace.dataset['q'] ?? '' },
				['groups', 'feed', 'volume'],
			);
			$('[data-ch-part="feed"]')?.scrollIntoView?.({ block: 'start' });
			return;
		}
		if (t.closest('[data-ch-clear]')) {
			const wasScoped = !!filters.ns;
			commit(
				{ ns: '', svc: '', pod: '', level: '', q: '', from: 0, to: 0 },
				wasScoped ? ['groups', 'feed', 'volume'] : ['feed'],
			);
			return;
		}
		if (t.closest('[data-ch-refresh]')) loadAll();
	};

	const isNarrowed = () =>
		!!(filters.ns || filters.svc || filters.pod || filters.level || filters.q || filters.from);

	const copyText = async (btn: HTMLButtonElement, value: string) => {
		const label = btn.textContent ?? '';
		try {
			await navigator.clipboard.writeText(value);
			btn.textContent = 'Copied';
		} catch {
			btn.textContent = 'Copy failed';
		}
		window.setTimeout(() => {
			if (btn.isConnected) btn.textContent = label;
		}, 1500);
	};

	// A tail holds still while someone is reading: pointer over the feed, a
	// line opened, or focus inside it.
	let hovering = false;
	const paused = () => {
		const list = $<HTMLElement>('[data-ch-feed]');
		return (
			hovering ||
			!!list?.querySelector('details[open]') ||
			!!(list && list.contains(document.activeElement))
		);
	};
	const onOver = (e: PointerEvent) => {
		const over = !!(e.target as Element).closest?.('[data-ch-feed]');
		if (over !== hovering) {
			hovering = over;
			paintControls();
		}
	};

	const onKey = (e: KeyboardEvent) => {
		if (root.dataset['chView'] !== 'ready' || e.metaKey || e.ctrlKey || e.altKey) return;
		const el = document.activeElement as HTMLElement | null;
		const typing = !!el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable);
		if (e.key === 'Escape') {
			if (typing) {
				el!.blur();
				return;
			}
			if (isNarrowed()) {
				$<HTMLElement>('[data-ch-clear]')?.click();
				e.preventDefault();
			}
			return;
		}
		if (typing) return;
		if (e.key === '/') {
			e.preventDefault();
			$<HTMLInputElement>('[data-ch-q]')?.focus();
			return;
		}
		if (e.key === 'j' || e.key === 'k') {
			const rows = [...root.querySelectorAll<HTMLElement>('.chx-log > details > summary')];
			if (!rows.length) return;
			const at = rows.findIndex((r) => r === el);
			const next = at < 0 ? 0 : Math.min(Math.max(at + (e.key === 'j' ? 1 : -1), 0), rows.length - 1);
			rows[next].focus();
			rows[next].scrollIntoView?.({ block: 'nearest' });
			e.preventDefault();
		}
	};

	let qTimer: number | undefined;
	const onInput = (e: Event) => {
		const input = (e.target as Element).closest<HTMLInputElement>('[data-ch-q]');
		if (!input) return;
		window.clearTimeout(qTimer);
		qTimer = window.setTimeout(() => {
			const q = input.value.trim().slice(0, 100);
			if (q !== filters.q) commit({ q }, ['feed']);
		}, 350);
	};

	const onSubmit = (e: SubmitEvent) => {
		const save = (e.target as Element).closest<HTMLFormElement>('[data-ch-view-save]');
		if (save) {
			e.preventDefault();
			const input = save.querySelector<HTMLInputElement>('[data-ch-view-name]');
			const next = saveView(views, input?.value ?? '', filters);
			if (next.length !== views.length || next.some((v, i) => v !== views[i])) {
				views = next;
				storeViews(views, deps.storage);
			}
			if (input) input.value = '';
			save.closest('details')?.removeAttribute('open');
			paintControls();
			return;
		}
		if (!(e.target as Element).closest('[data-ch-search]')) return;
		e.preventDefault();
		window.clearTimeout(qTimer);
		const input = $<HTMLInputElement>('[data-ch-q]');
		const q = (input?.value ?? '').trim().slice(0, 100);
		commit({ q }, ['feed']);
	};

	root.addEventListener('click', onClick);
	root.addEventListener('input', onInput);
	root.addEventListener('submit', onSubmit);
	root.addEventListener('pointermove', hover);
	root.addEventListener('pointerleave', leave);
	root.addEventListener('pointerover', onOver);
	document.addEventListener('keydown', onKey);

	const applyAuth = () => {
		const { tone, id } = $auth.get();
		if (tone === 'loading') return;
		if (tone !== 'auth' || !id) {
			uid = null;
			setView('unauthenticated');
			paintControls();
			return;
		}
		if (uid === id) return;
		uid = id;
		if (root.dataset['chView'] !== 'forbidden') setView('ready');
		loadAll();
	};

	paintControls();
	setState('stats');
	setState('groups');
	setState('feed');
	setState('volume');
	setState('alerts');

	let off: (() => void) | null = null;
	void boot()
		.catch(() => {})
		.then(() => {
			if (!disposed) off = $auth.subscribe(applyAuth);
		});

	const timer = window.setInterval(() => {
		if (document.visibilityState === 'visible' && uid && root.dataset['chView'] === 'ready') loadAll();
	}, POLL_MS);

	const tailTimer = window.setInterval(() => {
		if (!live || !uid || busy.feed || document.visibilityState !== 'visible' || root.dataset['chView'] !== 'ready') return;
		if (paused()) return paintControls();
		void loadFeed();
	}, TAIL_MS);

	return () => {
		disposed = true;
		root.removeEventListener('click', onClick);
		root.removeEventListener('input', onInput);
		root.removeEventListener('submit', onSubmit);
		root.removeEventListener('pointermove', hover);
		root.removeEventListener('pointerleave', leave);
		root.removeEventListener('pointerover', onOver);
		document.removeEventListener('keydown', onKey);
		window.clearInterval(timer);
		window.clearInterval(tailTimer);
		window.clearTimeout(qTimer);
		for (const c of Object.values(inflight)) c?.abort();
		off?.();
	};
}
