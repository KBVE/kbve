import { atom, computed } from 'nanostores';
import {
	initSupa,
	getSupa,
	resolveStaffFlag,
	SUPABASE_URL,
	SUPABASE_ANON_KEY,
} from '@/lib/supa';
import { $auth, AuthFlags, hasAuthFlag } from '@kbve/droid/state/auth';
import { addToast } from '@kbve/droid/state/toasts';
import { DASH_PROXY_BASE } from '@/lib/dashProxyBase';
import {
	deploymentsStatus,
	fetchClusterOverview,
	fetchDeployments,
	fetchLogSummary,
	fetchReleasesSummary,
	fetchSecuritySummary,
	fetchTelemetrySummary,
	logsStatus,
	monitor,
	releasesStatus,
	securityStatus,
	telemetryStatus,
	type ClickHouseSummary,
	type DashGet,
	type Deployments,
	type DepsSummary,
	type EdgeSummary,
	type ForgejoSummary,
	type GraphSummary,
	type KanbanSummary,
	type Monitor,
	type ReleasesSummary,
	type ReportSummary,
	type SecuritySummary,
	type TelemetrySummary,
	type VmSummary,
} from '@kbve/dash';
import { sessionToken } from './sessionFetch';
import { METRICS_BASE } from './dashClient';

export type AuthState = 'loading' | 'authenticated' | 'unauthenticated';
export type { ServiceStatus } from './homeStatus';
import type { ServiceStatus } from './homeStatus';
import {
	edgeStatus,
	failureStatus,
	feedStatus,
	forgejoRepoTotal,
	FORGEJO_PAGE_LIMIT,
	gameOpsStatus,
} from './homeStatus';
import { fetchReport } from './reportView';
import { shapeGames, summarize, type FleetSummary } from './gameFleet';
import { loadFleet } from './gameFleetService';

export type { Monitor, Deployments } from '@kbve/dash';

export type GameOpsSummary = FleetSummary;

const CACHE_TTL_MS = 2 * 60 * 1000;
// Keyed by uid: numeric ids are renumbered whenever Grafana's database is
// rebuilt, and a stale cached id 404s every query.
const VM_PROXY_BASE = `${DASH_PROXY_BASE}/dashboard/vm/proxy`;
const EDGE_HEALTH = `${DASH_PROXY_BASE}/dashboard/edge/proxy/health`;
const VM_NAMESPACE = 'angelscript';
const FORGEJO_PROXY_BASE = `${DASH_PROXY_BASE}/dashboard/forgejo/proxy`;

type ProbedService =
	| 'grafana'
	| 'argo'
	| 'edge'
	| 'clickhouse'
	| 'gameops'
	| 'vm'
	| 'forgejo'
	| 'telemetry';

// Fetchers answer null for every kind of failure, which is why a dead cluster
// and an expired token used to read the same. The reason is kept beside them.
const failureReasons = new Map<ProbedService, ServiceStatus>();

const isOnline = () =>
	typeof navigator === 'undefined' || navigator.onLine !== false;

async function probe(
	service: ProbedService,
	url: string,
	init: RequestInit,
): Promise<Response> {
	try {
		const resp = await fetch(url, init);
		if (!resp.ok)
			failureReasons.set(service, failureStatus(resp.status, isOnline()));
		return resp;
	} catch (err) {
		failureReasons.set(service, failureStatus(null, isOnline()));
		throw err;
	}
}

const failedAs = (service: ProbedService): ServiceStatus =>
	failureReasons.get(service) ?? 'unavailable';

const hasFailed = (status: ServiceStatus) =>
	status === 'unavailable' || status === 'error';

interface CachedData<T> {
	data: T;
	cached_at: number;
}

// A forced refresh must not be answered from storage, and a normal one must
// say how old the oldest stored figure it used is.
let bypassCache = false;
let oldestCachedAt: number | null = null;

function getCache<T>(key: string): T | null {
	if (bypassCache) return null;
	try {
		const raw = localStorage.getItem(key);
		if (!raw) return null;
		const cached: CachedData<T> = JSON.parse(raw);
		if (Date.now() - cached.cached_at > CACHE_TTL_MS) return null;
		oldestCachedAt = Math.min(oldestCachedAt ?? Infinity, cached.cached_at);
		return cached.data;
	} catch {
		return null;
	}
}

