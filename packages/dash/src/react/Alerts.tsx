import { useEffect, useState, type ReactNode } from 'react';
import { useStore } from '@nanostores/react';
import { Activity, AlertTriangle, Bell, Loader2, RefreshCw } from 'lucide-react';
import {
	Bar,
	BarChart,
	CartesianGrid,
	Cell,
	LabelList,
	ResponsiveContainer,
	Tooltip,
	XAxis,
	YAxis,
} from 'recharts';
import {
	ALERTS_POLL_MS,
	ALERTS_RANGES,
	ALERTS_RANGE_KEYS,
	formatRelative,
	severityTone,
	type AlertsPanel,
	type AlertsStore,
} from '../alerts';
import { useAlerts } from './provider';

/** Reads the alerts now and every 30 seconds while the page is on screen. */
export function usePollAlerts(): AlertsStore {
	const alerts = useAlerts();
	const range = useStore(alerts.$range);
	useEffect(() => {
		void alerts.fetchAll(range);
		const id = window.setInterval(() => {
			if (document.visibilityState === 'visible') void alerts.fetchAll(range);
		}, ALERTS_POLL_MS);
		return () => window.clearInterval(id);
	}, [alerts, range]);
	return alerts;
}

function usePanel<T>(panel: AlertsPanel<T>) {
	const rows = useStore(panel.$data);
	const status = useStore(panel.$status);
	const failure = useStore(panel.$failure);
	return {
		rows,
		loading: status === 'loading',
		/** What stands in for the rows; `none` only once an answer says so. */
		empty: (none: string) => (failure ? 'Unavailable' : rows ? none : 'Loading…'),
	};
}

function Panel({
	icon,
	title,
	loading,
	children,
}: {
	icon: ReactNode;
	title: string;
	loading: boolean;
	children: ReactNode;
}) {
	return (
		<div className="dash-alerts__panel" aria-busy={loading}>
			<div className="dash-alerts__head">
				{icon}
				<span>{title}</span>
				{loading && <Loader2 className="dash-alerts__icon dash-alerts__spin" data-tone="muted" />}
			</div>
			{children}
		</div>
	);
}

const TOOLTIP_TEXT = { color: 'var(--ui-ink)' };
const TOOLTIP = {
	...TOOLTIP_TEXT,
	background: 'var(--ui-paper-2)',
	border: '1px solid var(--ui-rule)',
	borderRadius: '8px',
	fontSize: '0.75rem',
};

const capital = (v: string) => (v ? v.charAt(0).toUpperCase() + v.slice(1) : v);

