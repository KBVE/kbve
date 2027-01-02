#!/usr/bin/env node
import { execFileSync, spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const parseList = (text) => text.split('\n').map((l) => l.trim()).filter(Boolean);

const workspaceDeps = (pkg) => [...new Set(pkg.dependencies.filter((d) => d.path && d.kind !== 'dev').map((d) => d.name))];

export function problems(list, packages) {
    const byName = new Map(packages.map((p) => [p.name, p]));
    return list.flatMap((name, i) => {
        const pkg = byName.get(name);
        if (!pkg) return [`${name} is not in the workspace`];
        if (pkg.publish?.length === 0) return [`${name} says publish = false`];
        return workspaceDeps(pkg)
            .filter((d) => !list.slice(0, i).includes(d))
            .map((d) => `${name} needs ${d}, which has to come before it in the list`);
    });
}

export function statuses(list, packages, out) {
    const byName = new Map(packages.map((p) => [p.name, p]));
    const isOut = (name) => out.get(name).includes(byName.get(name).version);
    return list.map((name) => {
        const pkg = byName.get(name);
        const waits = workspaceDeps(pkg).filter((d) => !isOut(d));
        const state = isOut(name) ? 'out' : waits.length ? 'waiting' : 'ready';
        return { name, version: pkg.version, last: out.get(name).at(-1), state, waits };
    });
}

export function indexPath(name) {
    const n = name.toLowerCase();
    if (n.length < 3) return `${n.length}/${n}`;
    if (n.length === 3) return `3/${n[0]}/${n}`;
    return `${n.slice(0, 2)}/${n.slice(2, 4)}/${n}`;
}

export function versionsIn(index) {
    return index.split('\n').filter(Boolean).map((line) => JSON.parse(line).vers);
}

async function published(name) {
    const response = await fetch(`https://index.crates.io/${indexPath(name)}`, { signal: AbortSignal.timeout(30_000) });
    if (response.status === 404) return [];
    if (!response.ok) throw new Error(`crates.io answered ${response.status} for ${name}`);
    return versionsIn(await response.text());
}

async function main(args) {
    const [mode, name, ...rest] = args;
    if (args.length && (!['--verify', '--publish'].includes(mode) || !name || rest.length)) {
        throw new Error('usage: crates.mjs [--verify CRATE | --publish CRATE]');
    }
    const list = parseList(readFileSync(new URL('crates.txt', import.meta.url), 'utf8'));
    if (name && !list.includes(name)) throw new Error(`${name} is not in tools/release/crates.txt`);
    const metadata = execFileSync('cargo', ['metadata', '--format-version', '1', '--no-deps', '--locked'], {
        encoding: 'utf8',
        maxBuffer: 256 * 1024 * 1024,
    });
    const { packages } = JSON.parse(metadata);
    const wrong = problems(list, packages);
    if (wrong.length) throw new Error(wrong.join('\n'));
    const out = new Map(await Promise.all(list.map(async (n) => [n, await published(n)])));
    const rows = statuses(list, packages, out);
    for (const r of rows) {
        const why = r.state === 'waiting' ? `, for ${r.waits.join(' and ')}` : '';
        console.log(`${r.state.padEnd(8)} ${r.name} ${r.version} (on crates.io: ${r.last ?? 'never'}${why})`);
    }
    if (!name) return;
    const row = rows.find((r) => r.name === name);
    if (row.state !== 'ready') throw new Error(`${name} ${row.version} is ${row.state}, so it cannot be published now`);
    const command = mode === '--publish' ? ['publish', '--no-verify'] : ['publish', '--dry-run'];
    const { status } = spawnSync('cargo', [...command, '--locked', '-p', name], { stdio: 'inherit' });
    process.exitCode = status ?? 1;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
    await main(process.argv.slice(2));
}
