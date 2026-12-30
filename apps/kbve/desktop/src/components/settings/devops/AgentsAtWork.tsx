import React, { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
	CircleDot,
	Crown,
	ExternalLink,
	GitPullRequest,
	ScanEye,
	Telescope,
} from 'lucide-react';
import { loadCached } from '@/lib/forgeCache';
import { fetchedAgo } from '@/lib/forgeCache';
import { DEFAULT_REPO } from '@/lib/forge';
import { commands, type ReviewerClaim } from '@/bindings';
import {
	isResearch,
	isReviewer,
	reviewerFor,
	stagedItems,
	workerCount,
} from '@/lib/agentRefs';
import { useWorkedRefs } from '@/hooks/useWorkedRefs';
import { useDevOpsStore } from '@/stores/devopsStore';

const MASTER = 'handy-master';
const RELOAD_MS = 30_000;

interface Titled {
	number: number;
	title: string;
	url: string;
	labels?: string[];
	head_branch?: string;
}

/** Workers on issues and MRs, then MRs that are the master's turn, above the board. */
export const AgentsAtWork: React.FC = () => {
	const { t } = useTranslation();
	const refs = useWorkedRefs();
	const sessions = useDevOpsStore((s) => s.sessions);
	const openSession = useDevOpsStore((s) => s.setOpenSession);
	const [titles, setTitles] = useState<Map<string, Titled>>(new Map());
	const [mrs, setMrs] = useState<Map<string, Titled[]>>(new Map());

	const [claims, setClaims] = useState<ReviewerClaim[]>([]);

	const repos = useMemo(
		() => [...new Set([DEFAULT_REPO, ...refs.map((r) => r.repo)])],
		[refs],
	);

	useEffect(() => {
		let live = true;
		const load = () => {
			void commands.reviewerClaims().then((r) => {
				if (live && r.status === 'ok') setClaims(r.data);
			});
			return Promise.all(
				repos.map(async (repo) => {
					const [issues, prs] = await Promise.all([
						loadCached<Titled>('issues', repo),
						loadCached<Titled>('mrs', repo),
					]);
					return { repo, issues: issues?.items ?? [], prs: prs?.items ?? [] };
				}),
			).then((lists) => {
				if (!live) return;
				const named = new Map<string, Titled>();
				for (const l of lists) {
					for (const i of l.issues) named.set(`${l.repo}#${i.number}`, i);
					for (const m of l.prs) named.set(`${l.repo}!${m.number}`, m);
				}
				setTitles(named);
				setMrs(new Map(lists.map((l) => [l.repo, l.prs])));
			});
		};
		void load();
		const timer = setInterval(load, RELOAD_MS);
		return () => {
			live = false;
			clearInterval(timer);
		};
	}, [repos]);

	const staged = useMemo(() => {
		const mrsOf = (repo: string) =>
			(mrs.get(repo) ?? []).map((m) => ({
				number: m.number,
				labels: m.labels ?? [],
				head_branch: m.head_branch ?? '',
			}));
		return [
			...stagedItems(refs, mrsOf(DEFAULT_REPO), DEFAULT_REPO),
			...repos
				.filter((r) => r !== DEFAULT_REPO)
				.flatMap((r) => stagedItems([], mrsOf(r), r)),
		];
	}, [refs, mrs, repos]);

	const master = sessions.some((s) => s.name === MASTER) ? MASTER : null;
	const reviewers = sessions
		.map((s) => s.name)
		.filter(isReviewer)
		.sort();
	const research = sessions.filter((s) => isResearch(s.name));
	const turnOf = (mr: number) =>
		reviewerFor(mr, claims, reviewers) ?? master;

	if (
		staged.length === 0 &&
		!master &&
		reviewers.length === 0 &&
		research.length === 0
	)
		return null;
	const count = workerCount(sessions);

	return (
		<section className="agents-at-work" aria-labelledby="agents-at-work">
			<h2 id="agents-at-work" className="text-section">
				{t('devops.board.atWork')}{' '}
				<span className="text-mid-gray">
					{!count.master
						? t('devops.board.atWorkWorkers', { count: count.workers })
						: count.reviewers > 0
							? t('devops.board.atWorkMasterReviewers', {
									count: count.workers,
									reviewers: count.reviewers,
								})
							: t('devops.board.atWorkMaster', { count: count.workers })}
					{count.research > 0 &&
						t('devops.board.andResearch', { count: count.research })}
				</span>
			</h2>
			<ul className="agents-at-work__list">
				{master && (
					<li className="agents-at-work__item" data-stage="master">
						<button
							type="button"
							onClick={() => openSession(master)}
							title={t('devops.board.openSession', { session: master })}
							className="agents-at-work__open">
							<Crown className="h-4 w-4 shrink-0 text-logo-primary" />
							<span className="min-w-0 truncate">
								{t('devops.board.master')}
							</span>
							<span className="ml-auto shrink-0 text-xs text-mid-gray">
								{t('devops.board.masterRole')}
							</span>
						</button>
					</li>
				)}
				{reviewers.map((name) => (
					<li key={name} className="agents-at-work__item" data-stage="master">
						<button
							type="button"
							onClick={() => openSession(name)}
							title={t('devops.board.openSession', { session: name })}
							className="agents-at-work__open">
							<ScanEye className="h-4 w-4 shrink-0 text-logo-primary" />
							<span className="min-w-0 truncate">
								{t('devops.board.reviewer', {
									n: name.slice('handy-reviewer-'.length),
								})}
							</span>
							<span className="ml-auto shrink-0 text-xs text-mid-gray">
								{t('devops.board.reviewerRole')}
							</span>
						</button>
					</li>
				))}
				{research.map(({ name, metadata, activity }) => (
					<li key={name} className="agents-at-work__item" data-stage="research">
						<button
							type="button"
							onClick={() => openSession(name)}
							title={t('devops.board.openSession', { session: name })}
							className="agents-at-work__open">
							<Telescope className="h-4 w-4 shrink-0 text-logo-primary" />
							<span className="min-w-0 truncate">
								{t('devops.board.research')}
							</span>
							<span className="ml-auto shrink-0 text-xs text-mid-gray">
								{activity === 'Done'
									? t('devops.board.researchDone')
									: t('devops.board.researchRole')}
								{activity !== 'Done' && metadata?.started_at
									? `, ${fetchedAgo(metadata.started_at).replace(' ago', '')}`
									: ''}
							</span>
						</button>
					</li>
				))}
				{staged.map((r) => {
					const session =
						r.session ?? (r.kind === 'mr' ? turnOf(r.number) : master);
					const sigil = r.kind === 'mr' ? '!' : '#';
					const item = titles.get(`${r.repo}${sigil}${r.number}`);
					const Icon = r.kind === 'mr' ? GitPullRequest : CircleDot;
					const body = (
						<>
							<Icon className="h-4 w-4 shrink-0 text-logo-primary" />
							<span className="shrink-0 text-mid-gray">
								{sigil}
								{r.number}
							</span>
							<span className="min-w-0 truncate">
								{item?.title ?? r.session ?? ''}
							</span>
							<span className="ml-auto shrink-0 text-xs text-mid-gray">
								{t(`devops.board.stage.${r.stage}`)}
								{r.agent ? `, ${r.agent}` : ''}
								{r.startedAt
									? `, ${fetchedAgo(r.startedAt).replace(' ago', '')}`
									: ''}
							</span>
						</>
					);
					return (
						<li
							key={r.session ?? `${r.repo}${sigil}${r.number}`}
							className="agents-at-work__item"
							data-stage={r.stage}>
							{session ? (
								<button
									type="button"
									onClick={() => openSession(session)}
									title={t('devops.board.openSession', { session })}
									className="agents-at-work__open">
									{body}
								</button>
							) : (
								<span className="agents-at-work__open">{body}</span>
							)}
							{item?.url && (
								<a
									href={item.url}
									target="_blank"
									rel="noopener noreferrer"
									title={t('devops.board.openOnForge')}
									aria-label={t('devops.board.openOnForge')}
									className="agents-at-work__link">
									<ExternalLink className="h-4 w-4" />
								</a>
							)}
						</li>
					);
				})}
			</ul>
		</section>
	);
};
