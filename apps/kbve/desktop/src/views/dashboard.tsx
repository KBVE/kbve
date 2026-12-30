import { useCallback, useEffect, useRef, useState } from 'react';
import { useStore } from '@nanostores/react';
import { ExternalLink, RefreshCw } from 'lucide-react';
import { openUrl } from '@tauri-apps/plugin-opener';
import {
	CARD_FACES,
	alertsCardStatus,
	cardView,
	clusterStatus,
	deploymentsStatus,
	fetchClusterOverview,
	fetchDeployments,
	feedAgeText,
	fetchLogSummary,
	fetchReleasesSummary,
	fetchSecuritySummary,
	fetchTelemetrySummary,
	logsStatus,
	releasesStatus,
	rowsCardStatus,
	securityStatus,
	telemetryStatus,
	healthName,
	syncName,
	monitor,
	statusLabel,
	troubled,
	type CardView,
	type NodeLoads,
	type Deployments,
	type ErrorDigest,
	errorFigures,
	errorsStatus,
	fetchErrorGroups,
	isNewGroup,
	clickhouseTime,
	triageKey,
	type ClusterOverview,
} from '@kbve/dash';
import {
	Alerts,
	DashProvider,
	RowsTelemetry,
	useAlerts,
	usePollAlerts,
	usePollRowsTelemetry,
	useRowsTelemetry,
} from '@kbve/dash/react';
import { useAuthStore } from '@/stores/auth';
import { commands, type TriageIssue } from '../bindings';
import { useDashCard, type CardState } from '@/hooks/useDashCard';
import { dashGet, feedGet, metricsGet } from '@/lib/kbveFetch';
import { useAlertsWatched } from '@/lib/alertRefresh';
import { useOnReconnect } from '@/lib/waiting';

const statusText = (status: CardState<unknown>['status']) =>
	status === 'denied'
		? 'Staff only'
		: status === 'unwatched'
			? 'Not watched'
			: status === 'waiting'
				? 'Waiting'
				: statusLabel(status);

function Figure({
	value,
	label,
	unit,
	tone,
}: {
	value: string;
	label: string;
	unit?: string;
	tone?: string;
}) {
	return (
		<div className="dash-figure">
			<span className="dash-figure__value" data-tone={tone}>
				{value}
				{unit}
			</span>
			<span className="dash-figure__label">{label}</span>
		</div>
	);
}

function Figures({ view }: { view: CardView }) {
	return (
		<div className="dash-figures">
			{view.metrics.map((m) => (
				<Figure
					key={m.label}
					value={`${m.value}`}
					unit={m.unit}
					label={m.label}
					tone={m.tone}
				/>
			))}
		</div>
	);
}

function Card({
	title,
	href,
	state,
	wide,
	children,
}: {
	title: string;
	href: string;
	state: CardState<unknown>;
	wide?: boolean;
	children?: React.ReactNode;
}) {
	return (
		<section
			className={wide ? 'dash-card dash-card--wide' : 'dash-card'}
			aria-busy={state.status === 'loading'}>
			<header className="dash-card__head">
				<h2 className="dash-card__title">{title}</h2>
				<span className="dash-card__status" data-status={state.status}>
					{statusText(state.status)}
				</span>
				<button
					type="button"
					className="ui-btn ui-btn--quiet dash-card__open"
					onClick={() => void openUrl(href)}
					aria-label={`Open ${title} on kbve.com`}
					title="Open on kbve.com">
					<ExternalLink className="h-4 w-4" />
				</button>
			</header>
			{state.data ? (
				children
			) : (
				<p className="dash-card__note">
					{state.status === 'loading'
						? 'Asking kbve.com…'
						: state.status === 'denied'
							? 'Your account cannot read this card.'
							: state.status === 'waiting'
								? 'Waiting for a connection to KBVE.'
								: 'kbve.com did not return this card.'}
				</p>
			)}
		</section>
	);
}

