#!/usr/bin/env node
import { execFileSync, spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const isPrivate = (pkg) => pkg.publish?.length === 0;
const needs = (pkg) => pkg.dependencies.filter((d) => d.path && d.kind !== 'dev').map((d) => d.name);

export function plan(packages) {
    const byName = new Map(packages.map((p) => [p.name, p]));
    const held = new Map();
    const open = packages.filter((p) => !isPrivate(p));
    for (let grew = true; grew; ) {
        grew = false;
        for (const pkg of open) {
            if (held.has(pkg.name)) continue;
            const blocker = needs(pkg).find((n) => held.has(n) || !byName.has(n) || isPrivate(byName.get(n)));
            if (!blocker) continue;
            held.set(pkg.name, blocker);
            grew = true;
        }
    }
    return { ready: open.filter((p) => !held.has(p.name)), held };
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
    const unknown = args.find((a) => !['--verify', '--publish'].includes(a));
    if (unknown) throw new Error(`unknown argument ${unknown}; use --verify or --publish`);
    const metadata = execFileSync('cargo', ['metadata', '--format-version', '1', '--no-deps', '--locked'], {
        encoding: 'utf8',
        maxBuffer: 256 * 1024 * 1024,
    });
    const { ready, held } = plan(JSON.parse(metadata).packages);
    const out = await Promise.all(ready.map((p) => published(p.name)));
    const fresh = ready.filter((p, i) => !out[i].includes(p.version));

    for (const [name, blocker] of held) console.log(`held back  ${name}: needs ${blocker}, which is not published`);
    ready.forEach((p, i) => {
        if (!fresh.includes(p)) console.log(`out        ${p.name} ${p.version}`);
        else console.log(`to publish ${p.name} ${p.version} (${out[i].at(-1) ? `last ${out[i].at(-1)}` : 'first release'})`);
    });
    if (!fresh.length) return console.log('nothing to publish');
    if (!args.length) return;

    const command = args.includes('--publish') ? ['publish', '--no-verify'] : ['publish', '--dry-run'];
    const { status } = spawnSync('cargo', [...command, '--locked', ...fresh.flatMap((p) => ['-p', p.name])], { stdio: 'inherit' });
    process.exitCode = status ?? 1;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
    await main(process.argv.slice(2));
}
