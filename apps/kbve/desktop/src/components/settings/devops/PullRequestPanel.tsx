import React, {
	memo,
	useCallback,
	useEffect,
	useMemo,
	useRef,
	useState,
} from 'react';
import { useTranslation } from 'react-i18next';
import { commands, type ForgePullRequest, type PrStatus } from '@/bindings';
import {
	AlertCircle,
	Bot,
	CheckCircle2,
	ChevronDown,
	ChevronUp,
	Clock,
	ExternalLink,
	GitMerge,
	GitPullRequest,
	Loader2,
	Tag,
	User,
	XCircle,
} from 'lucide-react';
import { DEFAULT_REPO } from '@/lib/forge';
import { loadActiveRepo, saveActiveRepo } from '@/lib/forgeCache';
import { resolveCheckout } from '@/lib/checkout';
import { formatDate, type Indexed } from '@/lib/forgeBoard';
import { useForgeList } from '@/hooks/useForgeList';
import { useDevOpsStore } from '@/stores/devopsStore';
import { useStartOnce } from '@/hooks/useStartOnce';
import { useWorked } from '@/hooks/useWorkedRefs';
import { workedMrs } from '@/lib/agentRefs';
import { WorkingMark } from './IssueQueue';
import { ForgeBoardList } from './ForgeBoardList';
import { NotSignedIn, PanelSpinner, RepoPicker } from './ForgePanelParts';

interface PullRequestPanelProps {
	hubRepo?: string;
	repoPath?: string;
	onPrSelect?: (pr: ForgePullRequest) => void;
	onAgentSpawned?: () => void;
}

const fetchPrs = (repo: string) =>
	commands.listGithubPrs(repo, 'open', null, null);

export const PullRequestPanel: React.FC<PullRequestPanelProps> = ({
	hubRepo,
	repoPath,
	onPrSelect,
	onAgentSpawned,
}) => {
	const { t } = useTranslation();
	const [repo, setRepo] = useState(hubRepo || DEFAULT_REPO);
	const [editingRepo, setEditingRepo] = useState(false);
	const [expanded, setExpanded] = useState<number | null>(null);
	const [statuses, setStatuses] = useState<Record<number, PrStatus>>({});
	const inFlight = useRef(new Set<number>());
	const statusesRef = useRef(statuses);
	statusesRef.current = statuses;
	const [checkout, setCheckout] = useState<string | null>(repoPath ?? null);
	const [spawning, setSpawning] = useState<number | null>(null);
	const [spawnError, setSpawnError] = useState<string | null>(null);
	const list = useForgeList('mrs', repo, fetchPrs);
	const onMrs = useWorked(repo, 'mr');
	const onIssues = useWorked(repo, 'issue');
	const working = useMemo(
		() => workedMrs(list.items, onMrs, onIssues),
		[list.items, onMrs, onIssues],
	);

	useEffect(() => {
		if (hubRepo) return;
		void loadActiveRepo().then((saved) => saved && setRepo(saved));
	}, [hubRepo]);

	useEffect(() => {
		setStatuses({});
		setExpanded(null);
	}, [repo]);

	useEffect(() => {
		if (repoPath) {
			setCheckout(repoPath);
			return;
		}
		let live = true;
		setCheckout(null);
		void resolveCheckout(repo).then((path) => {
			if (live && path) setCheckout(path);
		});
		return () => {
			live = false;
		};
	}, [repo, repoPath]);

	const startOnce = useStartOnce();
	const spawnAgent = useCallback(
		(pr: ForgePullRequest) =>
			startOnce(`${repo}!${pr.number}`, async () => {
				if (!checkout) return;
				setSpawning(pr.number);
				setSpawnError(null);
				try {
					const result = await commands.spawnMrAgent(
						repo,
						pr.number,
						'claude',
						checkout,
					);
					if (result.status === 'error') {
						setSpawnError(result.error);
						return;
					}
					await useDevOpsStore.getState().refreshSessions(false);
					onAgentSpawned?.();
				} catch (err) {
					setSpawnError(err instanceof Error ? err.message : String(err));
				} finally {
					setSpawning(null);
				}
			}),
		[startOnce, repo, checkout, onAgentSpawned],
	);

	const pickRepo = (next: string) => {
		setRepo(next);
		void saveActiveRepo(next);
		setEditingRepo(false);
	};

	const toggle = useCallback(
		(number: number) => {
			setExpanded((cur) => (cur === number ? null : number));
			if (statusesRef.current[number] || inFlight.current.has(number)) return;
			inFlight.current.add(number);
			void commands
				.getGithubPrStatus(repo, number)
				.then((result) => {
					if (result.status === 'ok')
						setStatuses((prev) => ({ ...prev, [number]: result.data }));
				})
				.catch(() => undefined)
				.finally(() => inFlight.current.delete(number));
		},
		[repo],
	);

	const renderItem = useCallback(
		(entry: Indexed<ForgePullRequest>) => (
			<MrRow
				pr={entry.item}
				expanded={expanded === entry.item.number}
				status={statuses[entry.item.number]}
				spawning={spawning === entry.item.number}
				working={working.get(entry.item.number) ?? null}
				checkout={checkout}
				onToggle={toggle}
				onSelect={onPrSelect}
				onSpawn={spawnAgent}
			/>
		),
		[
			expanded,
			statuses,
			spawning,
			working,
			checkout,
			toggle,
			onPrSelect,
			spawnAgent,
		],
	);

	if (editingRepo)
		return (
			<RepoPicker
				noun="prs"
				initial={repo}
				onPick={pickRepo}
				onCancel={() => setEditingRepo(false)}
			/>
		);
	if (list.items.length === 0 && list.auth && !list.auth.authenticated)
		return <NotSignedIn noun="prs" />;
	if (list.loading) return <PanelSpinner />;

	return (
		<ForgeBoardList
			items={list.items}
			repo={repo}
			noun="prs"
			fetchedAt={list.fetchedAt}
			refreshing={list.refreshing}
			error={spawnError ?? list.error}
			onRefresh={list.refresh}
			onEditRepo={() => setEditingRepo(true)}
			renderItem={renderItem}
			estimateItem={104}
			working={working}
			empty={
				<div className="flex flex-col items-center justify-center p-8 text-center">
					<GitPullRequest className="mb-3 h-12 w-12 text-mid-gray/50" />
					<p className="text-sm text-mid-gray">{t('devops.prs.noPrs')}</p>
					<p className="mt-1 text-xs text-mid-gray/70">
						{t('devops.prs.noPrsHint')}
					</p>
				</div>
			}
		/>
	);
};

