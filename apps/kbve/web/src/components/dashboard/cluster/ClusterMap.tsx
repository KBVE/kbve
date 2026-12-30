import {
	Component,
	useCallback,
	useEffect,
	useMemo,
	useRef,
	useState,
	type ReactNode,
} from 'react';
import { Canvas } from '@react-three/fiber';
import type {
	ClusterAlert,
	ClusterApp,
	ClusterNamespace,
	ClusterNamespaceUsage,
	ClusterNode,
	ClusterOverview,
	ClusterPeer,
	ClusterPoint,
	ClusterWorkload,
	ClusterWorkloadUsage,
} from '@kbve/proto/platform-schema';
import ClusterScene, { type Mark, type View } from './ClusterScene';
import { layoutCluster, layoutWorkloads, type Disc } from './clusterLayout';
import {
	fetchAppHistory,
	fetchCanManage,
	fetchErrorShares,
	fetchNamespace,
	fetchOverview,
	fetchTotals,
	fetchWorkload,
	formatBytes,
	formatCores,
	formatRate,
	health,
	runAppAction,
	type AppAction,
	type ClusterHealth,
	type ErrorShare,
	type Health,
	type AppHistory,
} from './clusterService';
import {
	appMark,
	appStall,
	argoAppUrl,
	firingCount,
	grafanaUrl,
	logsUrl,
	workloadAlerts,
	worse,
	worstApp,
	type AppMark,
} from './clusterOverlay';
import {
	AUTO_SYNC_NOTE,
	formatAge,
	revisionLabel,
	shortRevision,
} from '../argoService';
import './clusterMap.css';

const POLL_MS = 15_000;
const SLOW_POLL_MS = 60_000;

const TABLE_QUERY = '(prefers-reduced-motion: reduce), (max-width: 720px)';

/** Safari can hand back a context that is already lost, whose precision query is null and breaks three's renderer. */
function webgl2Works(): boolean {
	try {
		const gl = document.createElement('canvas').getContext('webgl2');
		if (!gl || gl.isContextLost()) return false;
		const ok =
			gl.getShaderPrecisionFormat(gl.VERTEX_SHADER, gl.HIGH_FLOAT) !== null;
		gl.getExtension('WEBGL_lose_context')?.loseContext();
		return ok;
	} catch {
		return false;
	}
}

class MapBoundary extends Component<
	{ onFail: () => void; children: ReactNode },
	{ failed: boolean }
> {
	state = { failed: false };
	static getDerivedStateFromError() {
		return { failed: true };
	}
	componentDidCatch() {
		this.props.onFail();
	}
	render() {
		return this.state.failed ? null : this.props.children;
	}
}

/** The map is drawn only where WebGL works, motion is welcome and the screen is wide enough; the viewer can switch either way. */
function useTableMode(): {
	table: boolean;
	canMap: boolean;
	toggle: () => void;
	noMap: () => void;
} {
	const [auto, setAuto] = useState(false);
	const [chosen, setChosen] = useState<boolean | null>(null);
	const [canMap, setCanMap] = useState(true);
	useEffect(() => {
		if (!webgl2Works()) setCanMap(false);
		const mq = window.matchMedia(TABLE_QUERY);
		const on = () => setAuto(mq.matches);
		on();
		mq.addEventListener('change', on);
		return () => mq.removeEventListener('change', on);
	}, []);
	const table = !canMap || (chosen ?? auto);
	return {
		table,
		canMap,
		toggle: () => setChosen(!table),
		noMap: () => setCanMap(false),
	};
}

type Sel =
	| { kind: 'cluster' }
	| { kind: 'node'; id: string }
	| { kind: 'peer'; id: string }
	| { kind: 'namespace'; id: string }
	| { kind: 'workload'; ns: string; wkind: string; id: string };

interface Palette {
	node: string;
	namespace: string;
	workload: string;
	peer: string;
	link: string;
	health: Record<Health, string>;
	sync: Record<AppMark, string>;
	info: string;
}

function readPalette(el: Element): Palette {
	const css = getComputedStyle(el);
	const v = (name: string, fallback: string) =>
		css.getPropertyValue(name).trim() || fallback;
	return {
		node: v('--dash-cat-cyan', '#22d3ee'),
		namespace: v('--dash-cat-violet', '#a78bfa'),
		workload: v('--dash-cat-emerald', '#34d399'),
		peer: v('--dash-cat-blue', '#60a5fa'),
		link: v('--dash-cat-gray', '#9ca3af'),
		health: {
			ok: v('--kbve-status-healthy', '#34d399'),
			warn: v('--kbve-status-warning', '#facc15'),
			bad: v('--kbve-status-critical', '#f87171'),
			idle: v('--dash-cat-gray', '#9ca3af'),
		},
		sync: {
			degraded: v('--kbve-status-critical', '#f87171'),
			outofsync: v('--kbve-status-warning', '#facc15'),
			progressing: v('--dash-cat-blue', '#60a5fa'),
			synced: v('--kbve-status-healthy', '#34d399'),
		},
		info: v('--kbve-status-info', '#60a5fa'),
	};
}

function severityColor(p: Palette, sev: string): string {
	const s = sev.toLowerCase();
	if (s === 'critical' || s === 'error') return p.health.bad;
	if (s === 'warning') return p.health.warn;
	return p.info;
}

/** The worst severity among firing alerts; empty when none fire. */
const topSeverity = (alerts: readonly ClusterAlert[]) =>
	alerts.reduce((w, a) => worse(w, a.severity), alerts[0]?.severity ?? '');

/** A link's pulse period: busier is quicker, and nothing moves on an idle one. */
function period(load: number): number | undefined {
	if (load <= 0.001) return undefined;
	return Math.min(6, Math.max(0.5, 1.2 / Math.sqrt(load)));
}

function peerHealth(p: ClusterPeer, now: number): Health {
	if (p.latest_handshake == null) return 'idle';
	const age = now - p.latest_handshake;
	if (age < 180) return 'ok';
	if (age < 900) return 'warn';
	return 'bad';
}