/** The alerts Alertmanager has sent; the caller polls with `usePollAlerts`. */
export function Alerts({ title = 'Alerts' }: { title?: string | null }) {
	const alerts = useAlerts();
	const range = useStore(alerts.$range);
	const firing = usePanel(alerts.firing);
	const recent = usePanel(alerts.recent);
	const severity = usePanel(alerts.severity);
	const top = usePanel(alerts.top);
	const [refreshing, setRefreshing] = useState(false);

	const onRefresh = async () => {
		setRefreshing(true);
		await alerts.refresh();
		setRefreshing(false);
	};

	return (
		<div className="dash-alerts">
			<div className="dash-alerts__bar">
				<div className="dash-alerts__title">
					{title && (
						<>
							<Bell className="dash-alerts__icon" data-tone="warn" />
							<span>{title}</span>
						</>
					)}
					<span className="dash-alerts__source">
						(Alertmanager → ClickHouse · 30s poll · 30d retention)
					</span>
				</div>
				<div className="dash-alerts__controls">
					<div className="dash-alerts__ranges" role="group" aria-label="Time range">
						{ALERTS_RANGE_KEYS.map((r) => (
							<button
								key={r}
								type="button"
								className="dash-alerts__range"
								aria-pressed={r === range}
								onClick={() => alerts.$range.set(r)}>
								{ALERTS_RANGES[r].label}
							</button>
						))}
					</div>
					<button
						type="button"
						className="dash-alerts__refresh"
						aria-label="Refresh the alerts"
						onClick={() => void onRefresh()}
						disabled={refreshing}>
						<RefreshCw className={`dash-alerts__icon${refreshing ? ' dash-alerts__spin' : ''}`} />
					</button>
				</div>
			</div>

			<Panel
				icon={<AlertTriangle className="dash-alerts__icon" data-tone="bad" />}
				title="Currently firing"
				loading={firing.loading}>
				{firing.rows?.length ? (
					<div className="dash-alerts__scroll" data-size="firing">
						<table className="dash-alerts__table">
							<thead data-sticky>
								<tr>
									<th>Severity</th>
									<th>Alert</th>
									<th>Namespace</th>
									<th>Service</th>
									<th>Summary</th>
									<th>Started</th>
								</tr>
							</thead>
							<tbody>
								{firing.rows.map((a) => (
									<tr key={a.fingerprint}>
										<td data-severity={severityTone(a.severity)}>● {a.severity || '—'}</td>
										<td data-mono>{a.alertname}</td>
										<td data-mono data-tone="muted">
											{a.namespace || '—'}
										</td>
										<td data-mono data-tone="muted">
											{a.service || '—'}
										</td>
										<td>{a.summary || '—'}</td>
										<td data-tone="muted">{formatRelative(a.starts_at)}</td>
									</tr>
								))}
							</tbody>
						</table>
					</div>
				) : (
					<div className="dash-alerts__empty" data-size="firing">
						{firing.empty('✓ No alerts firing in window')}
					</div>
				)}
			</Panel>

			<div className="dash-alerts__pair">
				<Panel
					icon={<Activity className="dash-alerts__icon" data-tone="warn" />}
					title="By severity"
					loading={severity.loading}>
					{severity.rows?.length ? (
						<ResponsiveContainer width="100%" height={240}>
							<BarChart
								data={severity.rows}
								margin={{ top: 24, right: 12, left: 0, bottom: 4 }}
								barCategoryGap="25%">
								<CartesianGrid strokeDasharray="3 3" vertical={false} />
								<XAxis
									dataKey="severity"
									tick={{ fontSize: 12, fontWeight: 600 }}
									tickFormatter={capital}
									tickLine={false}
								/>
								<YAxis
									allowDecimals={false}
									tick={{ fontSize: 11 }}
									axisLine={false}
									tickLine={false}
									width={32}
								/>
								<Tooltip
									contentStyle={TOOLTIP}
									itemStyle={TOOLTIP_TEXT}
									labelStyle={TOOLTIP_TEXT}
									cursor={{ fill: 'color-mix(in srgb, var(--ui-muted) 18%, transparent)' }}
								/>
								<Bar dataKey="firing_events" radius={[4, 4, 0, 0]} maxBarSize={72}>
									{severity.rows.map((s) => (
										<Cell
											key={s.severity}
											className="dash-alerts__fill"
											data-severity={severityTone(s.severity)}
										/>
									))}
									<LabelList
										dataKey="firing_events"
										position="top"
										fontSize={12}
										fontWeight={700}
									/>
								</Bar>
							</BarChart>
						</ResponsiveContainer>
					) : (
						<div className="dash-alerts__empty" data-size="chart">
							{severity.empty('No data')}
						</div>
					)}
				</Panel>

				<Panel
					icon={<Bell className="dash-alerts__icon" data-tone="info" />}
					title="Top alertnames"
					loading={top.loading}>
					{top.rows?.length ? (
						<div className="dash-alerts__scroll" data-size="top">
							<table className="dash-alerts__table">
								<thead>
									<tr>
										<th>Alert</th>
										<th data-num>Instances</th>
										<th data-num>Events</th>
										<th data-num>Firing</th>
									</tr>
								</thead>
								<tbody>
									{top.rows.map((t) => (
										<tr key={t.alertname}>
											<td data-mono>{t.alertname}</td>
											<td data-num>{t.distinct_instances}</td>
											<td data-num data-tone="muted">
												{t.total_events}
											</td>
											<td data-num data-tone="warn">
												{t.firing_events}
											</td>
										</tr>
									))}
								</tbody>
							</table>
						</div>
					) : (
						<div className="dash-alerts__empty" data-size="top">
							{top.empty('No data')}
						</div>
					)}
				</Panel>
			</div>

			<Panel
				icon={<Activity className="dash-alerts__icon" data-tone="muted" />}
				title="Recent timeline"
				loading={recent.loading}>
				{recent.rows?.length ? (
					<div className="dash-alerts__scroll" data-size="recent">
						<table className="dash-alerts__table">
							<thead data-sticky>
								<tr>
									<th>Time</th>
									<th>Status</th>
									<th>Severity</th>
									<th>Alert</th>
									<th>Namespace</th>
									<th>Source</th>
									<th>Summary</th>
								</tr>
							</thead>
							<tbody>
								{recent.rows.map((a, i) => (
									<tr key={`${a.fingerprint}-${a.timestamp}-${i}`}>
										<td data-mono data-tone="muted">
											{formatRelative(a.timestamp)}
										</td>
										<td data-tone={a.status === 'firing' ? 'bad' : 'ok'}>{a.status}</td>
										<td data-severity={severityTone(a.severity)}>{a.severity || '—'}</td>
										<td data-mono>{a.alertname}</td>
										<td data-mono data-tone="muted">
											{a.namespace || '—'}
										</td>
										<td data-tone="faint">{a.source}</td>
										<td data-tone="soft">{a.summary || '—'}</td>
									</tr>
								))}
							</tbody>
						</table>
					</div>
				) : (
					<div className="dash-alerts__empty" data-size="recent">
						{recent.empty('No alert events in window')}
					</div>
				)}
			</Panel>
		</div>
	);
}