function NodeBlock({ node }: { node: NodeLoads }) {
	return (
		<div className="dash-node">
			<div className="dash-node__head">
				<span className="dash-node__name">{node.name}</span>
				<span className="dash-card__note">{node.os}</span>
			</div>
			{node.loads.map((l) => (
				<div key={l.label} className="dash-meter">
					<div className="dash-meter__head">
						<span>{l.label}</span>
						<span className="ui-num">{l.text}</span>
					</div>
					<div
						className="ui-meter"
						role="meter"
						aria-label={l.label}
						aria-valuemin={0}
						aria-valuemax={100}
						aria-valuenow={l.percent ?? undefined}>
						<div
							className={`ui-meter__fill${l.tone && l.tone !== 'ok' ? ` ui-meter__fill--${l.tone}` : ''}`}
							style={{ transform: `scaleX(${(l.percent ?? 0) / 100})` }}
						/>
					</div>
				</div>
			))}
		</div>
	);
}

function FeedBody({ view, at }: { view: CardView; at: string }) {
	return (
		<>
			<Figures view={view} />
			<p className="dash-card__note">{feedAgeText(at, Date.now())}</p>
		</>
	);
}

function ClusterBody({ o }: { o: ClusterOverview }) {
	const attention = troubled(o.namespaces).slice(0, 5);
	const view = cardView('grafana', clusterStatus(o), monitor(o));
	return (
		<>
			<Figures view={view} />
			{view.extra?.kind === 'nodes' &&
				view.extra.items.map((n) => <NodeBlock key={n.name} node={n} />)}
			{attention.length > 0 && (
				<div className="dash-list">
					<span className="dash-list__title">Needs attention</span>
					{attention.map((n) => (
						<div key={n.name} className="dash-list__row">
							<span className="dash-list__name">{n.name}</span>
							<span className="dash-list__why ui-num" data-health={n.health}>
								{n.ready_pods < n.pods
									? `${n.ready_pods} of ${n.pods} ready`
									: `${n.restarts} restart${n.restarts === 1 ? '' : 's'} this hour`}
							</span>
						</div>
					))}
				</div>
			)}
		</>
	);
}

const APP_WORD: Record<string, string> = {
	missing: 'missing',
	degraded: 'degraded',
	progressing: 'rolling out',
	suspended: 'suspended',
	unknown: 'unknown',
	out_of_sync: 'out of sync',
};

function DeploymentsBody({ d }: { d: Deployments }) {
	const attention = d.attention ?? [];
	const view = cardView('argo', deploymentsStatus(d), d);
	return (
		<>
			<Figures view={view} />
			{view.partial && (
				<p className="dash-card__note">{view.partial.join(', ')}</p>
			)}
			{attention.length > 0 && (
				<div className="dash-list">
					<span className="dash-list__title">Needs attention</span>
					{attention.slice(0, 8).map((a) => {
						const h = healthName(a.health);
						const why = h === 'healthy' ? syncName(a.sync) : h;
						return (
							<div key={a.name} className="dash-list__row">
								<span className="dash-list__name">{a.name}</span>
								<span
									className="dash-list__why"
									data-health={
										h === 'degraded' || h === 'missing' ? 'bad' : 'warn'
									}>
									{APP_WORD[why] ?? why}
								</span>
							</div>
						);
					})}
				</div>
			)}
		</>
	);
}

function ago(t: string, now: number) {
	const mins = Math.round((now - clickhouseTime(t)) / 60_000);
	if (!Number.isFinite(mins)) return '';
	if (mins < 1) return 'just now';
	if (mins < 60) return `${mins}m ago`;
	return `${Math.round(mins / 60)}h ago`;
}

const TRIAGE_POLL_MS = 5 * 60_000;

/** The issues met triage filed, by group key; null until GitLab has been read. */
function useTriageIssues() {
	const [filed, setFiled] = useState<Map<string, TriageIssue> | null>(null);
	const reload = useCallback(async () => {
		const res = await commands.getTriageIssues();
		if (res.status === 'ok') setFiled(new Map(res.data.map((i) => [i.key, i])));
	}, []);
	useEffect(() => {
		void reload();
		const timer = setInterval(() => void reload(), TRIAGE_POLL_MS);
		return () => clearInterval(timer);
	}, [reload]);
	return { filed, reload };
}

