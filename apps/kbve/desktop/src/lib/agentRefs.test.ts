import { describe, expect, it } from 'vitest';
import type { TmuxSession } from '@/bindings';
import {
	parseRef,
	refFromName,
	workerCount,
	sessionsHeading,
	stagedItems,
	workedMrs,
	workedNumbers,
	workedRefs, reviewerFor } from './agentRefs';

function session(
	name: string,
	ref: string | null,
	startedAt = '',
): TmuxSession {
	return {
		name,
		attached: false,
		windows: 1,
		created: 0,
		metadata: ref
			? {
					session: name,
					issue_ref: ref,
					repo: null,
					worktree: null,
					agent_type: 'claude',
					machine_id: 'm',
					started_at: startedAt,
				}
			: null,
	} as TmuxSession;
}

describe('agentRefs', () => {
	it('reads issues and merge requests from a ref', () => {
		expect(parseRef('kbve/workspace#346')).toEqual({
			repo: 'kbve/workspace',
			kind: 'issue',
			number: 346,
		});
		expect(parseRef('kbve/workspace!1006')?.kind).toBe('mr');
		expect(parseRef('handy-master')).toBeNull();
	});

	it('maps a repo and kind to the sessions on it, newest first', () => {
		const refs = workedRefs([
			session('handy-master', null),
			session('a', 'kbve/workspace#346', '2026-12-15T01:00:00Z'),
			session('b', 'kbve/workspace!1006', '2026-12-15T02:00:00Z'),
			session('c', 'other/repo#346'),
		]);
		expect(refs.map((r) => r.session)).toEqual(['b', 'a', 'c']);
		const issues = workedNumbers(refs, 'kbve/workspace', 'issue');
		expect([...issues]).toEqual([[346, 'a']]);
		expect(workedNumbers(refs, 'kbve/workspace', 'mr').get(1006)).toBe('b');
	});
});