function setCache<T>(key: string, data: T): void {
	try {
		localStorage.setItem(
			key,
			JSON.stringify({ data, cached_at: Date.now() }),
		);
	} catch {
		/* quota exceeded */
	}
}

/** A figure from a feed; anything but a number was not read. */
const figure = (v: unknown): number | null =>
	typeof v === 'number' && Number.isFinite(v) ? v : null;

const dashGet =
	(service: ProbedService, token: string, timeoutMs = 8000, base = DASH_PROXY_BASE): DashGet =>
	(path, init) =>
		probe(service, `${base}${path}`, {
			...init,
			headers: { ...init?.headers, Authorization: `Bearer ${token}` },
			signal: AbortSignal.timeout(timeoutMs),
		});

async function fetchMonitor(token: string): Promise<Monitor | null> {
	const key = 'cache:dashboard:monitor:v2';
	const cached = getCache<Monitor>(key);
	if (cached) return cached;
	const overview = await fetchClusterOverview(dashGet('grafana', token));
	const summary = overview ? monitor(overview) : null;
	if (summary) setCache(key, summary);
	return summary;
}

async function fetchDeploymentsCard(token: string): Promise<Deployments | null> {
	const key = 'cache:dashboard:deployments:v1';
	const cached = getCache<Deployments>(key);
	if (cached) return cached;
	const summary = await fetchDeployments(dashGet('argo', token));
	if (summary) setCache(key, summary);
	return summary;
}

// The per-function sweep is two dozen requests with preflights, and the function
// list is staff's to read: the health function names nothing to anyone else.
async function fetchEdgeSummary(token: string): Promise<EdgeSummary | null> {
	const cacheKey = 'cache:dashboard:edge-summary:v4';
	const cached = getCache<EdgeSummary>(cacheKey);
	if (cached) return cached;

	try {
		// The manifest, not a hardcoded list, is the source of truth.
		const manifestResp = await probe('edge', EDGE_HEALTH, {
			headers: { Authorization: `Bearer ${token}` },
			signal: AbortSignal.timeout(8000),
		});
		if (!manifestResp.ok) return null;
		const manifest = await manifestResp.json();
		const functionNames: string[] = (manifest.functions ?? []).map(
			(f: { name: string }) => f.name,
		);
		if (functionNames.length === 0) return null;

		const total = functionNames.length;
		const start = performance.now();
		const results = await Promise.allSettled(
			functionNames.map(async (fn) => {
				const method = fn === 'health' ? 'GET' : 'OPTIONS';
				const resp = await fetch(`${SUPABASE_URL}/functions/v1/${fn}`, {
					method,
					signal: AbortSignal.timeout(8000),
				});
				return resp.ok;
			}),
		);
		const up = results.map((r) => r.status === 'fulfilled' && r.value);
		const operational = up.filter(Boolean).length;
		const failed = functionNames.filter((_, i) => !up[i]).slice(0, 5);
		const sweepMs = Math.round(performance.now() - start);
		const summary: EdgeSummary = { operational, total, sweepMs, failed };
		// One slow probe should not pin a false degraded for the cache's lifetime.
		if (operational === total)
			setCache(cacheKey, summary);
		return summary;
	} catch {
		return null;
	}
}

async function fetchTelemetryCard(token: string): Promise<TelemetrySummary | null> {
	const key = 'cache:dashboard:telemetry-summary:v2';
	const cached = getCache<TelemetrySummary>(key);
	if (cached) return cached;
	const summary = await fetchTelemetrySummary(dashGet('telemetry', token, 15_000, METRICS_BASE));
	if (summary) setCache(key, summary);
	return summary;
}

async function fetchClickHouseSummary(
	token: string,
): Promise<ClickHouseSummary | null> {
	const key = 'cache:dashboard:ch-summary:v2';
	const cached = getCache<ClickHouseSummary>(key);
	if (cached) return cached;
	const summary = await fetchLogSummary(dashGet('clickhouse', token, 10_000));
	if (summary) setCache(key, summary);
	return summary;
}

/** kbve.com's own static files, read as any visitor. */
const publicGet: DashGet = (path) =>
	fetch(path, { signal: AbortSignal.timeout(8000) });

