import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const IMAGE = /^\s*(?:-\s+)?image:\s*["']?([^\s"'#@]+):([^\s"'#@:/]+)/;

export function imagesIn(text) {
    const found = new Map();
    for (const line of text.split('\n')) {
        const [, path, tag] = line.match(IMAGE) ?? [];
        if (!path) continue;
        const name = path.split('/').pop();
        if (!found.has(name)) found.set(name, new Set());
        found.get(name).add(`${path}:${tag}`);
    }
    return found;
}

export function moves(before, after) {
    const was = imagesIn(before);
    const found = [];
    for (const [name, refs] of imagesIn(after)) {
        for (const to of refs) {
            if (!was.has(name) || was.get(name).has(to)) continue;
            const tag = to.slice(to.lastIndexOf(':'));
            const from = [...was.get(name)].find((ref) => ref.endsWith(tag));
            if (from) found.push({ from, to });
        }
    }
    return found;
}

function run() {
    const root = resolve(fileURLToPath(import.meta.url), '../../..');
    const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
    const base = git('merge-base', process.argv[2], 'HEAD').trim();
    const files = git('diff', '--name-only', '--diff-filter=M', base, 'HEAD', '--', 'kube').split('\n').filter((f) => /\.ya?ml$/.test(f));
    let bad = 0;
    for (const file of files) {
        for (const { from, to } of moves(git('show', `${base}:${file}`), git('show', `HEAD:${file}`))) {
            console.log(`::error file=${file}::${from} becomes ${to}. The same version in another registry can be another build. Release a new version and name that.`);
            bad++;
        }
    }
    console.log(bad ? `${bad} image(s) moved without a new version` : 'no image moved without a new version');
    process.exit(bad ? 1 : 0);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) run();
