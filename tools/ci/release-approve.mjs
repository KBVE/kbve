// Approves the open release pull request when every change in it is the owner's
// own. Anything it cannot prove waits for a person. `--dry-run` only says what it
// would do.

import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

// Account ids, because a login can be renamed and then taken by someone else.
export const OWNERS = new Set([5599058]); // h0lybyte
const BOT = 41898282; // github-actions[bot], which opens the release

// Why one commit of a release needs a person, or null. A commit's author is only
// text that anyone can write, so this asks GitHub which pull request made it, and
// who pushed to that pull request.
export function commitBlocker(commit, pr, runs) {
    const at = commit.oid.slice(0, 10);
    if (commit.parents.totalCount !== 1) return `${at} is a merge commit`;
    if (!commit.signature?.isValid || commit.signature.signer?.login !== 'web-flow') {
        return `${at} was not made by merging on GitHub`;
    }
    if (!pr) return `${at} came from no pull request to dev`;
    const name = `#${pr.number}`;
    if (!OWNERS.has(pr.author?.databaseId)) return `${name} is by ${pr.author?.login ?? 'an unknown account'}`;
    if (pr.isCrossRepository) return `${name} comes from a fork`;
    if (pr.commits.totalCount > pr.commits.nodes.length) return `${name} has too many commits to check`;
    for (const { commit: c } of pr.commits.nodes) {
        if (c.authors.totalCount > c.authors.nodes.length) return `${name} has too many authors to check`;
        if (!c.authors.nodes.every((a) => OWNERS.has(a.user?.databaseId))) {
            return `${name} has a commit by someone else`;
        }
    }
    if (!runs.some((r) => r.head_sha === pr.headRefOid)) return `${name} has no run on its last commit`;
    if (!runs.every((r) => OWNERS.has(r.actor?.id))) return `${name} was pushed to by someone else`;
    return null;
}

// Why the pull request is not a release this may approve, or null.
export function releaseBlocker(pr, repo) {
    if (pr.user.id !== BOT) return 'not opened by the release workflow';
    if (pr.base.ref !== 'main' || pr.head.repo?.full_name !== repo) return 'not a release of this repository';
    if (pr.head.ref !== `release/dev-${pr.head.sha}`) return 'its branch moved since it was opened';
    return pr.draft ? 'draft' : null;
}

const COMMIT = `query($owner: String!, $name: String!, $oid: GitObjectID!) {
  repository(owner: $owner, name: $name) { object(oid: $oid) { ... on Commit {
    oid parents { totalCount } signature { isValid signer { login } }
    associatedPullRequests(first: 20) { nodes {
      number baseRefName merged isCrossRepository headRefName headRefOid createdAt mergeCommit { oid }
      author { login ... on User { databaseId } }
      commits(first: 100) { totalCount nodes { commit {
        authors(first: 20) { totalCount nodes { user { databaseId } } } } } }
    } }
  } } }
}`;

function run() {
    const repo = process.env.GITHUB_REPOSITORY ?? 'KBVE/kbve';
    const [owner, name] = repo.split('/');
    const gh = (token, ...args) =>
        execFileSync('gh', args, {
            encoding: 'utf8',
            maxBuffer: 1 << 28,
            env: token ? { ...process.env, GH_TOKEN: token } : process.env,
        });
    const pages = (path, pick) =>
        gh(null, 'api', '--paginate', path, '--jq', `${pick} | @json`)
            .split('\n')
            .filter(Boolean)
            .map((line) => JSON.parse(line));

    const why = (pr) => {
        const release = releaseBlocker(pr, repo);
        if (release) return release;
        const path = `repos/${repo}/compare/main...${pr.head.sha}`;
        const total = JSON.parse(gh(null, 'api', path, '--jq', '.total_commits'));
        const oids = pages(`${path}?per_page=100`, '.commits[].sha');
        if (!total || oids.length !== total) return `read ${oids.length} of ${total} commits`;
        for (const oid of oids) {
            const { data } = JSON.parse(
                gh(null, 'api', 'graphql', '-f', `query=${COMMIT}`, '-f', `owner=${owner}`, '-f', `name=${name}`, '-f', `oid=${oid}`),
            );
            const commit = data.repository.object;
            const source = commit.associatedPullRequests.nodes.find(
                (p) => p.merged && p.baseRefName === 'dev' && p.mergeCommit?.oid === oid,
            );
            const runs = source
                ? pages(
                      `repos/${repo}/actions/runs?event=pull_request&per_page=100&branch=${encodeURIComponent(source.headRefName)}&created=${encodeURIComponent(`>=${source.createdAt}`)}`,
                      '.workflow_runs[] | {head_sha, actor: {id: .actor.id}}',
                  )
                : [];
            const blocked = commitBlocker(commit, source, runs);
            if (blocked) return blocked;
        }
        return null;
    };

    for (const pr of pages(`repos/${repo}/pulls?state=open&base=main&per_page=100`, '.[]')) {
        const reason = why(pr);
        if (reason) {
            console.log(`#${pr.number} waits for a person: ${reason}`);
        } else if (process.argv.includes('--dry-run')) {
            console.log(`#${pr.number}: would approve`);
        } else if (
            pages(`repos/${repo}/pulls/${pr.number}/reviews?per_page=100`, '.[]').some(
                (r) => r.state === 'APPROVED' && r.commit_id === pr.head.sha,
            )
        ) {
            console.log(`#${pr.number} is already approved`);
        } else {
            // `commit_id` ties the approval to what was read; a later push dismisses it.
            gh(process.env.APPROVE_TOKEN, 'api', `repos/${repo}/pulls/${pr.number}/reviews`, '-f', 'event=APPROVE', '-f', `commit_id=${pr.head.sha}`, '-f', 'body=Approved automatically: every change in this release is from a pull request written and pushed by h0lybyte.');
            console.log(`#${pr.number}: approved`);
        }
    }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) run();
