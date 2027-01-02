// Merges the open pull requests to dev that a maintainer wrote and CI passed.
// `--dry-run` only says what it would do.

import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

// Account ids, because a login can be renamed and then taken by someone else.
export const MAINTAINERS = new Map([
    [5642609, 'Fudster'],
    [5599058, 'h0lybyte'],
    [6305767, 'jStevie'],
    [10345051, 'BChip'],
    [5069550, 'Ziggy9263'],
    [90814067, 'jzanecook'],
]);

// The workflows that run on a push to dev.
export const ON_DEV = ['caches.yml', 'compile-cache.yml', 'images.yml', 'dev-to-main.yml'];

const PASSED = new Set(['success', 'skipped', 'neutral']);

// A completed check can only change the verdict of PRs at that commit. The
// scheduled and manual runs have no head SHA, so they revisit every open PR.
export const candidates = (prs, headSha) =>
    headSha ? prs.filter((pr) => pr.head.sha === headSha) : prs;

// Why a pull request is not merged yet, or null when it can be. `runs` are the
// workflow runs of its head commit.
export function blocker(pr, runs, repo) {
    if (pr.base.ref !== 'dev') return 'not to dev';
    if (!MAINTAINERS.has(pr.user.id)) return 'its author is not a maintainer';
    if (pr.head.repo?.full_name !== repo) return 'it comes from a fork';
    if (pr.draft) return 'draft';
    const own = runs.filter((r) => r.event === 'pull_request' && r.head_sha === pr.head.sha);
    const latest = new Map();
    for (const r of own) {
        if (!(latest.get(r.path)?.run_number > r.run_number)) latest.set(r.path, r);
    }
    const ci = latest.get('.github/workflows/ci.yml');
    if (!ci) return 'CI has not run on its last commit';
    // Whoever pushed last, since anyone with write access can push to the branch.
    if (!MAINTAINERS.has(ci.actor?.id)) return 'its last push is not from a maintainer';
    for (const r of latest.values()) {
        if (r.status !== 'completed') return `${r.name} is still running`;
        if (!PASSED.has(r.conclusion)) return `${r.name}: ${r.conclusion}`;
    }
    return ci.conclusion === 'success' ? null : `CI: ${ci.conclusion}`;
}

export const LIVE = /^(kube|\.github\/workflows)\//;

export const overlap = (mine, theirs) => {
    const changed = new Set(theirs);
    return mine.filter((file) => LIVE.test(file) && changed.has(file));
};

const names = (files) => files.flatMap((f) => [f.filename, f.previous_filename]).filter(Boolean);

function run() {
    const repo = process.env.GITHUB_REPOSITORY ?? 'KBVE/kbve';
    const dry = process.argv.includes('--dry-run');
    const gh = (...args) =>
        execFileSync('gh', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 1 << 28 });
    const pages = (path, pick) =>
        gh('api', '--paginate', path, '--jq', `${pick} | @json`)
            .split('\n')
            .filter(Boolean)
            .map((line) => JSON.parse(line));

    const untested = (pr, runs) => {
        const mine = names(pages(`repos/${repo}/pulls/${pr.number}/files?per_page=100`, '.[]')).filter((f) => LIVE.test(f));
        if (!mine.length) return [];
        const ci = runs
            .filter((r) => r.event === 'pull_request' && r.head_sha === pr.head.sha && r.path === '.github/workflows/ci.yml')
            .sort((a, b) => b.run_number - a.run_number)[0];
        const tested = gh('api', `repos/${repo}/commits?sha=dev&until=${ci.created_at}&per_page=1`, '--jq', '.[0].sha').trim();
        const since = pages(`repos/${repo}/compare/${tested}...dev?per_page=100`, '.files[]?');
        return overlap(mine, names(since));
    };

    let merged = 0;
    const prs = pages(`repos/${repo}/pulls?state=open&base=dev&per_page=100`, '.[]');
    for (const pr of candidates(prs, process.env.HEAD_SHA)) {
        const runs = pages(`repos/${repo}/actions/runs?head_sha=${pr.head.sha}&per_page=100`, '.workflow_runs[]');
        const why = blocker(pr, runs, repo);
        if (why || dry) {
            console.log(`#${pr.number}: ${why ?? 'would merge'}`);
            continue;
        }
        const stale = untested(pr, runs);
        if (stale.length) {
            const note = `\`dev\` has changed ${stale.map((f) => `\`${f}\``).join(', ')} since this was tested, so it was not merged. Press "Update branch", or merge \`dev\` in and push: it is tested again and then merges by itself.`;
            console.log(`#${pr.number}: ${note}`);
            const said = pages(`repos/${repo}/issues/${pr.number}/comments?per_page=100`, '.[] | .body');
            if (!said.includes(note)) gh('pr', 'comment', String(pr.number), '-R', repo, '--body', note);
            continue;
        }
        try {
            gh('api', `repos/${repo}/pulls/${pr.number}/reviews`, '-f', 'event=APPROVE', '-f', `commit_id=${pr.head.sha}`, '-f', 'body=Written by a maintainer, and every check passed.');
            // `sha` refuses the merge if someone pushed since the checks were read.
            gh('api', '-X', 'PUT', `repos/${repo}/pulls/${pr.number}/merge`, '-f', 'merge_method=squash', '-f', `sha=${pr.head.sha}`);
            console.log(`#${pr.number}: merged`);
            merged++;
        } catch (e) {
            // A conflict, or a path CODEOWNERS keeps for its owner's review.
            console.log(`::warning::#${pr.number} is green but was not merged: ${`${e.stdout ?? ''}${e.stderr ?? e.message}`.replace(/\s+/g, ' ').slice(0, 300)}`);
        }
    }
    // A push made with the workflow's own token starts no workflow.
    for (const file of merged ? ON_DEV : []) gh('workflow', 'run', file, '-R', repo, '--ref', 'dev');
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) run();
