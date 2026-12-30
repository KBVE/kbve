import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { openUrl } from '@tauri-apps/plugin-opener';
import { commands, type WorkflowItem, type WorkflowKind } from '@/bindings';
import { DEFAULT_REPO } from '@/lib/forge';
import { loadActiveRepo } from '@/lib/forgeCache';
import { HOLD_LABEL } from '@/lib/agentRefs';
import { useTicketsTouched } from '@/hooks/useTicketsTouched';
import { useDevOpsStore } from '@/stores/devopsStore';
import { mrNumber } from '@/lib/workflows';

const POLL_MS = 30_000;
const HELD_POLL_MS = 2 * 60_000;

type WaitingItem = Omit<WorkflowItem, 'kind'> & {
	kind: WorkflowKind | 'HeldTicket' | 'HeldMr';
	ticket?: { repo: string; number: number };
};

const GROUPS: { kind: WaitingItem['kind']; title: string }[] = [
	{ kind: 'ProductionSql', title: 'Production SQL to merge' },
	{ kind: 'HeldTicket', title: 'Tickets to approve' },
	{ kind: 'HeldMr', title: 'Merge requests held for you' },
	{ kind: 'ReviewLimit', title: 'Review limit reached' },
	{ kind: 'TakenOver', title: 'Taken over, still not clean' },
	{ kind: 'TakeoverUnderway', title: 'Takeover asked of the master' },
	{ kind: 'Permission', title: 'Asking for permission' },
	{ kind: 'OwnerNote', title: 'Notes from the master' },
];

/** A takeover with a session is shown under At work, not here. */
function shown(items: readonly WaitingItem[]): WaitingItem[] {
	return items.filter((i) => !(i.kind === 'TakeoverUnderway' && i.session));
}

/** An MR already listed for another reason is not listed again as held. */
function withHeld(items: WaitingItem[], held: WaitingItem[]): WaitingItem[] {
	const listed = new Set(
		items.filter((i) => i.url).map((i) => i.title.split(' ', 1)[0]),
	);
	return [
		...items,
		...held.filter(
			(h) => h.kind !== 'HeldMr' || !listed.has(h.title.split(' ', 1)[0]),
		),
	];
}

function age(at: number | null): string {
	if (!at) return '';
	const mins = Math.max(0, Math.round((Date.now() / 1000 - at) / 60));
	if (mins < 60) return `${mins}m ago`;
	const hours = Math.round(mins / 60);
	return hours < 48 ? `${hours}h ago` : `${Math.round(hours / 24)}d ago`;
}

function useWorkflows() {
	const [items, setItems] = useState<WorkflowItem[] | null>(null);
	const [error, setError] = useState<string | null>(null);

	const refresh = useCallback(async () => {
		const repo = (await loadActiveRepo()) ?? DEFAULT_REPO;
		const result = await commands.devopsWorkflows(repo);
		if (result.status === 'error') setError(result.error);
		else {
			setError(null);
			setItems(result.data);
		}
	}, []);

	useEffect(() => {
		void refresh();
		const timer = setInterval(() => void refresh(), POLL_MS);
		return () => clearInterval(timer);
	}, [refresh]);

	return { items, error, refresh, setItems };
}

const seconds = (iso: string) => {
	const ms = new Date(iso).getTime();
	return Number.isNaN(ms) ? null : ms / 1000;
};

/** Issues and MRs under hold::owner, which every agent leaves alone. */
function useHeld() {
	const [held, setHeld] = useState<WaitingItem[] | null>(null);
	const [error, setError] = useState<string | null>(null);
	const generation = useRef(0);

	const refresh = useCallback(async () => {
		const gen = ++generation.current;
		const repo = (await loadActiveRepo()) ?? DEFAULT_REPO;
		const [issues, mrs] = await Promise.all([
			commands.listGithubIssues(repo, 'open', [HOLD_LABEL], 50),
			commands.listGithubPrs(repo, 'open', null, 100),
		]);
		if (gen !== generation.current) return;
		if (issues.status === 'error') return setError(issues.error);
		if (mrs.status === 'error') return setError(mrs.error);
		setError(null);
		setHeld([
			...issues.data.map(
				(i): WaitingItem => ({
					id: `held:${repo}#${i.number}`,
					kind: 'HeldTicket',
					title: `#${i.number} ${i.title}`,
					detail: 'No worker starts it until you approve it.',
					url: i.url,
					ticket: { repo, number: i.number },
					session: null,
					at: seconds(i.created_at),
				}),
			),
			...mrs.data
				.filter((m) => m.labels.includes(HOLD_LABEL))
				.map(
					(m): WaitingItem => ({
						id: `held:${repo}!${m.number}`,
						kind: 'HeldMr',
						title: `!${m.number} ${m.title}`,
						detail: `Not merged while it carries ${HOLD_LABEL}.`,
						url: m.url,
						session: null,
						at: seconds(m.created_at),
					}),
				),
		]);
	}, []);

	useEffect(() => {
		void refresh();
		const timer = setInterval(() => void refresh(), HELD_POLL_MS);
		return () => clearInterval(timer);
	}, [refresh]);

	const drop = (id: string) =>
		setHeld((all) => all?.filter((i) => i.id !== id) ?? null);

	return { held, error, refresh, drop };
}

