import React, { useCallback, useEffect, useState } from 'react';
import { RefreshCcw } from 'lucide-react';
import { commands, type ProviderUsage, type UsageWindow } from '@/bindings';
import { SettingsCard } from '../../SettingsCard';

const REFRESH_MS = 60_000;

export function untilText(iso: string | null, now = Date.now()): string {
	if (!iso) return '';
	const mins = Math.round((new Date(iso).getTime() - now) / 60000);
	if (mins <= 0) return 'resets now';
	if (mins < 60) return `resets in ${mins}m`;
	const hours = Math.floor(mins / 60);
	if (hours < 48) return `resets in ${hours}h ${mins % 60}m`;
	return `resets in ${Math.round(hours / 24)} days`;
}

function agoText(iso: string | null): string {
	if (!iso) return '';
	const mins = Math.round((Date.now() - new Date(iso).getTime()) / 60000);
	if (mins < 1) return 'read just now';
	if (mins < 60) return `read ${mins}m ago`;
	return `read ${Math.round(mins / 60)}h ago`;
}

function level(used: number): string {
	if (used >= 0.9) return 'ui-meter__fill--bad';
	if (used >= 0.75) return 'ui-meter__fill--warn';
	return '';
}

const Window: React.FC<{ w: UsageWindow }> = ({ w }) => {
	const pct = Math.round(Math.min(1, Math.max(0, w.used)) * 100);
	return (
		<div className="usage-window">
			<div className="usage-window__head">
				<span className="usage-window__label">{w.label}</span>
				<span className="usage-window__pct">
					{pct}
					<span className="usage-window__unit">%</span>
				</span>
			</div>
			<div
				className="ui-meter"
				role="meter"
				aria-label={`${w.label} used`}
				aria-valuemin={0}
				aria-valuemax={100}
				aria-valuenow={pct}>
				<div
					className={`ui-meter__fill ${level(w.used)}`}
					style={{ transform: `scaleX(${pct / 100})` }}
				/>
			</div>
			{w.resets_at && (
				<span className="usage-window__reset">{untilText(w.resets_at)}</span>
			)}
		</div>
	);
};

/** How much of each coding agent's subscription limit is used, and when it resets. */
export const AgentUsage: React.FC = () => {
	const [usage, setUsage] = useState<ProviderUsage[] | null>(null);
	const [error, setError] = useState<string | null>(null);
	const [loading, setLoading] = useState(false);

	const load = useCallback(async () => {
		setLoading(true);
		const result = await commands.llmUsage();
		setLoading(false);
		if (result.status === 'ok') {
			setUsage(result.data);
			setError(null);
		} else setError(result.error);
	}, []);

	useEffect(() => {
		void load();
		const id = window.setInterval(() => void load(), REFRESH_MS);
		return () => window.clearInterval(id);
	}, [load]);

	return (
		<SettingsCard title="Coding agents">
			<div className="usage-grid">
				{usage?.map((p) => (
					<section key={p.provider} className="usage-provider">
						<header className="usage-provider__head">
							<h3 className="usage-provider__name">{p.provider}</h3>
							<span className="usage-provider__ago">{agoText(p.as_of)}</span>
						</header>
						{p.windows.length > 0 ? (
							p.windows.map((w) => <Window key={w.label} w={w} />)
						) : (
							<p className="usage-provider__note">{p.note}</p>
						)}
					</section>
				))}
				{usage === null && (
					<p className="usage-provider__note p-4">
						{error ?? 'Reading usage…'}
					</p>
				)}
				<button
					type="button"
					className="usage-refresh"
					disabled={loading}
					onClick={() => void load()}
					aria-label="Refresh usage"
					title="Refresh usage">
					<RefreshCcw
						className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`}
					/>
				</button>
			</div>
			{error && usage !== null && (
				<p className="px-4 pb-3 text-caption text-red-400">{error}</p>
			)}
		</SettingsCard>
	);
};