function ago(secs: number): string {
	if (secs < 60) return `${Math.max(0, Math.round(secs))}s ago`;
	if (secs < 3600) return `${Math.round(secs / 60)}m ago`;
	if (secs < 86400) return `${Math.round(secs / 3600)}h ago`;
	return `${Math.round(secs / 86400)}d ago`;
}

function Bar({ used, of, label }: { used: number; of: number; label: string }) {
	const pct = of > 0 ? Math.min(100, (used / of) * 100) : 0;
	return (
		<div
			className="cmap-bar"
			role="meter"
			aria-label={label}
			aria-valuenow={Math.round(pct)}
			aria-valuemin={0}
			aria-valuemax={100}>
			<span
				className="cmap-bar__fill"
				style={{ width: `${pct}%` }}
				data-high={pct > 85 || undefined}
			/>
		</div>
	);
}

function Spark({
	points,
	format,
	label,
}: {
	points: ClusterPoint[];
	format: (v: number) => string;
	label: string;
}) {
	if (points.length < 2)
		return <p className="cmap-muted">No {label.toLowerCase()} history yet.</p>;
	const t0 = points[0].t;
	const t1 = points[points.length - 1].t;
	const max = Math.max(...points.map((p) => p.v), 1e-9);
	const d = points
		.map(
			(p, i) =>
				`${i ? 'L' : 'M'}${(((p.t - t0) / Math.max(1, t1 - t0)) * 100).toFixed(2)},${(30 - (p.v / max) * 28).toFixed(2)}`,
		)
		.join('');
	const last = points[points.length - 1].v;
	return (
		<figure className="cmap-spark">
			<figcaption>
				<span>{label}</span>
				<b>{format(last)}</b>
				<small>peak {format(max)}</small>
			</figcaption>
			<svg viewBox="0 0 100 30" preserveAspectRatio="none" aria-hidden="true">
				<path d={`${d}L100,30L0,30Z`} className="cmap-spark__area" />
				<path d={d} className="cmap-spark__line" />
			</svg>
		</figure>
	);
}

function Stat({
	label,
	value,
	sub,
}: {
	label: string;
	value: string;
	sub?: string;
}) {
	return (
		<div className="cmap-stat">
			<span className="cmap-stat__label">{label}</span>
			<span className="cmap-stat__value">{value}</span>
			{sub && <span className="cmap-stat__sub">{sub}</span>}
		</div>
	);
}

function UsageTable<
	T extends {
		name: string;
		memory_bytes: number;
		cpu_cores: number;
		pods: number;
		ready_pods: number;
		restarts: number;
	},
>({
	rows,
	onPick,
	kindOf,
}: {
	rows: T[];
	onPick: (r: T) => void;
	kindOf?: (r: T) => string;
}) {
	return (
		<table className="cmap-table">
			<thead>
				<tr>
					<th scope="col">Name</th>
					<th scope="col">Memory</th>
					<th scope="col">CPU</th>
					<th scope="col">Pods</th>
				</tr>
			</thead>
			<tbody>
				{rows.map((r) => (
					<tr key={`${kindOf?.(r) ?? ''}/${r.name}`} data-health={health(r)}>
						<th scope="row">
							<button type="button" onClick={() => onPick(r)}>
								<span className="cmap-dot" aria-hidden="true" />
								{r.name}
								{kindOf && <small>{kindOf(r)}</small>}
							</button>
						</th>
						<td>{formatBytes(r.memory_bytes)}</td>
						<td>{formatCores(r.cpu_cores)}</td>
						<td>
							{r.ready_pods}/{r.pods}
							{r.restarts > 0 && (
								<small title="Restarts in the last hour"> ↻{r.restarts}</small>
							)}
						</td>
					</tr>
				))}
			</tbody>
		</table>
	);
}

function message(e: unknown): string {
	return e instanceof Error ? e.message : String(e);
}

