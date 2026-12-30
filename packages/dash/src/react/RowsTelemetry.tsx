import { useEffect, useState, type ReactNode } from 'react';
import { useStore } from '@nanostores/react';
import { Activity, AlertCircle, Layers, Loader2, RefreshCw, TrendingUp } from 'lucide-react';
import {
	Area,
	AreaChart,
	Bar,
	BarChart,
	CartesianGrid,
	Cell,
	ResponsiveContainer,
	Tooltip,
	XAxis,
	YAxis,
} from 'recharts';
import { clickhouseTime } from '../errors';
import {
	ROWS_POLL_MS,
	ROWS_RANGES,
	ROWS_RANGE_KEYS,
	formatBucketTick,
	httpTone,
	type RowsPanel,
	type RowsTelemetryStore,
} from '../rowsTelemetry';
import { useRowsTelemetry } from './provider';

/** Reads the requests now and every 30 seconds while the page is on screen. */
export function usePollRowsTelemetry(): RowsTelemetryStore {
	const rows = useRowsTelemetry();
	const range = useStore(rows.$range);
	useEffect(() => {
		void rows.fetchAll(range);
		const id = window.setInterval(() => {
			if (document.visibilityState === 'visible') void rows.fetchAll(range);
		}, ROWS_POLL_MS);
		return () => window.clearInterval(id);
	}, [rows, range]);
	return rows;
}

function usePanel<T>(panel: RowsPanel<T>) {
	const rows = useStore(panel.$data);
	const status = useStore(panel.$status);
	const failure = useStore(panel.$failure);
	return {
		rows,
		loading: status === 'loading',
		failed: status === 'error',
		/** What stands in for the rows; `none` only once an answer says so. */
		empty: (none: string) => (failure ? 'Could not load' : rows ? none : 'Loading…'),
	};
}

function Panel({
	icon,
	title,
	of,
	children,
}: {
	icon: ReactNode;
	title: string;
	of: { rows: unknown[] | null; loading: boolean; failed: boolean };
	children: ReactNode;
}) {
	return (
		<div className="dash-rows__panel" aria-busy={of.loading}>
			<div className="dash-rows__head">
				<div className="dash-rows__title">
					{icon}
					<span>{title}</span>
				</div>
				{of.loading && <Loader2 className="dash-rows__icon dash-rows__spin" data-tone="other" />}
				{of.failed && (
					<span className="dash-rows__failed">
						{!!of.rows?.length && 'Could not refresh'}
						<AlertCircle className="dash-rows__icon" />
					</span>
				)}
			</div>
			{children}
		</div>
	);
}

const TICK = { fontSize: 10, fill: 'var(--dash-tick, var(--ui-muted))' };
const GRID = { stroke: 'var(--dash-grid, var(--ui-rule))', strokeDasharray: '3 3' };
const TOOLTIP_TEXT = { color: 'var(--ui-ink)' };
const TOOLTIP = {
	...TOOLTIP_TEXT,
	background: 'var(--ui-paper-2)',
	border: '1px solid var(--ui-rule)',
	borderRadius: '8px',
	fontSize: '0.75rem',
};

const NO_REQUESTS = 'No requests traced in this window';