async function fetchSecurityCard(): Promise<SecuritySummary | null> {
	const key = 'cache:dashboard:security-summary';
	const cached = getCache<SecuritySummary>(key);
	if (cached) return cached;
	const summary = await fetchSecuritySummary(publicGet);
	if (summary) setCache(key, summary);
	return summary;
}

async function fetchKanbanSummary(): Promise<KanbanSummary | null> {
	const cached = getCache<KanbanSummary>('cache:dashboard:kanban-summary:v2');
	if (cached) return cached;

	try {
		const resp = await fetch('/data/dashboard/kanban.json', {
			signal: AbortSignal.timeout(8000),
		});
		if (!resp.ok) return null;
		const data = await resp.json();
		const columns: Record<string, number> | undefined = data?.summary;
		if (!columns) return null;

		const summary: KanbanSummary = {
			generated_at: data.generated_at ?? '',
			total_items: figure(data.project?.total_items),
			columns,
		};
		setCache('cache:dashboard:kanban-summary:v2', summary);
		return summary;
	} catch {
		return null;
	}
}

async function fetchReleasesCard(): Promise<ReleasesSummary | null> {
	const key = 'cache:dashboard:releases-summary';
	const cached = getCache<ReleasesSummary>(key);
	if (cached) return cached;
	const summary = await fetchReleasesSummary(publicGet);
	if (summary) setCache(key, summary);
	return summary;
}

async function fetchDepsSummary(): Promise<DepsSummary | null> {
	const cached = getCache<DepsSummary>('cache:dashboard:deps-summary');
	if (cached) return cached;

	try {
		const resp = await fetch('/data/dashboard/deps.json', {
			signal: AbortSignal.timeout(8000),
		});
		if (!resp.ok) return null;
		const data = await resp.json();
		if (typeof data?.total !== 'number') return null;
		const summary: DepsSummary = {
			generated_at: data.generated_at ?? '',
			total: data.total,
			major: figure(data.major_total),
			node: figure(data.node?.count),
			rust: figure(data.rust?.count),
		};
		setCache('cache:dashboard:deps-summary', summary);
		return summary;
	} catch {
		return null;
	}
}

async function fetchReportSummary(): Promise<ReportSummary | null> {
	const cached = getCache<ReportSummary>('cache:dashboard:report-summary:v2');
	if (cached) return cached;

	const v = await fetchReport();
	if (!v) return null;
	const tool = (name: string) =>
		v.toolchain.find((t) => t.name === name)?.version ?? '?';
	const summary: ReportSummary = {
		generated_at: v.generatedAt,
		node: tool('node'),
		moon: tool('moon'),
		pnpm: tool('pnpm'),
		totalFiles: v.totals.files,
		totalLines: v.totals.code,
		topLanguages: v.languages
			.slice(0, 5)
			.map((l) => ({ name: l.language, lines: l.code })),
	};
	setCache('cache:dashboard:report-summary:v2', summary);
	return summary;
}

async function fetchGameOpsSummary(
	token: string,
): Promise<GameOpsSummary | null> {
	const cached = getCache<GameOpsSummary>('cache:dashboard:gameops-summary:v2');
	if (cached) return cached;

	try {
		const games = shapeGames(await loadFleet(token), Date.now());
		const summary = summarize(games);
		setCache('cache:dashboard:gameops-summary:v2', summary);
		return summary;
	} catch (e) {
		const code = e instanceof Error ? /^HTTP (\d+)$/.exec(e.message)?.[1] : null;
		failureReasons.set(
			'gameops',
			failureStatus(
				code ? Number(code) : e instanceof Error && e.name === 'AccessRestrictedError' ? 403 : null,
				isOnline(),
			),
		);
		return null;
	}
}

async function fetchVmSummary(token: string): Promise<VmSummary | null> {
	const cached = getCache<VmSummary>('cache:dashboard:vm-summary');
	if (cached) return cached;

	try {
		const resp = await probe('vm',
			`${VM_PROXY_BASE}/apis/kubevirt.io/v1/namespaces/${VM_NAMESPACE}/virtualmachines`,
			{
				headers: { Authorization: `Bearer ${token}` },
				signal: AbortSignal.timeout(10000),
			},
		);
		if (!resp.ok) return null;
		const data = await resp.json();
		const items: Array<{
			spec?: { running?: boolean };
			status?: { printableStatus?: string };
		}> | undefined = data.items;
		if (!Array.isArray(items)) return null;

		const total = items.length;
		const running = items.filter(
			(vm) =>
				vm.spec?.running === true ||
				vm.status?.printableStatus === 'Running',
		).length;

		const summary: VmSummary = { total, running, stopped: total - running };
		setCache('cache:dashboard:vm-summary', summary);
		return summary;
	} catch {
		return null;
	}
}