const MrRow = memo(function MrRow({
	pr,
	expanded,
	status,
	spawning,
	working,
	checkout,
	onToggle,
	onSelect,
	onSpawn,
}: {
	pr: ForgePullRequest;
	expanded: boolean;
	status: PrStatus | undefined;
	spawning: boolean;
	working: string | null;
	checkout: string | null;
	onToggle: (number: number) => void;
	onSelect?: (pr: ForgePullRequest) => void;
	onSpawn: (pr: ForgePullRequest) => void;
}) {
	const { t } = useTranslation();
	const state = pr.state.toUpperCase();
	return (
		<div
			className={`flex flex-col rounded-md border-b border-mid-gray/15 transition-colors hover:bg-mid-gray/10 ${working ? 'board-row-working' : ''}`}>
			<div
				className="flex cursor-pointer items-start gap-3 px-3 py-3"
				onClick={() => onSelect?.(pr)}>
				{state === 'MERGED' ? (
					<GitMerge className="mt-0.5 h-4 w-4 shrink-0 text-purple-400" />
				) : (
					<GitPullRequest
						className={`mt-0.5 h-4 w-4 shrink-0 ${pr.is_draft ? 'text-mid-gray' : 'text-green-400'}`}
					/>
				)}
				<div className="min-w-0 flex-1">
					<div className="flex items-baseline gap-2">
						<span className="shrink-0 text-xs text-mid-gray/70">
							!{pr.number}
						</span>
						<span className="truncate text-sm font-medium" title={pr.title}>
							{pr.title}
						</span>
						{pr.is_draft && (
							<span className="shrink-0 rounded bg-mid-gray/30 px-1.5 py-0.5 text-xs text-mid-gray">
								{t('devops.prs.draft')}
							</span>
						)}
					</div>
					<div className="mt-1.5 flex flex-wrap gap-1.5">
						<span
							className="inline-flex max-w-full items-center truncate rounded bg-blue-500/20 px-1.5 py-0.5 text-xs text-blue-400"
							title={`${pr.head_branch} → ${pr.base_branch}`}>
							{pr.head_branch} → {pr.base_branch}
						</span>
						{pr.labels.slice(0, 3).map((label) => (
							<span
								key={label}
								className="inline-flex items-center gap-1 rounded bg-mid-gray/20 px-1.5 py-0.5 text-xs">
								<Tag className="h-3 w-3" />
								{label}
							</span>
						))}
						{pr.labels.length > 3 && (
							<span className="text-xs text-mid-gray/70">
								+{pr.labels.length - 3}
							</span>
						)}
					</div>
					<div className="mt-1.5 flex items-center gap-3 text-xs text-mid-gray/70">
						<span className="flex min-w-0 items-center gap-1">
							<User className="h-3 w-3 shrink-0" />
							<span className="truncate">{pr.author}</span>
						</span>
						<span className="flex shrink-0 items-center gap-1">
							<Clock className="h-3 w-3" />
							{formatDate(pr.created_at)}
						</span>
					</div>
				</div>
				<div className="flex shrink-0 items-center gap-1">
					{working ? (
						<WorkingMark session={working} />
					) : (
						checkout && (
							<button
								onClick={(e) => {
									e.stopPropagation();
									onSpawn(pr);
								}}
								disabled={spawning}
								className="rounded p-1.5 text-mid-gray transition-colors hover:bg-green-500/20 hover:text-green-400"
								title={t('devops.prs.startWorker')}>
								{spawning ? (
									<Loader2 className="h-4 w-4 animate-spin" />
								) : (
									<Bot className="h-4 w-4" />
								)}
							</button>
						)
					)}
					<button
						onClick={(e) => {
							e.stopPropagation();
							onToggle(pr.number);
						}}
						className="rounded p-1.5 text-mid-gray transition-colors hover:bg-mid-gray/20"
						title={t('devops.prs.showStatus')}>
						{expanded ? (
							<ChevronUp className="h-4 w-4" />
						) : (
							<ChevronDown className="h-4 w-4" />
						)}
					</button>
					<a
						href={pr.url}
						target="_blank"
						rel="noopener noreferrer"
						onClick={(e) => e.stopPropagation()}
						className="rounded p-1.5 text-mid-gray transition-colors hover:bg-mid-gray/20"
						title={t('devops.prs.openInGitHub')}>
						<ExternalLink className="h-4 w-4" />
					</a>
				</div>
			</div>
			{expanded && (
				<div className="border-t border-mid-gray/20 px-4 pb-3">
					{status ? (
						<MrStatus pr={pr} status={status} />
					) : (
						<div className="flex items-center justify-center py-3">
							<Loader2 className="h-4 w-4 animate-spin text-mid-gray" />
						</div>
					)}
				</div>
			)}
		</div>
	);
});

