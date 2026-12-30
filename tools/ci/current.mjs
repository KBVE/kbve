// The folders that have moved here from GitLab, worked out from what a move
// already adds, so no pull request has to edit a shared list:
//   - an npm package is a member in pnpm-workspace.yaml
//   - a crate has a version.toml with `publish`
//   - anything else is a line in current.txt, where `!` takes a folder out
// `node tools/ci/current.mjs` prints them.

import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export function parseCurrent(text) {
    return text
        .split('\n')
        .map((l) => l.trim())
        .filter((l) => l && !l.startsWith('#'));
}

// Read by hand because the Plan job runs before any package is installed.
export function parseMembers(text) {
    const lines = text.split('\n');
    const start = lines.indexOf('packages:');
    if (start < 0) throw new Error('pnpm-workspace.yaml has no packages: list');
    const members = [];
    for (const line of lines.slice(start + 1)) {
        const item = line.match(/^\s+- ['"]?([^'"#\s]+)['"]?/);
        if (item) members.push(item[1]);
        else if (/^\S/.test(line) && !line.startsWith('#')) break;
    }
    return members;
}

export function currentFolders(root) {
    const read = (path) => readFileSync(join(root, path), 'utf8');
    const crates = readdirSync(join(root, 'crates')).filter((name) => {
        const version = join('crates', name, 'version.toml');
        return existsSync(join(root, version)) && /^publish\s*=/m.test(read(version));
    });
    const listed = parseCurrent(read('tools/ci/current.txt'));
    const found = [
        ...crates.map((name) => `crates/${name}`),
        ...parseMembers(read('pnpm-workspace.yaml')),
        ...listed.filter((l) => !l.startsWith('!')),
    ];
    return found.filter((folder) => !listed.includes(`!${folder}`)).sort();
}

const here = fileURLToPath(import.meta.url);
if (process.argv[1] && resolve(process.argv[1]) === here) {
    console.log(currentFolders(resolve(here, '../../..')).join('\n'));
}
