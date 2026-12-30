import type { TmuxSession } from '@/bindings';

/** `#` marks an issue and `!` a merge request, as in a session's HANDY_ISSUE_REF. */
export type RefKind = 'issue' | 'mr';

export interface WorkedRef {
	kind: RefKind;
	repo: string;
	number: number;
	session: string;
	agent: string;
	startedAt: string | null;
}

const REF = /^(.+?)([#!])(\d+)$/;

export function parseRef(
	ref: string,
): { repo: string; kind: RefKind; number: number } | null {
	const m = REF.exec(ref.trim());
	if (!m) return null;
	return {
		repo: m[1],
		kind: m[2] === '!' ? 'mr' : 'issue',
		number: Number(m[3]),
	};
}

const NAMED = /^handy-(issue|mr|takeover)-(\d+)/;

/** A worker's ref from its session name, for when its metadata could not be read. */
export function refFromName(
	name: string,
	repo: string,
): { repo: string; kind: RefKind; number: number } | null {
	const m = NAMED.exec(name);
	if (!m) return null;
	return {
		repo,
		kind: m[1] === 'issue' ? 'issue' : 'mr',
		number: Number(m[2]),
	};
}

export function workedRefs(
	sessions: readonly TmuxSession[],
	repo = 'kbve/workspace',
): WorkedRef[] {
	const out: WorkedRef[] = [];
	for (const s of sessions) {
		const ref = s.metadata?.issue_ref;
		const parsed = (ref ? parseRef(ref) : null) ?? refFromName(s.name, repo);
		if (!parsed) continue;
		out.push({
			...parsed,
			session: s.name,
			agent: s.metadata?.agent_type ?? 'unknown',
			startedAt: s.metadata?.started_at || null,
		});
	}
	return out.sort((a, b) =>
		(b.startedAt ?? '').localeCompare(a.startedAt ?? ''),
	);
}

/** Item number to the session working on it, for one repo and kind. */
export function workedNumbers(
	refs: readonly WorkedRef[],
	repo: string,
	kind: RefKind,
): ReadonlyMap<number, string> {
	const map = new Map<number, string>();
	for (const r of refs)
		if (
			r.kind === kind &&
			r.repo.toLowerCase() === repo.toLowerCase() &&
			!map.has(r.number)
		)
			map.set(r.number, r.session);
	return map;
}

const ISSUE_BRANCH = /^wt\/issue-(\d+)(?:-\d+)?$/;

/** MRs with a session on them, counting an issue worker's MR from its `wt/issue-N` or `wt/issue-N-2` branch. */
export function workedMrs(
	prs: ReadonlyArray<{ number: number; head_branch: string }>,
	onMrs: ReadonlyMap<number, string>,
	onIssues: ReadonlyMap<number, string>,
): ReadonlyMap<number, string> {
	const map = new Map(onMrs);
	for (const pr of prs) {
		if (map.has(pr.number)) continue;
		const issue = ISSUE_BRANCH.exec(pr.head_branch)?.[1];
		const session = issue ? onIssues.get(Number(issue)) : undefined;
		if (session) map.set(pr.number, session);
	}
	return map;
}

/** Where an item stands for the owner: a worker on it, or the master's turn. */
export type Stage = 'working' | 'fixing' | 'takeover' | 'reviewing' | 'waiting';

export interface StagedItem {
	kind: RefKind;
	repo: string;
	number: number;
	stage: Stage;
	session: string | null;
	agent: string | null;
	startedAt: string | null;
}

/** Matches HOLD_LABEL in devops/mrs.rs: agents leave the item to the owner. */
export const HOLD_LABEL = 'hold::owner';

interface LabelledMr {
	number: number;
	labels: string[];
	head_branch: string;
}

/**
 * Workers first, then MRs waiting on a review, then MRs whose findings no
 * worker has picked up. An issue worker's MR counts as worked.
 */
export function stagedItems(
	refs: readonly WorkedRef[],
	mrs: ReadonlyArray<LabelledMr>,
	repo: string,
): StagedItem[] {
	const working: StagedItem[] = refs.map((r) => ({
		kind: r.kind,
		repo: r.repo,
		number: r.number,
		stage: stageOf(r),
		session: r.session,
		agent: r.agent,
		startedAt: r.startedAt,
	}));
	const worked = workedMrs(
		mrs,
		workedNumbers(refs, repo, 'mr'),
		workedNumbers(refs, repo, 'issue'),
	);
	const turn = (label: string, stage: Stage): StagedItem[] =>
		mrs
			.filter(
				(mr) =>
					mr.labels.includes(label) &&
					!mr.labels.includes(HOLD_LABEL) &&
					!worked.has(mr.number),
			)
			.map((mr) => ({
				kind: 'mr',
				repo,
				number: mr.number,
				stage,
				session: null,
				agent: null,
				startedAt: null,
			}));
	return [
		...working,
		...turn('status::needs-review', 'reviewing'),
		...turn('status::changes-requested', 'waiting'),
	];
}

function stageOf(r: WorkedRef): Stage {
	if (r.session.startsWith('handy-takeover-')) return 'takeover';
	return r.kind === 'mr' ? 'fixing' : 'working';
}

export const REVIEWER_PREFIX = 'handy-reviewer-';

export function isReviewer(name: string): boolean {
	return name.startsWith(REVIEWER_PREFIX);
}

/** Matches RESEARCH_SESSION in devops/research.rs. */
export function isResearch(name: string): boolean {
	return name.startsWith('handy-research-');
}

/** The running reviewer that holds an MR; null when none does, and the master hands it out. */
export function reviewerFor(
	mr: number,
	claims: ReadonlyArray<{ mr: number; reviewer: string }>,
	live: readonly string[],
): string | null {
	const holder = claims.find((c) => c.mr === mr)?.reviewer;
	return holder !== undefined && live.includes(holder) ? holder : null;
}

/** The master, its reviewers, research sessions and workers; Sessions and At work both read this. */
export function workerCount(sessions: ReadonlyArray<{ name: string }>): {
	master: boolean;
	reviewers: number;
	research: number;
	workers: number;
} {
	const master = sessions.some((s) => s.name === 'handy-master');
	const reviewers = sessions.filter((s) => isReviewer(s.name)).length;
	const research = sessions.filter((s) => isResearch(s.name)).length;
	return {
		master,
		reviewers,
		research,
		workers: sessions.length - (master ? 1 : 0) - reviewers - research,
	};
}

/** The sessions header: the master and reviewers apart from the workers, when they run. */
export function sessionsHeading(sessions: ReadonlyArray<{ name: string }>): {
	key: string;
	count: number;
	reviewers: number;
	research: number;
} {
	const { master, reviewers, research, workers } = workerCount(sessions);
	if (!master)
		return {
			key: 'devops.sessions.activeCount',
			count: workers + reviewers,
			reviewers,
			research,
		};
	return {
		key:
			reviewers > 0
				? 'devops.sessions.masterReviewersWorkers'
				: 'devops.sessions.masterAndWorkers',
		count: workers,
		reviewers,
		research,
	};
}