const CHECK_ICON: Record<string, React.ReactNode> = {
	success: <CheckCircle2 className="h-4 w-4 text-green-400" />,
	failure: <XCircle className="h-4 w-4 text-red-400" />,
	pending: <Clock className="h-4 w-4 text-yellow-400" />,
};

function MrStatus({ pr, status }: { pr: ForgePullRequest; status: PrStatus }) {
	const { t } = useTranslation();
	const { checks, reviews } = status;
	return (
		<div className="mt-3 flex flex-col gap-2 text-xs">
			<div className="flex items-center gap-2">
				{CHECK_ICON[checks.state] ?? (
					<AlertCircle className="h-4 w-4 text-mid-gray" />
				)}
				<span>
					{t('devops.prs.checks')}: {checks.passing}/{checks.total}{' '}
					{t('devops.prs.passing')}
					{checks.failing > 0 && (
						<span className="text-red-400">
							{' '}
							({checks.failing} {t('devops.prs.failing')})
						</span>
					)}
					{checks.pending > 0 && (
						<span className="text-yellow-400">
							{' '}
							({checks.pending} {t('devops.prs.pending')})
						</span>
					)}
				</span>
			</div>
			<div className="flex items-center gap-2">
				{reviews.approved > 0 ? (
					<CheckCircle2 className="h-4 w-4 text-green-400" />
				) : reviews.changes_requested > 0 ? (
					<XCircle className="h-4 w-4 text-red-400" />
				) : (
					<Clock className="h-4 w-4 text-mid-gray" />
				)}
				<span>
					{t('devops.prs.reviews')}: {reviews.approved}{' '}
					{t('devops.prs.approved')}
					{reviews.changes_requested > 0 && (
						<span className="text-red-400">
							, {reviews.changes_requested} {t('devops.prs.changesRequested')}
						</span>
					)}
				</span>
			</div>
			{pr.mergeable !== null && (
				<div className="flex items-center gap-2">
					{pr.mergeable ? (
						<CheckCircle2 className="h-4 w-4 text-green-400" />
					) : (
						<XCircle className="h-4 w-4 text-red-400" />
					)}
					<span>
						{pr.mergeable
							? t('devops.prs.mergeable')
							: t('devops.prs.notMergeable')}
					</span>
				</div>
			)}
		</div>
	);
}
