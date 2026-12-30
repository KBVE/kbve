import { useCallback, useEffect, useState } from 'react';
import { safeImageUrl } from '@/lib/servers';
import {
	listingHref,
	loadMe,
	REPORT_REASONS,
	staffDismiss,
	staffFeature,
	staffQueue,
	staffSetStatus,
	type QueueItem,
	type Reply,
} from '@/lib/servers/ownerApi';
import { requestSignIn } from '@/lib/navAuth';
import { toast } from '@/lib/toast';
import { DbSkeleton } from './DbSkeleton';
import { StaffVanity } from './StaffVanity';

const STATUS: Record<number, string> = {
	1: 'Live',
	2: 'Pending',
	3: 'Hidden',
	4: 'Banned',
};

type Load = 'loading' | 'anon' | 'refused' | 'unavailable' | QueueItem[];

function Item({ item, onDone }: { item: QueueItem; onDone: () => void }) {
	const [note, setNote] = useState('');
	const [busy, setBusy] = useState(false);
	const icon = safeImageUrl(item.icon_url);
	const noteId = `st-note-${item.listing_id}`;

	const act = useCallback(
		async (run: () => Promise<Reply>, refresh = true) => {
			setBusy(true);
			const res = await run();
			setBusy(false);
			toast(
				`${item.name}: ${res.message ?? (res.success ? 'Done.' : 'That did not work.')}`,
				res.success ? 'success' : 'error',
			);
			if (res.success && refresh) onDone();
		},
		[item.name, onDone],
	);

	const status = (s: number) => () =>
		act(() => staffSetStatus(item.listing_id, s, note.trim()));

	const ban = () => {
		if (
			window.confirm(`Ban ${item.name}? It leaves every list for good.`)
		) {
			void status(4)();
		}
	};

	return (
		<li className="db-item" data-st-item={item.listing_id}>
			<div className="db-row">
				<span className="db-icon">
					{icon ? <img src={icon} alt="" /> : item.name.charAt(0)}
				</span>
				<div className="db-text">
					<div className="db-name-line">
						<a className="db-name" href={listingHref(item)}>
							{item.name}
						</a>
						<span className="db-status db-off">{item.kind}</span>
						<span className="db-status db-wait">
							{STATUS[item.status] ?? 'Unknown'}
						</span>
					</div>
					<p className="db-summary">{item.summary}</p>
					<p className="db-meta">
						{item.open_reports > 0
							? `${item.open_reports} open report${item.open_reports === 1 ? '' : 's'}`
							: 'Waiting on approval'}
						{item.first_report &&
							` · first ${new Date(item.first_report).toLocaleDateString('en')}`}
					</p>
				</div>
			</div>
			{(item.reasons.length > 0 || item.details.length > 0) && (
				<div className="db-panel-body">
					{item.reasons.length > 0 && (
						<ul className="st-reasons" aria-label="Reasons">
							{item.reasons.map((r) => (
								<li key={r} className="db-status db-bad">
									{REPORT_REASONS[r - 1] ?? `Reason ${r}`}
								</li>
							))}
						</ul>
					)}
					{item.details.length > 0 && (
						<ul className="st-details" aria-label="Details">
							{item.details.map((d, i) => (
								<li key={i}>{d}</li>
							))}
						</ul>
					)}
				</div>
			)}
			<div className="db-panel-body">
				<div className="db-hook-row">
					<label htmlFor={noteId} className="db-sr">
						Note
					</label>
					<input
						id={noteId}
						className="db-input"
						placeholder="Note for the log (optional)"
						maxLength={500}
						value={note}
						onChange={(e) => setNote(e.target.value)}
					/>
				</div>
				<div className="db-actions st-actions">
					<button
						type="button"
						className="db-btn db-btn-small db-btn-primary"
						disabled={busy}
						onClick={status(1)}>
						Approve
					</button>
					<button
						type="button"
						className="db-btn db-btn-small"
						disabled={busy}
						onClick={status(3)}>
						Hide
					</button>
					<button
						type="button"
						className="db-btn db-btn-small st-danger"
						disabled={busy}
						onClick={ban}>
						Ban
					</button>
					{item.open_reports > 0 && (
						<button
							type="button"
							className="db-btn db-btn-small"
							disabled={busy}
							onClick={() =>
								void act(() => staffDismiss(item.listing_id))
							}>
							Dismiss reports
						</button>
					)}
					<button
						type="button"
						className="db-btn db-btn-small"
						disabled={busy}
						onClick={() =>
							void act(
								() => staffFeature(item.listing_id, 7),
								false,
							)
						}>
						Feature 7d
					</button>
					<button
						type="button"
						className="db-btn db-btn-small"
						disabled={busy}
						onClick={() =>
							void act(
								() => staffFeature(item.listing_id, 30),
								false,
							)
						}>
						Feature 30d
					</button>
					<button
						type="button"
						className="db-btn db-btn-small"
						disabled={busy}
						onClick={() =>
							void act(
								() => staffFeature(item.listing_id, null),
								false,
							)
						}>
						Unfeature
					</button>
				</div>
			</div>
		</li>
	);
}

export function ReactStaff() {
	const [state, setState] = useState<Load>('loading');

	const load = useCallback(async () => {
		const me = await loadMe();
		if (me === 'anon') return setState('anon');
		if (me === 'unavailable') return setState('unavailable');
		if (!me.staff) return setState('refused');
		setState(await staffQueue());
	}, []);

	useEffect(() => {
		void load();
	}, [load]);

	const refresh = useCallback(() => void load(), [load]);

	if (state === 'loading') return <DbSkeleton />;
	if (state === 'anon') {
		return (
			<div className="db-panel">
				<h2>Staff only.</h2>
				<p>Sign in with a staff account.</p>
				<button
					type="button"
					className="db-btn db-btn-primary"
					onClick={requestSignIn}>
					Sign in
				</button>
			</div>
		);
	}
	if (state === 'refused') {
		return (
			<div className="db-panel">
				<h2>Staff only.</h2>
			</div>
		);
	}
	return (
		<>
			<Queue state={state} refresh={refresh} />
			<StaffVanity />
		</>
	);
}

function Queue({
	state,
	refresh,
}: {
	state: QueueItem[] | 'unavailable';
	refresh: () => void;
}) {
	if (state === 'unavailable') {
		return (
			<div className="db-panel">
				<h2>The queue is not available yet</h2>
				<button type="button" className="db-btn" onClick={refresh}>
					Try again
				</button>
			</div>
		);
	}
	if (state.length === 0) {
		return (
			<div className="db-panel">
				<h2>Nothing waiting</h2>
				<p>No open reports and no bots waiting on approval.</p>
			</div>
		);
	}
	return (
		<ul className="db-list">
			{state.map((item) => (
				<Item key={item.listing_id} item={item} onDone={refresh} />
			))}
		</ul>
	);
}
