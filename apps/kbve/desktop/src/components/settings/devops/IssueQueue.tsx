import React, { memo, useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { commands, type ForgeIssue } from '@/bindings';
import {
	Bot,
	CircleDot,
	Clock,
	ExternalLink,
	Loader2,
	Tag,
	User,
} from 'lucide-react';
import { HOLD_LABEL } from '@/lib/agentRefs';
import { DEFAULT_REPO } from '@/lib/forge';
import { loadActiveRepo, saveActiveRepo } from '@/lib/forgeCache';
import { resolveCheckout } from '@/lib/checkout';
import { formatDate, type Indexed } from '@/lib/forgeBoard';
import { useForgeList } from '@/hooks/useForgeList';
import { useDevOpsStore } from '@/stores/devopsStore';
import { useStartOnce } from '@/hooks/useStartOnce';
import { useTicketsTouched } from '@/hooks/useTicketsTouched';
import { useWorked } from '@/hooks/useWorkedRefs';
import { ForgeBoardList } from './ForgeBoardList';
import { NotSignedIn, RepoPicker, PanelSpinner } from './ForgePanelParts';

interface IssueQueueProps {
	hubRepo?: string;
	repoPath?: string;
	onIssueSelect?: (issue: ForgeIssue) => void;
	onAgentSpawned?: () => void;
}

const fetchIssues = (repo: string) =>
	commands.listGithubIssues(repo, 'open', null, null);

export const IssueQueue: React.FC<IssueQueueProps> = ({
	hubRepo,
	repoPath,
	onIssueSelect,
	onAgentSpawned,
}) => {
	const { t } = useTranslation();
	const [repo, setRepo] = useState(hubRepo || DEFAULT_REPO);
	const [editingRepo, setEditingRepo] = useState(false);
	const [spawningIssue, setSpawningIssue] = useState<number | null>(null);
	const [spawnError, setSpawnError] = useState<string | null>(null);
	const [checkout, setCheckout] = useState<string | null>(repoPath ?? null);
	const list = useForgeList('issues', repo, fetchIssues);
	const { refresh } = list;
	const working = useWorked(repo, 'issue');
	useTicketsTouched(refresh);

	useEffect(() => {
		if (hubRepo) return;
		void loadActiveRepo().then((saved) => saved && setRepo(saved));
	}, [hubRepo]);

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

	const pickRepo = (next: string) => {
		setRepo(next);
		void saveActiveRepo(next);
		setEditingRepo(false);
	};

	const startOnce = useStartOnce();
	const spawnAgent = useCallback(
		(issue: ForgeIssue) =>
			startOnce(`${repo}#${issue.number}`, async () => {
				if (!checkout) {
					setSpawnError(t('devops.orchestrator.noRepoPath'));
					return;
				}
				setSpawningIssue(issue.number);
				setSpawnError(null);
				try {
					const result = await commands.spawnAgent(
						repo,
						issue.number,
						'claude',
						checkout,
						null,
						null,
						['agent::claude'],
						false,
					);
					if (result.status === 'error') {
						setSpawnError(result.error);
						return;
					}
					void commands
						.agentVoiceAnnounce(`Claude agent spawned on issue ${issue.number}`)
						.catch(() => undefined);
					await useDevOpsStore.getState().refreshSessions(false);
					onAgentSpawned?.();
				} catch (err) {
					setSpawnError(err instanceof Error ? err.message : String(err));
				} finally {
					setSpawningIssue(null);
					useDevOpsStore.getState().touchTickets();
				}
			}),
		[startOnce, repo, checkout, onAgentSpawned, t],
	);

	const renderItem = useCallback(
		(entry: Indexed<ForgeIssue>) => (
			<IssueRow
				issue={entry.item}
				spawning={spawningIssue === entry.item.number}
				working={working.get(entry.item.number) ?? null}
				checkout={checkout}
				onSelect={onIssueSelect}
				onSpawn={spawnAgent}
			/>
		),
		[spawningIssue, working, checkout, onIssueSelect, spawnAgent],
	);

	if (editingRepo)
		return (
			<RepoPicker
				noun="issues"
				initial={repo}
				onPick={pickRepo}
				onCancel={() => setEditingRepo(false)}
			/>
		);
	if (list.items.length === 0 && list.auth && !list.auth.authenticated)
		return <NotSignedIn noun="issues" />;
	if (list.loading) return <PanelSpinner />;

	return (
		<ForgeBoardList
			items={list.items}
			repo={repo}
			noun="issues"
			fetchedAt={list.fetchedAt}
			refreshing={list.refreshing}
			error={spawnError ?? list.error}
			onRefresh={refresh}
			onEditRepo={() => setEditingRepo(true)}
			renderItem={renderItem}
			estimateItem={96}
			working={working}
			empty={
				<div className="flex flex-col items-center justify-center p-8 text-center">
					<CircleDot className="mb-3 h-12 w-12 text-mid-gray/50" />
					<p className="text-sm text-mid-gray">{t('devops.issues.noIssues')}</p>
					<p className="mt-1 text-xs text-mid-gray/70">
						{t('devops.issues.noIssuesHint')}
					</p>
				</div>
			}
		/>
	);
};

const IssueRow = memo(function IssueRow({
	issue,
	spawning,
	working,
	checkout,
	onSelect,
	onSpawn,
}: {
	issue: ForgeIssue;
	spawning: boolean;
	working: string | null;
	checkout: string | null;
	onSelect?: (issue: ForgeIssue) => void;
	onSpawn: (issue: ForgeIssue) => void;
}) {
	const { t } = useTranslation();
	const open = issue.state.toUpperCase() === 'OPEN';
	return (
		<div
			className={`flex cursor-pointer items-start gap-3 rounded-md border-b border-mid-gray/15 px-3 py-3 transition-colors hover:bg-mid-gray/10 ${working ? 'board-row-working' : ''}`}
			onClick={() => onSelect?.(issue)}>
			<CircleDot
				className={`mt-0.5 h-4 w-4 shrink-0 ${open ? 'text-green-400' : 'text-purple-400'}`}
			/>
			<div className="min-w-0 flex-1">
				<div className="flex items-baseline gap-2">
					<span className="shrink-0 text-xs text-mid-gray/70">
						#{issue.number}
					</span>
					<span className="truncate text-sm font-medium" title={issue.title}>
						{issue.title}
					</span>
				</div>
				{issue.labels.length > 0 && (
					<div className="mt-1.5 flex flex-wrap gap-1.5">
						{issue.labels.slice(0, 4).map((label) => (
							<span
								key={label}
								className="inline-flex items-center gap-1 rounded bg-mid-gray/20 px-1.5 py-0.5 text-xs">
								<Tag className="h-3 w-3" />
								{label}
							</span>
						))}
						{issue.labels.length > 4 && (
							<span className="text-xs text-mid-gray/70">
								+{issue.labels.length - 4}
							</span>
						)}
					</div>
				)}
				<div className="mt-1.5 flex items-center gap-3 text-xs text-mid-gray/70">
					<span className="flex min-w-0 items-center gap-1">
						<User className="h-3 w-3 shrink-0" />
						<span className="truncate">{issue.author}</span>
					</span>
					<span className="flex shrink-0 items-center gap-1">
						<Clock className="h-3 w-3" />
						{formatDate(issue.created_at)}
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
								onSpawn(issue);
							}}
							disabled={spawning}
							className="rounded p-1.5 text-mid-gray transition-colors hover:bg-green-500/20 hover:text-green-400"
							title={t(
								issue.labels.includes(HOLD_LABEL)
									? 'devops.issues.approveAndStart'
									: 'devops.issues.startWorker',
								{ path: checkout },
							)}>
							{spawning ? (
								<Loader2 className="h-4 w-4 animate-spin" />
							) : (
								<Bot className="h-4 w-4" />
							)}
						</button>
					)
				)}
				<a
					href={issue.url}
					target="_blank"
					rel="noopener noreferrer"
					onClick={(e) => e.stopPropagation()}
					className="rounded p-1.5 text-mid-gray transition-colors hover:bg-mid-gray/20"
					title={t('devops.issues.openInGitHub')}>
					<ExternalLink className="h-4 w-4" />
				</a>
			</div>
		</div>
	);
});

export const WorkingMark = memo(function WorkingMark({
	session,
}: {
	session: string;
}) {
	const { t } = useTranslation();
	return (
		<span
			className="flex items-center gap-1 rounded px-1.5 py-1 text-xs text-logo-primary"
			title={t('devops.board.workingIn', { session })}>
			<Bot className="h-4 w-4" />
			{t('devops.board.workingShort')}
		</span>
	);
});