function IssueLink({ issue, read }: { issue?: TriageIssue; read: boolean }) {
	if (!issue)
		return (
			<span className="dash-list__issue">
				{read ? 'not filed' : 'issues not read'}
			</span>
		);
	const closed = issue.state.toLowerCase() === 'closed';
	return (
		<button
			type="button"
			className="dash-list__issue"
			onClick={() => void openUrl(issue.url)}
			title={`Open issue ${issue.number}`}>
			#{issue.number}
			{closed ? ' closed' : ''}
		</button>
	);
}

function ErrorsBody({
	d,
	filed,
}: {
	d: ErrorDigest;
	filed: Map<string, TriageIssue> | null;
}) {
	const now = Date.now();
	return (
		<>
			<div className="dash-figures">
				{errorFigures(d, now).map((f) => (
					<Figure key={f.label} value={f.value} label={f.label} />
				))}
			</div>
			{d.groups.length > 0 && (
				<div className="dash-list">
					<span className="dash-list__title">Busiest</span>
					{d.groups.slice(0, 8).map((g) => (
						<div
							key={`${g.pod_namespace}/${g.service}/${g.signature}`}
							className="dash-list__row"
							title={g.sample}>
							<span className="dash-list__name">
								{g.service || g.pod_namespace}: {g.signature}
							</span>
							<span
								className="dash-list__why"
								data-health={isNewGroup(g, d.minutes, now) ? 'bad' : 'warn'}>
								{isNewGroup(g, d.minutes, now) ? 'new, ' : ''}
								{g.cnt}, last {ago(g.last_seen, now)}
							</span>
							<IssueLink
								issue={filed?.get(triageKey(g))}
								read={filed !== null}
							/>
						</div>
					))}
				</div>
			)}
		</>
	);
}

function AlertsCard() {
	const alerts = usePollAlerts();
	const firing = useStore(alerts.firing.$data);
	const failure = useStore(alerts.firing.$failure);
	const recent = useStore(alerts.recent.$data);
	const watched = useAlertsWatched();
	const read = alertsCardStatus(firing, failure, navigator.onLine);
	const signInWaits = useAuthStore((s) => s.waiting);
	useOnReconnect(() => void alerts.refresh());
	const waiting = signInWaits && !firing && failure?.http == null;
	const status = waiting
		? 'waiting'
		: read === 'ok' && watched === false
			? 'unwatched'
			: read;
	// A stopped feed still has a past worth showing under its Unavailable.
	const data = waiting ? null : (firing ?? recent);
	return (
		<Card
			title="Alerts"
			href="https://kbve.com/dashboard/grafana/"
			state={{ status, data }}
			wide>
			<Alerts title={null} />
		</Card>
	);
}

function RowsTelemetryCard() {
	const rows = usePollRowsTelemetry();
	const requests = useStore(rows.requests.$data);
	const failure = useStore(rows.requests.$failure);
	const others = [
		useStore(rows.statuses.$data),
		useStore(rows.endpoints.$data),
		useStore(rows.errors.$data),
	];
	const signInWaits = useAuthStore((s) => s.waiting);
	useOnReconnect(() => void rows.refresh());
	const waiting =
		signInWaits && failure?.http == null && (failure !== null || !requests);
	const status = waiting
		? 'waiting'
		: rowsCardStatus(requests, failure, navigator.onLine);
	const read = [requests, ...others].some((d) => d !== null);
	// A new range has no figures yet; the range buttons must outlast that.
	const answered = useRef(false);
	answered.current ||= read;
	const shown = status !== 'denied' && (waiting ? read : answered.current);
	return (
		<Card
			title="ROWS Telemetry"
			href="https://kbve.com/dashboard/gameops/rows/"
			state={{ status, data: shown ? rows : null }}
			wide>
			<RowsTelemetry title={null} />
		</Card>
	);
}

/** The feeds change once a week. */
const FEED_POLL_MS = 30 * 60_000;