async function fetchForgejoSummary(
	token: string,
): Promise<ForgejoSummary | null> {
	const cached = getCache<ForgejoSummary>('cache:dashboard:forgejo-summary:v2');
	if (cached) return cached;

	try {
		const resp = await probe('forgejo',
			`${FORGEJO_PROXY_BASE}/api/v1/repos/search?limit=${FORGEJO_PAGE_LIMIT}&sort=updated`,
			{
				headers: { Authorization: `Bearer ${token}` },
				signal: AbortSignal.timeout(10000),
			},
		);
		if (!resp.ok) {
			if (resp.status === 503)
				console.warn('[Forgejo] Proxy not configured (503)');
			else console.warn(`[Forgejo] Fetch failed (${resp.status})`);
			return null;
		}
		const data = await resp.json();
		const repos: Array<{
			private?: boolean;
			mirror?: boolean;
			open_issues_count?: number;
			open_pr_counter?: number;
		}> = Array.isArray(data) ? data : (data.data ?? []);

		const { total: totalRepos, exact: totalExact } = forgejoRepoTotal(
			resp.headers.get('X-Total-Count'),
			repos.length,
		);
		const privateRepos = repos.filter((r) => r.private).length;
		const mirrors = repos.filter((r) => r.mirror).length;
		let openIssues = 0;
		let openPRs = 0;
		for (const r of repos) {
			openIssues += r.open_issues_count ?? 0;
			openPRs += r.open_pr_counter ?? 0;
		}

		const summary: ForgejoSummary = {
			totalRepos,
			totalExact,
			sampledRepos: repos.length,
			publicRepos: repos.length - privateRepos,
			privateRepos,
			mirrors,
			openIssues,
			openPRs,
		};
		setCache('cache:dashboard:forgejo-summary:v2', summary);
		return summary;
	} catch {
		console.warn('[Forgejo] Network error or timeout');
		return null;
	}
}

async function fetchGraphSummary(): Promise<GraphSummary | null> {
	const cached = getCache<GraphSummary>('cache:dashboard:graph-summary:v2');
	if (cached) return cached;

	try {
		const resp = await fetch('/graphify/projects.json', {
			signal: AbortSignal.timeout(8000),
		});
		if (!resp.ok) return null;
		const data = await resp.json();
		const entries = Object.values(data?.graph?.nodes ?? {}) as Array<{ type: string }>;
		// The repo is never without projects.
		if (!entries.length) return null;

		const summary: GraphSummary = {
			totalProjects: entries.length,
			apps: entries.filter((n) => n.type === 'application').length,
			libs: entries.filter((n) => n.type === 'library').length,
			tools: entries.filter((n) => n.type === 'tool').length,
		};
		setCache('cache:dashboard:graph-summary:v2', summary);
		return summary;
	} catch {
		return null;
	}
}

// Pure and dependency-free so the build-time card markup and its tests can use
// them without importing the auth/supabase graph this file pulls in.
export { statusColor, statusLabel, getThresholdColor } from './homeStatus';

class HomeService {
	public readonly $authState = atom<AuthState>('loading');
	public readonly $accessToken = atom<string | null>(null);
	public readonly $isStaff = atom<boolean>(false);
	// A signed-in user is USER until the staff RPC answers; the stored staff
	// cache is only trusted for ten minutes, so "not staff yet" is not "not staff".
	public readonly $staffSettled = atom<boolean>(false);

	public readonly $grafana = atom<Monitor | null>(null);
	public readonly $argo = atom<Deployments | null>(null);
	public readonly $edge = atom<EdgeSummary | null>(null);
	public readonly $clickhouse = atom<ClickHouseSummary | null>(null);
	public readonly $telemetry = atom<TelemetrySummary | null>(null);
	public readonly $security = atom<SecuritySummary | null>(null);
	public readonly $kanban = atom<KanbanSummary | null>(null);
	public readonly $report = atom<ReportSummary | null>(null);
	public readonly $graph = atom<GraphSummary | null>(null);
	public readonly $releases = atom<ReleasesSummary | null>(null);
	public readonly $deps = atom<DepsSummary | null>(null);
	public readonly $gameOps = atom<GameOpsSummary | null>(null);
	public readonly $vm = atom<VmSummary | null>(null);
	public readonly $forgejo = atom<ForgejoSummary | null>(null);

