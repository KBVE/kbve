// Opens or updates the pull request from dev to main. `--dry-run` only prints it.

import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const KINDS = [
    ['feat', 'feature', 'Features'],
    ['fix', 'fix', 'Fixes'],
    ['perf', 'speedup', 'Speedups'],
    ['refactor', 'refactor', 'Refactors'],
    ['docs', 'doc', 'Docs'],
    ['chore', 'chore', 'Chores'],
];
const OTHER = ['other', 'other change', 'Other'];

export function describe(subjects) {
    const groups = new Map([...KINDS, OTHER].map(([key]) => [key, []]));
    for (const subject of subjects) {
        const kind = subject.match(/^([a-z]+)(\([^)]*\))?!?:/)?.[1];
        groups.get(groups.has(kind) ? kind : 'other').push(subject);
    }
    const used = [...KINDS, OTHER].filter(([key]) => groups.get(key).length);
    const count = ([key, one]) => {
        const n = groups.get(key).length;
        return `${n} ${n === 1 ? one : one.endsWith('x') ? `${one}es` : `${one}s`}`;
    };
    const sections = used.map(
        ([key, , heading]) =>
            `### ${heading}\n\n${groups.get(key).map((s) => `- ${s}`).join('\n')}`,
    );
    return {
        title: `Release: ${used.map(count).join(', ')} → Main`,
        body: [
            ...sections,
            'Opened by `.github/workflows/dev-to-main.yml` and updated on every push to `dev`. Merge it as a merge commit, not a squash.',
        ].join('\n\n'),
    };
}

function run() {
    const repo = process.env.GITHUB_REPOSITORY ?? 'KBVE/kbve';
    const gh = (...args) => execFileSync('gh', args, { encoding: 'utf8' }).trim();

    // Merge commits are dev and main being joined, not work.
    const subjects = JSON.parse(
        gh(
            'api',
            `repos/${repo}/compare/main...dev`,
            '--jq',
            '[.commits[] | select(.parents | length == 1) | .commit.message | split("\\n")[0]]',
        ),
    );
    if (!subjects.length) return console.log('main has everything dev has');

    const { title, body } = describe(subjects);
    console.log(`${title}\n\n${body}`);
    if (process.argv.includes('--dry-run')) return;

    const open = gh(
        'pr', 'list', '-R', repo, '--base', 'main', '--head', 'dev', '--state', 'open',
        '--json', 'number,isCrossRepository', '--jq', 'map(select(.isCrossRepository | not))[0].number // empty',
    );
    if (open) gh('pr', 'edit', open, '-R', repo, '--title', title, '--body', body);
    else console.log(gh('pr', 'create', '-R', repo, '--base', 'main', '--head', 'dev', '--title', title, '--body', body));
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) run();