export function DashboardView() {
	const signedIn = useAuthStore((s) => s.session !== null);
	if (!signedIn)
		return (
			<div className="view-column">
				<p className="dash-card__note">
					Sign in from the sidebar to see kbve.com's dashboard here.
				</p>
			</div>
		);
	return (
		<DashProvider get={dashGet}>
			<Dashboard />
		</DashProvider>
	);
}

function Dashboard() {
	const cluster = useDashCard(fetchClusterOverview, clusterStatus, true);
	const argo = useDashCard(fetchDeployments, deploymentsStatus, true);
	const logs = useDashCard(fetchLogSummary, logsStatus, true);
	const errors = useDashCard(fetchErrorGroups, errorsStatus, true);
	const frontend = useDashCard(
		fetchTelemetrySummary,
		telemetryStatus,
		true,
		metricsGet,
	);
	const security = useDashCard(
		fetchSecuritySummary,
		securityStatus,
		true,
		feedGet,
		FEED_POLL_MS,
	);
	const releases = useDashCard(
		fetchReleasesSummary,
		releasesStatus,
		true,
		feedGet,
		FEED_POLL_MS,
	);
	const alerts = useAlerts();
	const rows = useRowsTelemetry();
	const triage = useTriageIssues();
	const [busy, setBusy] = useState(false);

	const reload = async () => {
		setBusy(true);
		await Promise.all([
			cluster.reload(),
			argo.reload(),
			logs.reload(),
			frontend.reload(),
			security.reload(),
			releases.reload(),
			alerts.refresh(),
			rows.refresh(),
			errors.reload(),
			triage.reload(),
		]);
		setBusy(false);
	};

	return (
		<div className="view-column">
			<div className="dash-bar">
				<p className="dash-card__note">
					From kbve.com, every two minutes; alerts and ROWS every 30
					seconds. Security and Releases are scanned weekly.
				</p>
				<button
					type="button"
					className="ui-btn ui-btn--quiet"
					onClick={() => void reload()}
					disabled={busy}
					aria-label="Refresh the dashboard">
					<RefreshCw className={busy ? 'h-4 w-4 animate-spin' : 'h-4 w-4'} />
				</button>
			</div>
			<div className="dash-grid">
				<Card
					title={CARD_FACES.grafana.title}
					href="https://kbve.com/dashboard/portal/"
					state={cluster.state}>
					{cluster.state.data && <ClusterBody o={cluster.state.data} />}
				</Card>
				<Card
					title={CARD_FACES.argo.title}
					href="https://kbve.com/dashboard/argo/"
					state={argo.state}>
					{argo.state.data && <DeploymentsBody d={argo.state.data} />}
				</Card>
				<Card
					title={CARD_FACES.clickhouse.title}
					href="https://kbve.com/dashboard/clickhouse/"
					state={logs.state}>
					<Figures view={cardView('clickhouse', 'ok', logs.state.data)} />
				</Card>
				<Card
					title="Errors"
					href="https://kbve.com/dashboard/clickhouse/"
					state={errors.state}>
					{errors.state.data && (
						<ErrorsBody d={errors.state.data} filed={triage.filed} />
					)}
				</Card>
				<Card
					title={CARD_FACES.telemetry.title}
					href="https://kbve.com/dashboard/telemetry/"
					state={frontend.state}>
					<Figures view={cardView('telemetry', 'ok', frontend.state.data)} />
				</Card>
				<Card
					title={CARD_FACES.security.title}
					href="https://kbve.com/dashboard/security/"
					state={security.state}>
					{security.state.data && (
						<FeedBody
							view={cardView('security', 'ok', security.state.data)}
							at={security.state.data.generated_at}
						/>
					)}
				</Card>
				<Card
					title={CARD_FACES.releases.title}
					href="https://kbve.com/dashboard/releases/"
					state={releases.state}>
					{releases.state.data && (
						<FeedBody
							view={cardView('releases', 'ok', releases.state.data)}
							at={releases.state.data.generated_at}
						/>
					)}
				</Card>
				<AlertsCard />
				<RowsTelemetryCard />
			</div>
		</div>
	);
}