	public readonly $loading = atom<boolean>(true);
	public readonly $lastUpdated = atom<Date | null>(null);
	// Oldest locally cached figure behind the last update; null when every
	// figure was fetched fresh.
	public readonly $cachedAt = atom<number | null>(null);

	public readonly $grafanaStatus = atom<ServiceStatus>('loading');
	public readonly $argoStatus = atom<ServiceStatus>('loading');
	public readonly $edgeStatus = atom<ServiceStatus>('loading');
	public readonly $clickhouseStatus = atom<ServiceStatus>('loading');
	public readonly $telemetryStatus = atom<ServiceStatus>('loading');
	public readonly $securityStatus = atom<ServiceStatus>('loading');
	public readonly $kanbanStatus = atom<ServiceStatus>('loading');
	public readonly $reportStatus = atom<ServiceStatus>('loading');
	public readonly $graphStatus = atom<ServiceStatus>('loading');
	public readonly $releasesStatus = atom<ServiceStatus>('loading');
	public readonly $depsStatus = atom<ServiceStatus>('loading');
	public readonly $gameOpsStatus = atom<ServiceStatus>('loading');
	public readonly $vmStatus = atom<ServiceStatus>('loading');
	public readonly $forgejoStatus = atom<ServiceStatus>('loading');

	private readonly staffStatuses = [
		this.$grafanaStatus,
		this.$argoStatus,
		this.$edgeStatus,
		this.$clickhouseStatus,
		this.$telemetryStatus,
		this.$gameOpsStatus,
		this.$vmStatus,
		this.$forgejoStatus,
	];

	// The services this visitor is shown; only staff see more than security.
	private readonly $verdicts = computed(
		[this.$isStaff, this.$securityStatus, ...this.staffStatuses],
		(staff, security, ...services) => (staff ? [security, ...services] : [security]),
	);

	public readonly $allOk = computed(this.$verdicts, (v) => v.every((s) => s === 'ok'));
	public readonly $anyError = computed(this.$verdicts, (v) => v.includes('error'));
	public readonly $anyLoading = computed(this.$verdicts, (v) => v.includes('loading'));

	// Idempotent so client-router remounts don't stack $auth.subscribe handlers.
	private _authSub: (() => void) | null = null;

	// One-shot guards for the reactive $auth subscription, reset on sign-out.
	private _welcomedAuth = false;
	private _staffKickedForId: string | null = null;

	public async initAuth(): Promise<void> {
		try {
			await initSupa();
		} catch {
			// initSupa auto-recovers a stale client; surface guest for now. The
			// $auth store still self-heals if a session materializes afterward.
			this.$authState.set('unauthenticated');
			addToast({
				id: 'home-auth-err',
				message: 'Session expired — please sign in again.',
				severity: 'warning',
				duration: 5000,
			});
			return;
		}

		// Mirrors $auth rather than a one-shot getSession(): after an OAuth redirect
		// or a cold SharedWorker the session can still be hydrating, and a one-shot
		// read latched "guest" with no recovery.
		this.applyAuthState();
		if (!this._authSub) {
			this._authSub = $auth.subscribe(() => this.applyAuthState());
		}
	}