/** The game API's requests as traced into ClickHouse; the caller polls with `usePollRowsTelemetry`. */
export function RowsTelemetry({ title = 'ROWS Telemetry' }: { title?: string | null }) {
	const store = useRowsTelemetry();
	const range = useStore(store.$range);
	const requests = usePanel(store.requests);
	const statuses = usePanel(store.statuses);
	const endpoints = usePanel(store.endpoints);
	const errors = usePanel(store.errors);
	const [refreshing, setRefreshing] = useState(false);

	const onRefresh = async () => {
		setRefreshing(true);
		await store.refresh();
		setRefreshing(false);
	};

	return (
		<div className="dash-rows">
			<div className="dash-rows__bar">
				<div className="dash-rows__title">
					{title && (
						<>
							<Activity className="dash-rows__icon" data-tone="ok" />
							<span>{title}</span>
						</>
					)}
					<span className="dash-rows__source">(via ClickHouse aggregates · 30s poll)</span>
				</div>
				<div className="dash-rows__controls">
					<div className="dash-rows__ranges" role="group" aria-label="Time range">
						{ROWS_RANGE_KEYS.map((r) => (
							<button
								key={r}
								type="button"
								className="dash-rows__range"
								aria-pressed={r === range}
								onClick={() => store.$range.set(r)}>
								{ROWS_RANGES[r].label}
							</button>
						))}
					</div>
					<button
						type="button"
						className="dash-rows__refresh"
						aria-label="Refresh ROWS telemetry"
						onClick={() => void onRefresh()}
						disabled={refreshing}>
						<RefreshCw className={`dash-rows__icon${refreshing ? ' dash-rows__spin' : ''}`} />
					</button>
				</div>
			</div>

			<div className="dash-rows__pair">
				<Panel
					icon={<TrendingUp className="dash-rows__icon" data-tone="ok" />}
					title="Request rate"
					of={requests}>
					{requests.rows?.length ? (
						<ResponsiveContainer width="100%" height={180}>
							<AreaChart data={requests.rows}>
								<defs>
									<linearGradient id="dash-rows-fill" x1="0" y1="0" x2="0" y2="1">
										<stop offset="0%" stopColor="var(--ui-ok)" stopOpacity={0.4} />
										<stop offset="100%" stopColor="var(--ui-ok)" stopOpacity={0} />
									</linearGradient>
								</defs>
								<CartesianGrid {...GRID} />
								<XAxis dataKey="bucket" tickFormatter={formatBucketTick} tick={TICK} />
								<YAxis tick={TICK} />
								<Tooltip
									contentStyle={TOOLTIP}
									itemStyle={TOOLTIP_TEXT}
									labelStyle={TOOLTIP_TEXT}
									labelFormatter={(v) => new Date(clickhouseTime(String(v))).toLocaleString()}
								/>
								<Area type="monotone" dataKey="reqs" stroke="var(--ui-ok)" fill="url(#dash-rows-fill)" />
							</AreaChart>
						</ResponsiveContainer>
					) : (
						<div className="dash-rows__empty" data-size="chart">
							{requests.empty(NO_REQUESTS)}
						</div>
					)}
				</Panel>

				<Panel
					icon={<Layers className="dash-rows__icon" data-tone="warn" />}
					title="Status code distribution"
					of={statuses}>
					{statuses.rows?.length ? (
						<ResponsiveContainer width="100%" height={180}>
							<BarChart data={statuses.rows}>
								<CartesianGrid {...GRID} />
								<XAxis dataKey="status" tick={TICK} />
								<YAxis tick={TICK} />
								<Tooltip contentStyle={TOOLTIP} itemStyle={TOOLTIP_TEXT} labelStyle={TOOLTIP_TEXT} />
								<Bar dataKey="n">
									{statuses.rows.map((s) => (
										<Cell key={s.status} className="dash-rows__fill" data-tone={httpTone(s.status)} />
									))}
								</Bar>
							</BarChart>
						</ResponsiveContainer>
					) : (
						<div className="dash-rows__empty" data-size="chart">
							{statuses.empty(NO_REQUESTS)}
						</div>
					)}
				</Panel>
			</div>

			<Panel
				icon={<TrendingUp className="dash-rows__icon" data-tone="info" />}
				title="Top endpoints (by request count)"
				of={endpoints}>
				{endpoints.rows?.length ? (
					<div className="dash-rows__scroll">
						<table className="dash-rows__table" data-roomy>
							<thead>
								<tr>
									<th>Path</th>
									<th data-num>Reqs</th>
									<th data-num>p50 ms</th>
									<th data-num>p95 ms</th>
									<th data-num>p99 ms</th>
								</tr>
							</thead>
							<tbody>
								{endpoints.rows.map((e) => (
									<tr key={e.path}>
										<td data-mono>{e.path}</td>
										<td data-num>{e.n.toLocaleString()}</td>
										<td data-num>{e.p50}</td>
										<td data-num>{e.p95}</td>
										<td data-num>{e.p99}</td>
									</tr>
								))}
							</tbody>
						</table>
					</div>
				) : (
					<div className="dash-rows__empty">{endpoints.empty(NO_REQUESTS)}</div>
				)}
			</Panel>

			<Panel
				icon={<AlertCircle className="dash-rows__icon" data-tone="bad" />}
				title="Recent errors (status >= 400)"
				of={errors}>
				{errors.rows?.length ? (
					<div className="dash-rows__scroll" data-size="errors">
						<table className="dash-rows__table">
							<thead data-sticky>
								<tr>
									<th>Time</th>
									<th>Method</th>
									<th>Path</th>
									<th data-num>Status</th>
									<th data-num>Latency</th>
									<th>Customer</th>
								</tr>
							</thead>
							<tbody>
								{errors.rows.map((e) => (
									<tr key={e.request_id}>
										<td data-mono data-tone="other">
											{new Date(clickhouseTime(e.timestamp)).toLocaleTimeString()}
										</td>
										<td data-mono>{e.method}</td>
										<td data-mono>{e.path}</td>
										<td data-num data-mono data-tone={httpTone(e.status)}>
											{e.status}
										</td>
										<td data-num>{e.latency_ms} ms</td>
										<td data-mono data-tone="other">
											{e.customer && e.customer !== '-' ? e.customer.slice(0, 8) : '—'}
										</td>
									</tr>
								))}
							</tbody>
						</table>
					</div>
				) : (
					<div className="dash-rows__empty">
						{errors.empty(requests.rows?.length === 0 ? NO_REQUESTS : 'No errors in window')}
					</div>
				)}
			</Panel>
		</div>
	);
}