export default function ClusterMap() {
	const root = useRef<HTMLDivElement>(null);
	const stage = useRef<HTMLDivElement>(null);
	const [aspect, setAspect] = useState(1);
	const [overview, setOverview] = useState<ClusterOverview | null>(null);
	const [error, setError] = useState<string | null>(null);
	const [sel, setSel] = useState<Sel>({ kind: 'cluster' });
	const [namespaces, setNamespaces] = useState<
		Record<string, ClusterNamespace>
	>({});
	const [nsError, setNsError] = useState<Record<string, string>>({});
	const [workload, setWorkload] = useState<ClusterWorkload | null>(null);
	const [workloadError, setWorkloadError] = useState<string | null>(null);
	const [hovered, setHovered] = useState<Mark | null>(null);
	const [palette, setPalette] = useState<Palette | null>(null);
	const { table, canMap, toggle: toggleTable, noMap } = useTableMode();
	const [errors, setErrors] = useState<Map<string, ErrorShare> | null>(null);
	const [errorsError, setErrorsError] = useState<string | null>(null);
	const [totals, setTotals] = useState<ClusterHealth | null>(null);
	const [manage, setManage] = useState(false);

	const focusNs =
		sel.kind === 'namespace' ? sel.id : sel.kind === 'workload' ? sel.ns : null;

	useEffect(() => {
		if (!root.current) return;
		const el = root.current;
		setPalette(readPalette(el));
		const mo = new MutationObserver(() => setPalette(readPalette(el)));
		mo.observe(document.documentElement, {
			attributes: true,
			attributeFilter: ['data-theme'],
		});
		return () => mo.disconnect();
	}, []);

	useEffect(() => {
		const el = stage.current;
		if (!el) return;
		const ro = new ResizeObserver(([e]) => {
			const { width, height } = e.contentRect;
			if (width > 0 && height > 0)
				setAspect(Math.round((width / height) * 20) / 20);
		});
		ro.observe(el);
		return () => ro.disconnect();
	}, []);

	/** `fn` is told whether its effect is still current, so a late answer for a past selection is dropped. */
	const poll = useCallback(
		(fn: (live: () => boolean) => Promise<void>, every = POLL_MS) => {
			let stop = false;
			const live = () => !stop;
			const tick = async () => {
				if (stop) return;
				if (!document.hidden) await fn(live).catch(() => undefined);
				if (!stop) timer = setTimeout(tick, every);
			};
			let timer = setTimeout(tick, 0);
			return () => {
				stop = true;
				clearTimeout(timer);
			};
		},
		[],
	);

	useEffect(
		() =>
			poll(async () => {
				try {
					setOverview(await fetchOverview());
					setError(null);
				} catch (e) {
					setError(message(e));
				}
			}),
		[poll],
	);

	useEffect(
		() =>
			poll(async () => {
				try {
					setErrors(await fetchErrorShares());
					setErrorsError(null);
				} catch (e) {
					setErrorsError(message(e));
				}
			}, SLOW_POLL_MS),
		[poll],
	);

	useEffect(
		() =>
			poll(async () => {
				setTotals(await fetchTotals().catch(() => null));
			}, SLOW_POLL_MS),
		[poll],
	);

	useEffect(() => {
		fetchCanManage()
			.then(setManage)
			.catch(() => setManage(false));
	}, []);

	useEffect(() => {
		if (!focusNs) return;
		return poll(async (live) => {
			try {
				const n = await fetchNamespace(focusNs);
				if (!live()) return;
				setNamespaces((m) => ({ ...m, [focusNs]: n }));
				setNsError((m) => {
					if (!(focusNs in m)) return m;
					const rest = { ...m };
					delete rest[focusNs];
					return rest;
				});
			} catch (e) {
				if (live()) setNsError((m) => ({ ...m, [focusNs]: message(e) }));
			}
		});
	}, [focusNs, poll]);

	const wkey =
		sel.kind === 'workload' ? `${sel.ns}/${sel.wkind}/${sel.id}` : null;
	useEffect(() => {
		if (sel.kind !== 'workload') {
			setWorkload(null);
			return;
		}
		const { ns, wkind, id } = sel;
		setWorkload(null);
		setWorkloadError(null);
		return poll(async (live) => {
			try {
				const w = await fetchWorkload(ns, wkind, id);
				if (!live()) return;
				setWorkload(w);
				setWorkloadError(null);
			} catch (e) {
				if (live()) setWorkloadError(message(e));
			}
		});
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [wkey, poll]);

	useEffect(() => {
		const onKey = (e: KeyboardEvent) => {
			if (e.key !== 'Escape') return;
			setSel((s) =>
				s.kind === 'workload'
					? { kind: 'namespace', id: s.ns }
					: { kind: 'cluster' },
			);
		};
		window.addEventListener('keydown', onKey);
		return () => window.removeEventListener('keydown', onKey);
	}, []);

	const nodes = overview?.nodes ?? [];
	const peers = overview?.peers ?? [];
	const nsList = overview?.namespaces ?? [];
	const layout = useMemo(
		() => layoutCluster(nodes, nsList, peers, aspect),
		[nodes, nsList, peers, aspect],
	);
	const nsByName = useMemo(
		() => new Map(nsList.map((n) => [n.name, n])),
		[nsList],
	);
	const nsDisc = focusNs
		? layout.namespaces.find((d) => d.id === focusNs)
		: undefined;
	const focused = focusNs ? namespaces[focusNs] : undefined;
	const wLayout = useMemo(
		() =>
			nsDisc && focused
				? layoutWorkloads(nsDisc.x, nsDisc.y, focused.workloads ?? [])
				: null,
		[nsDisc, focused],
	);

	const now = overview?.generated_at ?? Math.floor(Date.now() / 1000);

	const { marks, links } = useMemo(() => {
		const marks: Mark[] = [];
		const links: {
			from: Disc;
			to: Disc;
			color: string;
			pulse?: number;
			dim?: boolean;
		}[] = [];
		if (!palette) return { marks, links };
		const hub = layout.nodes[0];
		layout.nodes.forEach((d, i) => {
			const n = nodes[i];
			marks.push({
				...d,
				kind: 'node',
				label: n.name,
				sub: n.os_image,
				color: palette.node,
				rim: palette.health.ok,
				arc: n.memory_bytes ? n.memory_used_bytes / n.memory_bytes : 0,
				showLabel: true,
				dim: !!focusNs,
			});
		});
		const heaviest = new Set(layout.namespaces.slice(0, 14).map((d) => d.id));
		layout.namespaces.forEach((d) => {
			const n = nsByName.get(d.id);
			if (!n) return;
			const isFocus = d.id === focusNs;
			const dim = !!focusNs && !isFocus;
			const app = worstApp(n.apps);
			const alerts = n.alerts ?? [];
			const share = errors?.get(n.name)?.share ?? 0;
			marks.push({
				...d,
				r: isFocus && wLayout ? wLayout.radius : d.r,
				kind: 'namespace',
				label: n.name,
				sub: isFocus ? undefined : formatBytes(n.memory_bytes),
				color: palette.namespace,
				rim: palette.health[health(n)],
				showLabel:
					!focusNs &&
					(heaviest.has(d.id) ||
						d.r >= 16 ||
						alerts.length > 0 ||
						app === 'degraded' ||
						app === 'outofsync'),
				dim: dim || (isFocus && !!wLayout),
				tick: app ? palette.sync[app] : undefined,
				badge:
					app === 'degraded' || app === 'outofsync'
						? palette.sync[app]
						: undefined,
				stalled: (n.apps ?? []).some((a) => appStall(a) != null),
				flare: alerts.length
					? severityColor(palette, topSeverity(alerts))
					: undefined,
				errors: share > 0 ? { share, color: palette.health.bad } : undefined,
			});
			if (hub)
				links.push({
					from: hub,
					to: d,
					color: palette.link,
					pulse: period(n.cpu_cores),
					dim: !!focusNs,
				});
		});
		layout.peers.forEach((d, i) => {
			const p = peers[i];
			marks.push({
				...d,
				kind: 'peer',
				label: p.name,
				sub: p.allowed_ips,
				color: palette.peer,
				rim: palette.health[peerHealth(p, now)],
				showLabel: !focusNs,
				dim: !!focusNs,
			});
			if (hub)
				links.push({
					from: hub,
					to: d,
					color: palette.peer,
					pulse: period((p.rx_rate + p.tx_rate) / 50_000),
					dim: !!focusNs,
				});
		});
		if (wLayout && focused) {
			const byId = new Map(
				(focused.workloads ?? []).map((w) => [`${w.kind}/${w.name}`, w]),
			);
			const few = wLayout.discs.length <= 14;
			const nsAlerts = focusNs ? (nsByName.get(focusNs)?.alerts ?? []) : [];
			wLayout.discs.forEach((d) => {
				const w = byId.get(d.id);
				if (!w) return;
				const alerts = workloadAlerts(nsAlerts, w);
				marks.push({
					flare: alerts.length
						? severityColor(palette, topSeverity(alerts))
						: undefined,
					...d,
					kind: 'workload',
					label: w.name,
					sub: formatBytes(w.memory_bytes),
					color: palette.workload,
					rim: palette.health[health(w)],
					pulse: period(w.cpu_cores),
					showLabel: few || d.r >= 12,
				});
			});
		}
		return { marks, links };
	}, [
		palette,
		layout,
		nodes,
		peers,
		nsByName,
		focusNs,
		wLayout,
		focused,
		now,
		errors,
	]);

	const view: View = useMemo(() => {
		if (nsDisc) {
			const r = (wLayout?.radius ?? nsDisc.r * 3) * 1.25 + 30;
			return { x: nsDisc.x, y: nsDisc.y, w: r, h: r };
		}
		return { x: 0, y: 0, w: layout.extent.x, h: layout.extent.y };
	}, [nsDisc, wLayout, layout.extent]);

	const pick = useCallback(
		(m: Mark) => {
			if (m.kind === 'namespace') setSel({ kind: 'namespace', id: m.id });
			else if (m.kind === 'node') setSel({ kind: 'node', id: m.id });
			else if (m.kind === 'peer') setSel({ kind: 'peer', id: m.id });
			else if (focusNs) {
				const [wkind, ...rest] = m.id.split('/');
				setSel({ kind: 'workload', ns: focusNs, wkind, id: rest.join('/') });
			}
		},
		[focusNs],
	);

	const selKey =
		sel.kind === 'cluster'
			? null
			: sel.kind === 'workload'
				? `workload:${sel.wkind}/${sel.id}`
				: `${sel.kind}:${sel.id}`;

	const usage = useMemo(() => {
		const t = { memory: 0, cpu: 0, pods: 0, ready: 0, restarts: 0 };
		for (const n of nsList) {
			t.memory += n.memory_bytes;
			t.cpu += n.cpu_cores;
			t.pods += n.pods;
			t.ready += n.ready_pods;
			t.restarts += n.restarts;
		}
		return t;
	}, [nsList]);

	return (
		<div className="cmap" ref={root} data-cluster-map>
			<TotalsStrip totals={totals} overview={overview} />
			<div className="cmap__stage" ref={stage}>
				{overview && palette && !table && (
					<MapBoundary onFail={noMap}>
						<Canvas
							orthographic
							camera={{ position: [0, 0, 100], zoom: 1, near: 0.1, far: 1000 }}
							flat
							gl={{ alpha: true, antialias: true }}
							dpr={[1, 2]}
							onPointerMissed={() =>
								setSel((s) =>
									s.kind === 'workload'
										? { kind: 'namespace', id: s.ns }
										: { kind: 'cluster' },
								)
							}>
							<ClusterScene
								marks={marks}
								links={links}
								guides={focusNs ? [] : [layout.ring]}
								view={view}
								selected={selKey}
								hovered={hovered ? `${hovered.kind}:${hovered.id}` : null}
								onHover={setHovered}
								onPick={pick}
							/>
						</Canvas>
					</MapBoundary>
				)}
				{overview && table && (
					<StageTable
						nsList={nsList}
						nodes={nodes}
						selectedNode={sel.kind === 'node' ? sel.id : null}
						onPickNode={(n) => setSel({ kind: 'node', id: n.name })}
						peers={peers}
						now={now}
						selectedPeer={sel.kind === 'peer' ? sel.id : null}
						onPickPeer={(p) => setSel({ kind: 'peer', id: p.name })}
						focusNs={focusNs}
						detail={focusNs ? namespaces[focusNs] : undefined}
						onPickNs={(n) => setSel({ kind: 'namespace', id: n.name })}
						onPickWorkload={(ns, w) =>
							setSel({ kind: 'workload', ns, wkind: w.kind, id: w.name })
						}
					/>
				)}
				{!overview && !error && (
					<p className="cmap__msg">Reading the cluster…</p>
				)}
				{!overview && error && (
					<p className="cmap__msg cmap__msg--err">
						Could not read the cluster: {error}
					</p>
				)}
				<div className="cmap__bar">
					<nav className="cmap__crumbs" aria-label="Map level">
						<button
							type="button"
							onClick={() => setSel({ kind: 'cluster' })}
							aria-current={sel.kind === 'cluster' || undefined}>
							Cluster
						</button>
						{focusNs && (
							<>
								<span aria-hidden="true">›</span>
								<button
									type="button"
									title={focusNs}
									onClick={() => setSel({ kind: 'namespace', id: focusNs })}
									aria-current={sel.kind === 'namespace' || undefined}>
									{focusNs}
								</button>
							</>
						)}
						{sel.kind === 'workload' && (
							<>
								<span aria-hidden="true">›</span>
								<span aria-current="true" title={sel.id}>
									{sel.id}
								</span>
							</>
						)}
					</nav>
					{canMap && (
						<button
							type="button"
							className="cmap__mode"
							aria-pressed={table}
							onClick={toggleTable}>
							{table ? 'Show map' : 'Show table'}
						</button>
					)}
				</div>
				<div className="cmap__foot">
					{overview && error && (
						<p className="cmap__stale">Last update failed: {error}</p>
					)}
					{!table && (
						<p className="cmap__hint">
							Click a namespace to open it · Esc goes back
						</p>
					)}
				</div>
			</div>

			<aside className="cmap__panel" aria-live="polite">
				{sel.kind === 'cluster' && overview && (
					<ClusterPanel
						nodes={nodes}
						peers={peers}
						totals={usage}
						nsList={nsList}
						now={now}
						alerts={overview.alerts ?? []}
						firing={firingCount(overview)}
						notices={[
							overview.apps_error &&
								`Argo CD could not be read: ${overview.apps_error}`,
							overview.alerts_error &&
								`Firing alerts could not be read: ${overview.alerts_error}`,
							errorsError && `Error rates could not be read: ${errorsError}`,
						]}
						onPick={(n) => setSel({ kind: 'namespace', id: n.name })}
					/>
				)}
				{sel.kind === 'node' && (
					<NodePanel node={nodes.find((n) => n.name === sel.id)} />
				)}
				{sel.kind === 'peer' && (
					<PeerPanel peer={peers.find((p) => p.name === sel.id)} now={now} />
				)}
				{sel.kind === 'namespace' && (
					<NamespacePanel
						usage={nsByName.get(sel.id)}
						detail={namespaces[sel.id]}
						error={nsError[sel.id]}
						errors={errors?.get(sel.id)}
						appsError={overview?.apps_error}
						alertsError={overview?.alerts_error}
						manage={manage}
						now={now}
						onPick={(w) =>
							setSel({
								kind: 'workload',
								ns: sel.id,
								wkind: w.kind,
								id: w.name,
							})
						}
					/>
				)}
				{sel.kind === 'workload' && (
					<WorkloadPanel
						ns={sel.ns}
						name={sel.id}
						kind={sel.wkind}
						detail={workload}
						error={workloadError}
						alerts={workloadAlerts(nsByName.get(sel.ns)?.alerts, {
							kind: sel.wkind,
							name: sel.id,
						})}
					/>
				)}
			</aside>
		</div>
	);
}

function ClusterPanel({
	nodes,
	peers,
	totals,
	nsList,
	now,
	alerts,
	firing,
	notices,
	onPick,
}: {
	nodes: ClusterNode[];
	peers: ClusterPeer[];
	totals: {
		memory: number;
		cpu: number;
		pods: number;
		ready: number;
		restarts: number;
	};
	nsList: ClusterNamespaceUsage[];
	now: number;
	alerts: ClusterAlert[];
	firing: number | null;
	notices: (string | false | null | undefined)[];
	onPick: (n: ClusterNamespaceUsage) => void;
}) {
	const top = [...nsList]
		.sort((a, b) => b.memory_bytes - a.memory_bytes)
		.slice(0, 10);
	return (
		<>
			<h2 className="cmap-h">Cluster</h2>
			{notices.filter(Boolean).map((n) => (
				<p key={n as string} className="cmap-error" role="status">
					{n}
				</p>
			))}
			<div className="cmap-stats">
				<Stat
					label="Memory in use"
					value={formatBytes(totals.memory)}
					sub="container working set"
				/>
				<Stat label="CPU" value={formatCores(totals.cpu)} sub="cores" />
				<Stat
					label="Pods ready"
					value={`${totals.ready}/${totals.pods}`}
					sub={
						totals.restarts
							? `${totals.restarts} restarts in 1h`
							: 'no restarts in 1h'
					}
				/>
				<Stat label="Namespaces" value={String(nsList.length)} />
				<Stat
					label="Firing alerts"
					value={num(firing)}
					sub={alerts.length ? `${alerts.length} cluster-wide` : undefined}
				/>
			</div>
			{alerts.length > 0 && (
				<>
					<h3 className="cmap-h3">Cluster-wide alerts</h3>
					<AlertList alerts={alerts} />
				</>
			)}
			{nodes.map((n) => (
				<NodePanel key={n.name} node={n} compact />
			))}
			<h3 className="cmap-h3">WireGuard</h3>
			{peers.length ? (
				<ul className="cmap-peers">
					{peers.map((p) => (
						<li key={p.name} data-health={peerHealth(p, now)}>
							<span className="cmap-dot" aria-hidden="true" />
							<b>{p.name}</b>
							<span>
								{p.latest_handshake ? ago(now - p.latest_handshake) : 'never'}
							</span>
						</li>
					))}
				</ul>
			) : (
				<p className="cmap-muted">
					Per-peer handshakes arrive with the WireGuard exporter; wg0 traffic is
					on the node above.
				</p>
			)}
			<h3 className="cmap-h3">Heaviest namespaces</h3>
			<UsageTable rows={top} onPick={onPick} />
		</>
	);
}

function NodePanel({
	node,
	compact,
}: {
	node?: ClusterNode;
	compact?: boolean;
}) {
	if (!node) return <p className="cmap-muted">That node is gone.</p>;
	return (
		<section className="cmap-node">
			{compact ? (
				<h3 className="cmap-h3">{node.name}</h3>
			) : (
				<h2 className="cmap-h">{node.name}</h2>
			)}
			<p className="cmap-muted">
				{node.os_image} · kernel {node.kernel_version} · kubelet{' '}
				{node.kubelet_version}
			</p>
			<dl className="cmap-meters">
				<dt>CPU</dt>
				<dd>
					{formatCores(node.cpu_used_cores)} of {formatCores(node.cpu_cores)}
					<Bar
						used={node.cpu_used_cores}
						of={node.cpu_cores}
						label="CPU used"
					/>
				</dd>
				<dt>Memory</dt>
				<dd>
					{formatBytes(node.memory_used_bytes)} of{' '}
					{formatBytes(node.memory_bytes)}
					<Bar
						used={node.memory_used_bytes}
						of={node.memory_bytes}
						label="Memory used"
					/>
				</dd>
				<dt>Disk /var</dt>
				<dd>
					{formatBytes(node.disk_used_bytes)} of {formatBytes(node.disk_bytes)}
					<Bar
						used={node.disk_used_bytes}
						of={node.disk_bytes}
						label="Disk used"
					/>
				</dd>
			</dl>
			<div className="cmap-stats cmap-stats--net">
				<Stat label="Network in" value={formatRate(node.net_rx_rate)} />
				<Stat label="Network out" value={formatRate(node.net_tx_rate)} />
				<Stat label="wg0 in" value={formatRate(node.wg_rx_rate)} />
				<Stat label="wg0 out" value={formatRate(node.wg_tx_rate)} />
			</div>
			{!compact && <Stat label="Pods running" value={String(node.pods)} />}
		</section>
	);
}

function PeerPanel({ peer, now }: { peer?: ClusterPeer; now: number }) {
	if (!peer) return <p className="cmap-muted">That peer is gone.</p>;
	return (
		<>
			<h2 className="cmap-h">{peer.name}</h2>
			<p className="cmap-muted">{peer.allowed_ips}</p>
			<div className="cmap-stats">
				<Stat
					label="Last handshake"
					value={
						peer.latest_handshake ? ago(now - peer.latest_handshake) : 'never'
					}
				/>
				<Stat label="In" value={formatRate(peer.rx_rate)} />
				<Stat label="Out" value={formatRate(peer.tx_rate)} />
			</div>
		</>
	);
}

function ReadError({ what, error }: { what: string; error: string }) {
	return (
		<p className="cmap-error" role="alert">
			Could not read {what}: {error}
		</p>
	);
}

function NamespacePanel({
	usage,
	detail,
	error,
	errors,
	appsError,
	alertsError,
	manage,
	now,
	onPick,
}: {
	usage?: ClusterNamespaceUsage;
	detail?: ClusterNamespace;
	error?: string;
	errors?: ErrorShare;
	appsError?: string;
	alertsError?: string;
	manage: boolean;
	now: number;
	onPick: (w: ClusterWorkloadUsage) => void;
}) {
	if (!usage)
		return <p className="cmap-muted">That namespace has no running pods.</p>;
	const apps = usage.apps ?? [];
	const alerts = usage.alerts ?? [];
	return (
		<>
			<h2 className="cmap-h">{usage.name}</h2>
			<div className="cmap-stats">
				<Stat
					label="Memory"
					value={formatBytes(usage.memory_bytes)}
					sub={
						usage.memory_limit_bytes
							? `limit ${formatBytes(usage.memory_limit_bytes)}`
							: undefined
					}
				/>
				<Stat label="CPU" value={formatCores(usage.cpu_cores)} sub="cores" />
				<Stat
					label="Pods ready"
					value={`${usage.ready_pods}/${usage.pods}`}
					sub={usage.restarts ? `${usage.restarts} restarts in 1h` : undefined}
				/>
			</div>
			<p className="cmap-links">
				<a href={logsUrl(usage.name)}>Logs</a>
				<a href={grafanaUrl(usage.name)} target="_blank" rel="noopener">
					Grafana
				</a>
				{apps.length === 1 && (
					<a href={argoAppUrl(apps[0].name)} target="_blank" rel="noopener">
						Argo
					</a>
				)}
			</p>
			{errors && errors.lines > 0 && (
				<p className="cmap-muted" data-errors={errors.errors > 0 || undefined}>
					{errors.errors
						? `${errors.errors.toLocaleString()} error lines of ${errors.lines.toLocaleString()} in 1h (${(errors.share * 100).toFixed(1)}%)`
						: `No error lines in ${errors.lines.toLocaleString()} in 1h`}
				</p>
			)}
			<h3 className="cmap-h3">
				Firing alerts{alerts.length ? ` (${alerts.length})` : ''}
			</h3>
			{alertsError ? (
				<ReadError what="the firing alerts" error={alertsError} />
			) : alerts.length ? (
				<AlertList alerts={alerts} />
			) : (
				<p className="cmap-muted">None firing.</p>
			)}
			<h3 className="cmap-h3">Argo CD</h3>
			{appsError ? (
				<ReadError what="Argo CD" error={appsError} />
			) : apps.length ? (
				<ul className="cmap-apps">
					{apps.map((a) => (
						<AppRow key={a.name} app={a} manage={manage} now={now} />
					))}
				</ul>
			) : (
				<p className="cmap-muted">No Argo CD app deploys here.</p>
			)}
			<h3 className="cmap-h3">Workloads</h3>
			{error && <ReadError what={`${usage.name}'s workloads`} error={error} />}
			{detail?.workloads?.length ? (
				<UsageTable
					rows={detail.workloads}
					onPick={onPick}
					kindOf={(w) => w.kind}
				/>
			) : detail ? (
				<p className="cmap-muted">No running workloads.</p>
			) : (
				!error && <p className="cmap-muted">Reading workloads…</p>
			)}
		</>
	);
}

function WorkloadPanel({
	ns,
	name,
	kind,
	detail,
	error,
	alerts,
}: {
	ns: string;
	name: string;
	kind: string;
	detail: ClusterWorkload | null;
	error: string | null;
	alerts: ClusterAlert[];
}) {
	const u = detail?.usage;
	const pods = detail?.pods ?? [];
	return (
		<>
			<h2 className="cmap-h">
				{name}
				<small>
					{kind} in {ns}
				</small>
			</h2>
			<p className="cmap-links">
				<a href={logsUrl(ns, pods.length === 1 ? pods[0].name : undefined)}>
					Logs
				</a>
				<a href={grafanaUrl(ns, { kind, name })} target="_blank" rel="noopener">
					Grafana
				</a>
			</p>
			{alerts.length > 0 && (
				<>
					<h3 className="cmap-h3">Firing alerts ({alerts.length})</h3>
					<AlertList alerts={alerts} />
				</>
			)}
			{error && <ReadError what={name} error={error} />}
			{!detail && !error && <p className="cmap-muted">Reading {name}…</p>}
			{u && (
				<>
					<div className="cmap-stats">
						<Stat
							label="Memory"
							value={formatBytes(u.memory_bytes)}
							sub={
								u.memory_request_bytes
									? `request ${formatBytes(u.memory_request_bytes)}`
									: 'no request'
							}
						/>
						<Stat
							label="CPU"
							value={formatCores(u.cpu_cores)}
							sub={
								u.cpu_request_cores
									? `request ${formatCores(u.cpu_request_cores)}`
									: 'no request'
							}
						/>
						<Stat
							label="Pods ready"
							value={`${u.ready_pods}/${u.pods}`}
							sub={u.restarts ? `${u.restarts} restarts in 1h` : undefined}
						/>
					</div>
					{u.memory_limit_bytes > 0 && (
						<dl className="cmap-meters">
							<dt>Memory of limit</dt>
							<dd>
								{formatBytes(u.memory_bytes)} of{' '}
								{formatBytes(u.memory_limit_bytes)}
								<Bar
									used={u.memory_bytes}
									of={u.memory_limit_bytes}
									label="Memory of limit"
								/>
							</dd>
						</dl>
					)}
					<Spark
						points={detail?.memory ?? []}
						format={formatBytes}
						label="Memory, 1h"
					/>
					<Spark
						points={detail?.cpu ?? []}
						format={formatCores}
						label="CPU, 1h"
					/>
					<Spark
						points={detail?.restarts ?? []}
						format={(v) => String(Math.round(v))}
						label="Restarts, 1h"
					/>
					<h3 className="cmap-h3">Pods</h3>
					<ul className="cmap-pods">
						{pods.map((p) => (
							<li
								key={p.name}
								data-health={
									p.ready ? 'ok' : p.phase === 'Running' ? 'warn' : 'bad'
								}>
								<span className="cmap-dot" aria-hidden="true" />
								<a className="cmap-pod" href={logsUrl(ns, p.name)} title="Logs">
									<code>{p.name}</code>
								</a>
								<span>{formatBytes(p.memory_bytes)}</span>
								<span>{formatCores(p.cpu_cores)}</span>
								{p.restarts > 0 && <small>↻{p.restarts}</small>}
							</li>
						))}
					</ul>
				</>
			)}
		</>
	);
}

function StageTable({
	nsList,
	nodes,
	selectedNode,
	onPickNode,
	peers,
	now,
	selectedPeer,
	onPickPeer,
	focusNs,
	detail,
	onPickNs,
	onPickWorkload,
}: {
	nsList: ClusterNamespaceUsage[];
	nodes: ClusterNode[];
	selectedNode: string | null;
	onPickNode: (n: ClusterNode) => void;
	peers: ClusterPeer[];
	now: number;
	selectedPeer: string | null;
	onPickPeer: (p: ClusterPeer) => void;
	focusNs: string | null;
	detail?: ClusterNamespace;
	onPickNs: (n: ClusterNamespaceUsage) => void;
	onPickWorkload: (ns: string, w: ClusterWorkloadUsage) => void;
}) {
	if (focusNs) {
		if (!detail) return <p className="cmap__msg">Reading {focusNs}…</p>;
		const rows = [...(detail.workloads ?? [])].sort(
			(a, b) => b.memory_bytes - a.memory_bytes,
		);
		return (
			<div className="cmap__table">
				<UsageTable
					rows={rows}
					onPick={(w) => onPickWorkload(focusNs, w)}
					kindOf={(w) => w.kind}
				/>
			</div>
		);
	}
	const rows = [...nsList].sort((a, b) => b.memory_bytes - a.memory_bytes);
	return (
		<div className="cmap__table">
			<UsageTable rows={rows} onPick={onPickNs} />
			{nodes.length > 0 && (
				<>
					<h3 className="cmap-h3">Nodes</h3>
					<table className="cmap-table">
						<thead>
							<tr>
								<th scope="col">Node</th>
								<th scope="col">CPU</th>
								<th scope="col">Memory</th>
								<th scope="col">Pods</th>
							</tr>
						</thead>
						<tbody>
							{nodes.map((n) => (
								<tr key={n.name}>
									<th scope="row">
										<button
											type="button"
											aria-pressed={selectedNode === n.name}
											onClick={() => onPickNode(n)}>
											{n.name}
										</button>
									</th>
									<td>{formatCores(n.cpu_used_cores)}</td>
									<td>{formatBytes(n.memory_used_bytes)}</td>
									<td>{n.pods}</td>
								</tr>
							))}
						</tbody>
					</table>
				</>
			)}
			{peers.length > 0 && (
				<>
					<h3 className="cmap-h3">WireGuard</h3>
					<table className="cmap-table">
						<thead>
							<tr>
								<th scope="col">Peer</th>
								<th scope="col">Handshake</th>
								<th scope="col">In</th>
								<th scope="col">Out</th>
							</tr>
						</thead>
						<tbody>
							{peers.map((p) => (
								<tr key={p.name} data-health={peerHealth(p, now)}>
									<th scope="row">
										<button
											type="button"
											aria-pressed={selectedPeer === p.name}
											onClick={() => onPickPeer(p)}>
											<span className="cmap-dot" aria-hidden="true" />
											{p.name}
										</button>
									</th>
									<td>
										{p.latest_handshake
											? ago(now - p.latest_handshake)
											: 'never'}
									</td>
									<td>{formatRate(p.rx_rate)}</td>
									<td>{formatRate(p.tx_rate)}</td>
								</tr>
							))}
						</tbody>
					</table>
				</>
			)}
		</div>
	);
}

function AlertList({ alerts }: { alerts: readonly ClusterAlert[] }) {
	return (
		<ul className="cmap-alerts">
			{alerts.map((a, i) => (
				<li
					key={`${a.name}/${a.workload}/${a.pod}/${i}`}
					data-severity={a.severity.toLowerCase() || undefined}>
					<span className="cmap-dot" aria-hidden="true" />
					<b>{a.name}</b>
					<span className="cmap-alerts__sev">{a.severity || 'unlabelled'}</span>
					{(a.workload || a.pod || a.namespace) && (
						<small>
							{a.workload
								? `${a.workload_kind} ${a.workload}`
								: a.pod || a.namespace}
						</small>
					)}
				</li>
			))}
		</ul>
	);
}

function appTone(a: ClusterApp): Health {
	const m = appMark(a);
	return m === 'degraded'
		? 'bad'
		: m === 'outofsync'
			? 'warn'
			: m === 'progressing'
				? 'idle'
				: 'ok';
}

export function AppRow({
	app,
	manage,
	now,
}: {
	app: ClusterApp;
	manage: boolean;
	now: number;
}) {
	const stall = appStall(app);
	const [busy, setBusy] = useState<string | null>(null);
	const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
	const [history, setHistory] = useState<AppHistory | null>(null);
	const [armed, setArmed] = useState<number | null>(null);
	const run = async (label: string, a: AppAction) => {
		setBusy(label);
		setNote(null);
		try {
			await runAppAction(app.name, a);
			setNote({ ok: true, text: `${label} requested` });
			if (a.kind === 'rollback') {
				setHistory(null);
				setArmed(null);
			}
		} catch (e) {
			setNote({ ok: false, text: message(e) });
		} finally {
			setBusy(null);
		}
	};
	const openHistory = async () => {
		if (history) {
			setHistory(null);
			setArmed(null);
			return;
		}
		setBusy('History');
		setNote(null);
		try {
			setHistory(await fetchAppHistory(app.name));
		} catch (e) {
			setNote({ ok: false, text: message(e) });
		} finally {
			setBusy(null);
		}
	};
	return (
		<li data-health={appTone(app)}>
			<div className="cmap-app__head">
				<span className="cmap-dot" aria-hidden="true" />
				<a href={argoAppUrl(app.name)} target="_blank" rel="noopener">
					{app.name}
				</a>
				<span className="cmap-app__state">
					{app.health} · {app.sync}
				</span>
			</div>
			<p className="cmap-app__meta">
				{app.revision && <code>{shortRevision(app.revision)}</code>}
				{app.synced_at > 0 && <span>synced {ago(now - app.synced_at)}</span>}
				{stall && (
					<span className="cmap-app__stall">
						{stall.reason} for {formatAge(stall.ageMs)}
					</span>
				)}
			</p>
			{manage && (
				<div className="cmap-app__actions">
					<button
						type="button"
						disabled={!!busy}
						onClick={() => run('Sync', { kind: 'sync' })}>
						{busy === 'Sync' ? 'Syncing…' : 'Sync'}
					</button>
					<button
						type="button"
						disabled={!!busy}
						onClick={() => run('Hard refresh', { kind: 'refresh' })}>
						{busy === 'Hard refresh' ? 'Refreshing…' : 'Hard refresh'}
					</button>
					<button
						type="button"
						disabled={!!busy && busy !== 'History'}
						aria-expanded={!!history}
						onClick={openHistory}>
						History
					</button>
				</div>
			)}
			{manage && history && (
				<ul className="cmap-app__history">
					{history.entries.length < 2 && (
						<li className="cmap-muted">
							No earlier deployment to roll back to.
						</li>
					)}
					{history.autoSync && history.entries.length > 1 && (
						<li className="cmap-muted">{AUTO_SYNC_NOTE}</li>
					)}
					{history.entries.slice(1).map((h) => (
						<li key={h.id}>
							<code>
								#{h.id} {revisionLabel(h)}
							</code>
							{!history.autoSync && (
								<button
									type="button"
									disabled={!!busy}
									data-armed={armed === h.id || undefined}
									onClick={() =>
										armed === h.id
											? run('Rollback', { kind: 'rollback', id: h.id })
											: setArmed(h.id)
									}>
									{armed === h.id ? `Confirm roll back to #${h.id}` : 'Roll back'}
								</button>
							)}
						</li>
					))}
				</ul>
			)}
			{note && (
				<p className={note.ok ? 'cmap-muted' : 'cmap-error'} role="status">
					{note.text}
				</p>
			)}
		</li>
	);
}

const pct = (v: number | null) => (v == null ? '—' : `${v.toFixed(0)}%`);
const num = (v: number | null) =>
	v == null ? '—' : Math.round(v).toLocaleString();

/** The Argo page's cluster totals, across the top of the map. */
function TotalsStrip({
	totals,
	overview,
}: {
	totals: ClusterHealth | null;
	overview: ClusterOverview | null;
}) {
	const ns = overview?.namespaces ?? [];
	const apps = ns.flatMap((n) => n.apps ?? []);
	const drift = apps.filter((a) => appMark(a) === 'outofsync').length;
	const degraded = apps.filter((a) => appMark(a) === 'degraded').length;
	const firing = firingCount(overview);
	const t = totals;
	const items: [string, string, string?][] = [
		['Nodes', num(t?.nodes ?? null)],
		['CPU', pct(t?.cpu ?? null), (t?.cpu ?? 0) > 85 ? 'warn' : undefined],
		[
			'Memory',
			pct(t?.memory ?? null),
			(t?.memory ?? 0) > 85 ? 'warn' : undefined,
		],
		['Disk', pct(t?.disk ?? null), (t?.disk ?? 0) > 85 ? 'warn' : undefined],
		['Running', num(t?.podsRunning ?? null)],
		[
			'Pending',
			num(t?.podsPending ?? null),
			(t?.podsPending ?? 0) > 0 ? 'warn' : undefined,
		],
		[
			'Failed',
			num(t?.podsFailed ?? null),
			(t?.podsFailed ?? 0) > 0 ? 'bad' : undefined,
		],
		[
			'Restarts 1h',
			num(t?.restarts ?? null),
			(t?.restarts ?? 0) >= 5 ? 'warn' : undefined,
		],
		['Firing', num(firing), firing ? 'bad' : undefined],
		[
			'Apps',
			!overview || overview.apps_error
				? '—'
				: `${apps.length - drift - degraded}/${apps.length}`,
			degraded ? 'bad' : drift ? 'warn' : undefined,
		],
	];
	return (
		<dl className="cmap__totals" aria-label="Cluster totals">
			{items.map(([label, value, tone]) => (
				<div key={label} data-tone={tone}>
					<dt>{label}</dt>
					<dd>{value}</dd>
				</div>
			))}
		</dl>
	);
}