	private applyAuthState(): void {
		const { tone, flags, id } = $auth.get();

		// Still hydrating — don't paint the guest gate yet.
		if (tone === 'loading') {
			this.$authState.set('loading');
			return;
		}

		const authed = tone === 'auth';
		this.$authState.set(authed ? 'authenticated' : 'unauthenticated');

		const isStaff = hasAuthFlag(flags, AuthFlags.STAFF);
		if (isStaff || !authed) this.$staffSettled.set(true);
		if (isStaff !== this.$isStaff.get()) {
			this.$isStaff.set(isStaff);
			if (isStaff) {
				addToast({
					id: 'home-staff-ok',
					message: 'Staff access enabled',
					severity: 'info',
					duration: 3000,
				});
			}
		}

		if (!authed) {
			this.$accessToken.set(null);
			this._welcomedAuth = false;
			this._staffKickedForId = null;
			return;
		}

		void this.syncAccessToken();

		// resolveStaffFlag is fired-and-forget at boot and can give up before the
		// worker session hydrates (its retry window is ~1.8s). If we end up
		// authenticated but not yet flagged staff, kick it once more per user so
		// a slow session doesn't strand a real staff member on the guest gate.
		if (!isStaff && id && this._staffKickedForId !== id) {
			this._staffKickedForId = id;
			this.$staffSettled.set(false);
			void resolveStaffFlag(getSupa(), SUPABASE_URL, SUPABASE_ANON_KEY)
				.catch(() => {})
				.finally(() => this.$staffSettled.set(true));
		}

		// Welcome toast is gated per browser session so Starlight's client-side
		// routing doesn't fire it on every navigation.
		if (!this._welcomedAuth) {
			this._welcomedAuth = true;
			if (
				typeof sessionStorage !== 'undefined' &&
				!sessionStorage.getItem('home-auth-welcomed')
			) {
				const authName = $auth.get().name;
				addToast({
					id: 'home-auth-ok',
					message: authName
						? `Welcome back, ${authName}`
						: 'Signed in successfully',
					severity: 'success',
					duration: 4000,
				});
				try {
					sessionStorage.setItem('home-auth-welcomed', '1');
				} catch {
					// sessionStorage may be unavailable (private mode, etc.) —
					// re-showing the toast once next nav is acceptable.
				}
			}
		}
	}

	private async syncAccessToken(): Promise<void> {
		try {
			const token = await sessionToken();
			if (token) this.$accessToken.set(token);
		} catch {
			// non-fatal — authedApiFetch carries its own token path.
		}
	}

	// Phases rather than one pass: the public feeds need no auth, so they start
	// at mount instead of waiting out the gateway boot, and the staff services
	// run once a token and the flag are known. Overlapping phases share one
	// loading/updated window.
	private _inflight = 0;

	private beginPhase(): void {
		if (this._inflight++ === 0) oldestCachedAt = null;
		this.$loading.set(true);
	}

	private endPhase(): void {
		this.$cachedAt.set(oldestCachedAt);
		this.$lastUpdated.set(new Date());
		if (--this._inflight === 0) this.$loading.set(false);
	}

	public async fetchAll(opts: { force?: boolean } = {}): Promise<void> {
		await Promise.all([this.fetchPublic(opts), this.fetchStaff(opts)]);
	}

	public async fetchPublic(opts: { force?: boolean } = {}): Promise<void> {
		this.beginPhase();

		this.$securityStatus.set('loading');
		this.$kanbanStatus.set('loading');
		this.$reportStatus.set('loading');
		this.$graphStatus.set('loading');
		this.$releasesStatus.set('loading');
		this.$depsStatus.set('loading');

		// Every fetcher reads the cache synchronously on its first line, so the
		// flag only has to hold until they have all been called.
		bypassCache = !!opts.force;

		const securityPromise = fetchSecurityCard().then((s) => {
			this.$security.set(s);
			this.$securityStatus.set(s ? securityStatus(s) : 'unavailable');
		});

		const kanbanPromise = fetchKanbanSummary().then((k) => {
			this.$kanban.set(k);
			this.$kanbanStatus.set(
				k ? feedStatus(k.generated_at, Date.now()) : 'unavailable',
			);
		});

		const reportPromise = fetchReportSummary().then((r) => {
			this.$report.set(r);
			this.$reportStatus.set(
				r ? feedStatus(r.generated_at, Date.now()) : 'unavailable',
			);
		});

		const graphPromise = fetchGraphSummary().then((g) => {
			this.$graph.set(g);
			this.$graphStatus.set(g ? 'ok' : 'unavailable');
		});

		const releasesPromise = fetchReleasesCard().then((r) => {
			this.$releases.set(r);
			this.$releasesStatus.set(r ? releasesStatus(r) : 'unavailable');
		});

		const depsPromise = fetchDepsSummary().then((d) => {
			this.$deps.set(d);
			this.$depsStatus.set(
				d ? feedStatus(d.generated_at, Date.now()) : 'unavailable',
			);
		});

		bypassCache = false;
		await Promise.all([
			releasesPromise,
			depsPromise,
			securityPromise,
			kanbanPromise,
			reportPromise,
			graphPromise,
		]);
		this.endPhase();
	}

