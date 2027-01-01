// Prints the Rust lints and tests CI runs for the folders that have moved here,
// one project per line, for compile-cache.yml.

import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { ciTask } from '../moon/ci-targets.mjs';
import { currentFolders } from './current.mjs';

export function compileTargets(projects, tasks, current) {
    const moved = (source) => current.some((c) => (c.endsWith('/') ? `${source}/`.startsWith(c) : source === c));
    return projects
        .filter((p) => moved(p.source))
        .map((p) =>
            Object.entries(tasks[p.id] ?? {})
                .filter(([id, task]) => id !== 'format' && ciTask(p.id, id) && (task.toolchains ?? []).includes('rust'))
                .map(([id]) => `${p.id}:${id}`)
                .sort(),
        )
        .filter((targets) => targets.length)
        .sort((a, b) => a[0].localeCompare(b[0]));
}

const here = fileURLToPath(import.meta.url);
if (process.argv[1] && resolve(process.argv[1]) === here) {
    const query = (what) => JSON.parse(execFileSync('moon', ['query', what], { encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 }));
    const lines = compileTargets(query('projects').projects, query('tasks').tasks, currentFolders(resolve(here, '../../..')));
    if (!lines.length) throw new Error('moon names no Rust check');
    console.log(lines.map((targets) => targets.join(' ')).join('\n'));
}