describe('workedMrs', () => {
	it("marks an issue worker's MR by its wt/issue-N branch", () => {
		const prs = [
			{ number: 1158, head_branch: 'wt/issue-366' },
			{ number: 1024, head_branch: 'wt/vm-console-tickets' },
			{ number: 1157, head_branch: 'wt/issue-363' },
			{ number: 1460, head_branch: 'wt/issue-366-2' },
			{ number: 1461, head_branch: 'wt/issue-366-retry' },
		];
		const map = workedMrs(
			prs,
			new Map([[1024, 'handy-mr-1024-1']]),
			new Map([[366, 'handy-issue-366-1']]),
		);
		expect(map.get(1158)).toBe('handy-issue-366-1');
		expect(map.get(1024)).toBe('handy-mr-1024-1');
		expect(map.has(1157)).toBe(false);
		expect(map.get(1460)).toBe('handy-issue-366-1');
		expect(map.has(1461)).toBe(false);
	});

	it('stages workers, then reviews, then findings nobody is fixing', () => {
		const refs = workedRefs([
			session('handy-issue-366-1', 'kbve/workspace#366', '2'),
			session('handy-mr-1157-1', 'kbve/workspace!1157', '1'),
			session('handy-master', null),
		]);
		const mrs = [
			{
				number: 1157,
				labels: ['status::in-progress'],
				head_branch: 'wt/issue-363',
			},
			{
				number: 1158,
				labels: ['status::needs-review'],
				head_branch: 'wt/issue-366',
			},
			{ number: 1024, labels: ['status::needs-review'], head_branch: 'wt/x' },
			{
				number: 1030,
				labels: ['status::changes-requested'],
				head_branch: 'wt/y',
			},
			{ number: 1040, labels: ['status::approved'], head_branch: 'wt/z' },
		];
		const staged = stagedItems(refs, mrs, 'kbve/workspace');
		expect(staged.map((s) => [s.number, s.stage, s.session])).toEqual([
			[366, 'working', 'handy-issue-366-1'],
			[1157, 'fixing', 'handy-mr-1157-1'],
			[1024, 'reviewing', null],
			[1030, 'waiting', null],
		]);
	});

	it('counts a takeover as an mr worker', () => {
		const refs = workedRefs([
			{
				name: 'handy-takeover-1163',
				metadata: {
					issue_ref: 'kbve/workspace!1163',
					agent_type: 'claude',
					started_at: '2',
				},
			},
			{
				name: 'handy-issue-9-1',
				metadata: {
					issue_ref: 'kbve/workspace#9',
					agent_type: 'codex',
					started_at: '1',
				},
			},
		] as never);
		const staged = stagedItems(
			refs,
			[{ number: 1024, labels: ['status::needs-review'], head_branch: 'wt/x' }],
			'kbve/workspace',
		);
		expect(staged.map((s) => s.stage)).toEqual([
			'takeover',
			'working',
			'reviewing',
		]);
	});

	it('keeps a worker whose metadata could not be read, and counts as Sessions does', () => {
		const sessions = [
			{ name: 'handy-master', metadata: null },
			{ name: 'handy-takeover-1164', metadata: null },
			{
				name: 'handy-issue-9-1',
				metadata: {
					issue_ref: 'kbve/workspace#9',
					agent_type: 'codex',
					started_at: '1',
				},
			},
		];
		const refs = workedRefs(sessions as never);
		expect(refs.map((r) => [r.kind, r.number])).toEqual([
			['issue', 9],
			['mr', 1164],
		]);
		expect(workerCount(sessions)).toEqual({
			master: true,
			reviewers: 0,
			research: 0,
			workers: 2,
		});
		expect(sessionsHeading(sessions).count).toBe(2);
		expect(refFromName('handy-master', 'a/b')).toBeNull();
	});

	it('counts the master apart from its workers', () => {
		expect(
			sessionsHeading([{ name: 'handy-master' }, { name: 'handy-mr-1157-1' }]),
		).toEqual({ key: 'devops.sessions.masterAndWorkers', count: 1, reviewers: 0, research: 0 });
		expect(sessionsHeading([{ name: 'handy-issue-1-1' }])).toEqual({
			key: 'devops.sessions.activeCount',
			count: 1,
			reviewers: 0,
			research: 0,
		});
	});

	it('counts reviewers apart from workers', () => {
		const s = [
			{ name: 'handy-master' },
			{ name: 'handy-reviewer-1' },
			{ name: 'handy-reviewer-2' },
			{ name: 'handy-reviewer-3' },
			{ name: 'handy-mr-1157-1' },
			{ name: 'handy-issue-9-1' },
		];
		expect(workerCount(s)).toEqual({ master: true, reviewers: 3, research: 0, workers: 2 });
		expect(sessionsHeading(s)).toEqual({
			key: 'devops.sessions.masterReviewersWorkers',
			count: 2,
			reviewers: 3,
			research: 0,
		});
	});

	it('names the reviewer that holds an MR only while it runs', () => {
		const claims = [
			{ mr: 1173, reviewer: 'handy-reviewer-1' },
			{ mr: 1174, reviewer: 'handy-reviewer-3' },
		];
		const live = ['handy-reviewer-1', 'handy-reviewer-2'];
		expect(reviewerFor(1173, claims, live)).toBe('handy-reviewer-1');
		expect(reviewerFor(1174, claims, live)).toBeNull();
		expect(reviewerFor(1175, claims, live)).toBeNull();
	});

	it('counts research sessions apart from workers', () => {
		const s = [
			{ name: 'handy-master' },
			{ name: 'handy-research-1798000000000' },
			{ name: 'handy-issue-9-1' },
		];
		expect(workerCount(s)).toMatchObject({ workers: 1, research: 1 });
		expect(sessionsHeading(s)).toMatchObject({ count: 1, research: 1 });
	});

	it('leaves an MR the owner holds out of the agents\' queue', () => {
		const held = ['status::needs-review', 'hold::owner'];
		expect(
			stagedItems([], [{ number: 7, labels: held, head_branch: 'x' }], 'a/b'),
		).toEqual([]);
	});
});