	public async fetchStaff(opts: { force?: boolean } = {}): Promise<void> {
		// The $auth subscription fires late, so the staff flag is checked directly too.
		let isStaff = this.$isStaff.get();
		if (!isStaff) {
			const { flags } = $auth.get();
			isStaff = hasAuthFlag(flags, AuthFlags.STAFF);
			if (isStaff) this.$isStaff.set(true);
		}

		// Read every time: a tab back from sleep still holds the expired token, and
		// getSession renews it. Checking starts first, so no row reads unavailable.
		if (isStaff) {
			this.beginPhase();
			for (const s of this.staffStatuses) s.set('loading');
			await this.syncAccessToken();
		}
		const token = this.$accessToken.get();

		if (!token || !isStaff || !this.$isStaff.get()) {
			for (const s of this.staffStatuses) s.set('unavailable');
			// Staff figures must not outlive the session that fetched them.
			this.$grafana.set(null);
			this.$argo.set(null);
			this.$edge.set(null);
			this.$clickhouse.set(null);
			this.$telemetry.set(null);
			this.$gameOps.set(null);
			this.$vm.set(null);
			this.$forgejo.set(null);
			if (isStaff) this.endPhase();
			return;
		}

		for (const s of ['grafana', 'argo', 'clickhouse', 'telemetry', 'gameops', 'vm', 'forgejo', 'edge'] as const)
			failureReasons.delete(s);

		bypassCache = !!opts.force;
		const promises: Promise<void>[] = [
			fetchEdgeSummary(token).then((e) => {
				this.$edge.set(e);
				this.$edgeStatus.set(
					e ? edgeStatus(e.operational, e.total) : failedAs('edge'),
				);
			}),
			fetchMonitor(token).then((g) => {
				this.$grafana.set(g);
				this.$grafanaStatus.set(g ? g.status : failedAs('grafana'));
			}),
			fetchDeploymentsCard(token).then((a) => {
				this.$argo.set(a);
				this.$argoStatus.set(a ? deploymentsStatus(a) : failedAs('argo'));
			}),
			fetchClickHouseSummary(token).then((ch) => {
				this.$clickhouse.set(ch);
				this.$clickhouseStatus.set(ch ? logsStatus(ch) : failedAs('clickhouse'));
			}),
			fetchTelemetryCard(token).then((t) => {
				this.$telemetry.set(t);
				this.$telemetryStatus.set(t ? telemetryStatus(t) : failedAs('telemetry'));
			}),
			fetchGameOpsSummary(token).then((r) => {
				this.$gameOps.set(r);
				this.$gameOpsStatus.set(r ? gameOpsStatus(r) : failedAs('gameops'));
			}),
			fetchVmSummary(token).then((vm) => {
				this.$vm.set(vm);
				this.$vmStatus.set(vm ? 'ok' : failedAs('vm'));
			}),
			fetchForgejoSummary(token).then((f) => {
				this.$forgejo.set(f);
				this.$forgejoStatus.set(f ? 'ok' : failedAs('forgejo'));
			}),
		];
		bypassCache = false;
		await Promise.all(promises);
		this.endPhase();

		const failures: string[] = [];
		// Down and Unavailable can be the cluster's own answer, not a failed read.
		if (!this.$grafana.get()) failures.push('Grafana');
		if (hasFailed(this.$argoStatus.get())) failures.push('ArgoCD');
		if (hasFailed(this.$edgeStatus.get())) failures.push('Edge functions');
		if (hasFailed(this.$clickhouseStatus.get())) failures.push('ClickHouse');
		if (hasFailed(this.$telemetryStatus.get())) failures.push('Frontend health');
		if (hasFailed(this.$gameOpsStatus.get())) failures.push('GameOps');
		if (hasFailed(this.$vmStatus.get())) failures.push('VMs');
		if (hasFailed(this.$forgejoStatus.get())) failures.push('Forgejo');
		if (failures.length > 0) {
			addToast({
				id: 'home-svc-err',
				message: `${failures.join(', ')} unavailable`,
				severity: 'warning',
				duration: 5000,
			});
		}
	}
}

export const homeService = new HomeService();