export function WorkflowsPanel() {
	const { t } = useTranslation();
	const { items, error, refresh, setItems } = useWorkflows();
	const held = useHeld();
	useTicketsTouched(held.refresh);
	const touchTickets = useDevOpsStore((s) => s.touchTickets);
	const openSession = useDevOpsStore((s) => s.setOpenSession);

	const [asked, setAsked] = useState<Record<string, string>>({});

	const takeOver = async (item: WaitingItem) => {
		const iid = mrNumber(item.id);
		if (iid === null) return;
		setAsked((a) => ({ ...a, [item.id]: 'Asking the master…' }));
		const result = await commands.devopsRequestTakeover(iid);
		if (result.status === 'error') {
			setAsked((a) => ({ ...a, [item.id]: result.error }));
		}
		await refresh();
	};

	const [approving, setApproving] = useState<ReadonlySet<string>>(new Set());

	const approve = async ({ id, ticket }: WaitingItem) => {
		if (!ticket || approving.has(id)) return;
		setApproving((a) => new Set(a).add(id));
		setAsked(({ [id]: _, ...rest }) => rest);
		try {
			const result = await commands.devopsApproveTicket(
				ticket.repo,
				ticket.number,
			);
			if (result.status === 'error') throw new Error(result.error);
			held.drop(id);
		} catch (err) {
			const why = err instanceof Error ? err.message : String(err);
			setAsked((a) => ({ ...a, [id]: why }));
		} finally {
			setApproving((a) => new Set([...a].filter((other) => other !== id)));
			touchTickets();
		}
	};

	const dismiss = async (id: string) => {
		setItems((all) => all?.filter((i) => i.id !== id) ?? null);
		await commands.devopsDismissWorkflow(id);
	};

	const list =
		items === null || (held.held === null && !held.error)
			? null
			: withHeld(shown(items), held.held ?? []);
	const waiting =
		list?.filter((i) => i.kind !== 'TakeoverUnderway').length ?? 0;

	return (
		<section className="workflows" aria-labelledby="waiting-on-you">
			<div className="workflows__head">
				<h2 id="waiting-on-you" className="text-section">
					{t('devops.board.waitingOnYou')}{' '}
					<span className="text-mid-gray">{waiting}</span>
				</h2>
				<button
					type="button"
					className="ui-btn"
					onClick={() => void Promise.all([refresh(), held.refresh()])}>
					Refresh
				</button>
			</div>
			{error && <p className="workflows__error">{error}</p>}
			{held.error && <p className="workflows__error">{held.error}</p>}
			{list === null ? (
				<p className="workflows__empty">Loading…</p>
			) : list.length === 0 ? (
				!held.error && (
					<p className="workflows__empty">
						Nothing waits on you: no held ticket, review limit, prompt or note
						from the master.
					</p>
				)
			) : (
				GROUPS.map((g) => {
					const group = list.filter((i) => i.kind === g.kind);
					if (group.length === 0) return null;
					return (
						<div key={g.kind} className="workflows__group">
							<h3 className="workflows__title">{g.title}</h3>
							<ul className="workflows__list">
								{group.map((item) => (
									<li key={item.id} className="workflows__item">
										<div className="workflows__text">
											<span className="workflows__name">{item.title}</span>
											<span className="workflows__detail">{item.detail}</span>
											{asked[item.id] && (
												<span className="workflows__detail" role="status">
													{asked[item.id]}
												</span>
											)}
										</div>
										<span className="workflows__age">{age(item.at)}</span>
										<div className="workflows__actions">
											{item.kind === 'ReviewLimit' && (
												<button
													type="button"
													className="ui-btn ui-btn--primary"
													disabled={item.id in asked}
													onClick={() => void takeOver(item)}>
													Take over
												</button>
											)}
											{item.ticket && (
												<button
													type="button"
													className="ui-btn ui-btn--primary"
													disabled={approving.has(item.id)}
													onClick={() => void approve(item)}>
													{approving.has(item.id) ? 'Approving…' : 'Approve'}
												</button>
											)}
											{item.session && (
												<button
													type="button"
													className="ui-btn ui-btn--primary"
													onClick={() => openSession(item.session)}>
													Open session
												</button>
											)}
											{item.url && (
												<button
													type="button"
													className="ui-btn"
													onClick={() => void openUrl(item.url as string)}>
													{item.kind === 'HeldTicket' ? 'Open ticket' : 'Open MR'}
												</button>
											)}
											{item.kind === 'OwnerNote' && (
												<button
													type="button"
													className="ui-btn ui-btn--quiet"
													onClick={() => void dismiss(item.id)}>
													Dismiss
												</button>
											)}
										</div>
									</li>
								))}
							</ul>
						</div>
					);
				})
			)}
		</section>
	);
}
