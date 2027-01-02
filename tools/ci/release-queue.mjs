// Retry only a release queue entry for which GitHub dispatched no merge-group run.
// This executes from the default branch after the approved Images run completes.

import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const gh = (...args) => execFileSync('gh', args, { encoding: 'utf8', maxBuffer: 1 << 20 });
const api = (path) => JSON.parse(gh('api', path));
const graphql = (query, fields) => JSON.parse(gh('api', 'graphql', '-f', `query=${query}`, ...fields)).data;
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

export function releaseRun(run, repo) {
    return run.event === 'pull_request_review' &&
        run.conclusion === 'success' &&
        run.head_repository?.full_name === repo &&
        /^release\/dev-[0-9a-f]{40}$/.test(run.head_branch ?? '') &&
        run.head_branch.slice(-40) === run.head_sha;
}

export function shouldRefresh(pr, entry, runs, now) {
    const enqueuedAt = Date.parse(entry?.enqueuedAt ?? '');
    if (pr.state !== 'OPEN' || pr.isDraft || pr.reviewDecision !== 'APPROVED' ||
        pr.headRefName !== `release/dev-${pr.headRefOid}` ||
        entry?.state !== 'AWAITING_CHECKS' || entry.position !== 1 ||
        !Number.isFinite(enqueuedAt) || now - enqueuedAt < 30_000) return false;
    const branch = `gh-readonly-queue/main/pr-${pr.number}-`;
    return !runs.some((run) => run.head_branch?.startsWith(branch) &&
        Date.parse(run.created_at) >= enqueuedAt);
}

function pullRequest(owner, name, number) {
    const query = 'query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){number id state isDraft headRefName headRefOid reviewDecision autoMergeRequest{enabledAt} mergeQueueEntry{state position enqueuedAt}}}}';
    return graphql(query, ['-f', `owner=${owner}`, '-f', `name=${name}`, '-F', `number=${number}`])
        .repository.pullRequest;
}

async function run() {
    const repo = process.env.GITHUB_REPOSITORY;
    const id = process.env.IMAGE_RUN_ID;
    if (!/^[\w-]+\/[\w.-]+$/.test(repo ?? '') || !/^\d+$/.test(id ?? '')) throw new Error('Invalid repository or run ID');
    const imageRun = api(`repos/${repo}/actions/runs/${id}`);
    if (!releaseRun(imageRun, repo)) return console.log('Not a successful same-repository release review run');

    const [owner, name] = repo.split('/');
    const head = encodeURIComponent(`${owner}:${imageRun.head_branch}`);
    const matches = api(`repos/${repo}/pulls?state=open&base=main&head=${head}&per_page=2`);
    const match = matches.find((pr) => pr.user.login === 'github-actions[bot]' &&
        pr.head.repo?.full_name === repo && pr.head.sha === imageRun.head_sha);
    if (!match) return console.log('No matching bot release PR');

    for (let i = 0; i < 10; i++) {
        const pr = pullRequest(owner, name, match.number);
        const entry = pr.mergeQueueEntry;
        if (pr.state !== 'OPEN' || pr.isDraft || pr.reviewDecision !== 'APPROVED' ||
            (entry && entry.state !== 'QUEUED' && entry.state !== 'AWAITING_CHECKS')) {
            return console.log('Release PR is not waiting for merge-group checks');
        }
        const runs = api(`repos/${repo}/actions/runs?event=merge_group&per_page=100`).workflow_runs;
        if (entry && runs.some((item) => item.head_branch?.startsWith(`gh-readonly-queue/main/pr-${pr.number}-`) &&
            Date.parse(item.created_at) >= Date.parse(entry.enqueuedAt))) {
            return console.log('Merge-group validation already started');
        }
        if (shouldRefresh(pr, entry, runs, Date.now())) {
            const mutation = 'mutation($id:ID!){dequeuePullRequest(input:{id:$id}){clientMutationId}}';
            graphql(mutation, ['-f', `id=${pr.id}`]);
            const enqueue = 'mutation($id:ID!,$sha:GitObjectID!){enqueuePullRequest(input:{pullRequestId:$id,expectedHeadOid:$sha}){mergeQueueEntry{id}}}';
            graphql(enqueue, ['-f', `id=${pr.id}`, '-f', `sha=${pr.headRefOid}`]);
            return console.log(`Refreshed stalled merge queue entry for #${pr.number}`);
        }
        await sleep(5_000);
    }
    console.log('No stalled merge queue entry found');
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) run();
