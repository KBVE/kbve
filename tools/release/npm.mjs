#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { builtinModules } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('../../', import.meta.url));
const OUT = join(ROOT, 'dist/npm');
const readJson = (path) => JSON.parse(readFileSync(path, 'utf8'));

export const parseList = (text) => text.split('\n').map((l) => l.trim()).filter(Boolean);

export function entriesOf(pkg) {
    return Object.entries(pkg.exports).map(([subpath, target]) => {
        const source = typeof target === 'string' ? target : target.import;
        return { subpath, source, name: subpath === '.' ? 'index' : subpath.slice(2) };
    });
}

export function publicManifest(pkg, catalog, members = new Map()) {
    const resolved = (deps = {}, seen = new Set()) =>
        Object.entries(deps).flatMap(([name, range]) => {
            if (range.startsWith('workspace:')) {
                if (seen.has(name)) return [];
                if (!members.has(name)) throw new Error(`${pkg.name} needs ${name}, which is not in packages/`);
                return Object.entries(resolved(members.get(name).dependencies, new Set([...seen, name])));
            }
            if (!range.startsWith('catalog:')) return [[name, range]];
            if (!catalog[name]) throw new Error(`${name} is not in the catalog`);
            return [[name, /^\d/.test(catalog[name]) ? `^${catalog[name]}` : catalog[name]]];
        }).reduce((all, [name, range]) => ({ ...all, [name]: range }), {});
    const { scripts, devDependencies, private: _private, main, module, types, exports, files, publishConfig, ...rest } = pkg;
    return {
        ...rest,
        bugs: { url: 'https://github.com/KBVE/kbve/issues' },
        repository: { type: 'git', url: 'git+https://github.com/KBVE/kbve.git' },
        main: './dist/index.js',
        types: './dist/index.d.ts',
        exports: Object.fromEntries(
            entriesOf(pkg).map(({ subpath, name }) => [subpath, { types: `./dist/${name}.d.ts`, default: `./dist/${name}.js` }]),
        ),
        files: ['dist'],
        dependencies: resolved(pkg.dependencies),
        publishConfig: { access: 'public' },
    };
}

async function load(name) {
    const { parse } = await import('yaml');
    const { catalog } = parse(readFileSync(join(ROOT, 'pnpm-workspace.yaml'), 'utf8'));
    const pkg = readJson(join(ROOT, 'packages', name, 'package.json'));
    const members = new Map(
        execFileSync('git', ['ls-files', 'packages/*/package.json'], { cwd: ROOT, encoding: 'utf8' })
            .split('\n').filter((f) => f.split('/').length === 3).map((f) => readJson(join(ROOT, f))).map((p) => [p.name, p]),
    );
    return { pkg, manifest: publicManifest(pkg, catalog, members), catalog };
}

async function pack(name) {
    const { build } = await import('tsdown');
    const { pkg, manifest, catalog } = await load(name);
    const source = join(ROOT, 'packages', name);
    const target = join(OUT, name);
    rmSync(target, { recursive: true, force: true });
    mkdirSync(target, { recursive: true });
    const outside = [...Object.keys(manifest.dependencies), ...Object.keys(manifest.peerDependencies ?? {}), ...builtinModules];
    const isOutside = (id) => id.startsWith('node:') || outside.some((d) => id === d || id.startsWith(`${d}/`));
    await build({
        config: false,
        cwd: source,
        entry: Object.fromEntries(entriesOf(pkg).map((e) => [e.name, e.source])),
        outDir: join(target, 'dist'),
        tsconfig: existsSync(join(source, 'tsconfig.lib.json')) ? 'tsconfig.lib.json' : 'tsconfig.json',
        format: 'esm',
        platform: 'neutral',
        target: 'es2022',
        sourcemap: false,
        dts: { sourcemap: false },
        fixedExtension: false,
        deps: { neverBundle: (id) => isOutside(id), alwaysBundle: (id) => !isOutside(id) },
        failOnWarn: true,
        logLevel: 'warn',
    });
    writeFileSync(join(target, 'package.json'), `${JSON.stringify(manifest, null, 2)}\n`);
    for (const file of ['README.md', 'LICENSE']) {
        if (existsSync(join(source, file))) copyFileSync(join(source, file), join(target, file));
    }
    const [{ filename, files }] = JSON.parse(execFileSync('npm', ['pack', '--json', '--ignore-scripts'], { cwd: target, encoding: 'utf8' }));
    return { pkg, manifest, catalog, tarball: join(target, filename), files };
}

async function tryOut({ pkg, manifest, catalog, tarball }) {
    const { build } = await import('vite');
    const dir = mkdtempSync(join(tmpdir(), 'npm-try-'));
    const run = (command, ...args) => execFileSync(command, args, { cwd: dir, stdio: ['ignore', 'pipe', 'inherit'], encoding: 'utf8' });
    const range = (dep) => catalog[dep] ?? pkg.devDependencies?.[dep] ?? '*';
    const typesFor = Object.keys(pkg.devDependencies ?? {}).filter((d) => d.startsWith('@types/'));
    writeFileSync(join(dir, 'package.json'), JSON.stringify({
        private: true,
        type: 'module',
        dependencies: {
            [manifest.name]: `file:${tarball}`,
            ...Object.fromEntries([...Object.keys(manifest.peerDependencies ?? {}), ...typesFor, 'typescript'].map((d) => [d, range(d)])),
        },
    }));
    run('npm', 'install', '--ignore-scripts', '--no-audit', '--no-fund', '--legacy-peer-deps');
    const names = entriesOf(pkg).map(({ subpath }) => manifest.name + subpath.slice(1));
    writeFileSync(join(dir, 'use.ts'), names.map((n, i) => `import * as m${i} from '${n}';\nconsole.log(m${i});\n`).join(''));
    for (const [module, resolution] of [['esnext', 'bundler'], ['nodenext', 'nodenext']]) {
        run('node', 'node_modules/typescript/bin/tsc', '--noEmit', '--strict', '--target', 'es2022', '--lib', 'es2022,dom,dom.iterable',
            '--skipLibCheck', '--module', module, '--moduleResolution', resolution, 'use.ts');
    }
    await build({
        root: dir,
        configFile: false,
        logLevel: 'error',
        build: { lib: { entry: 'use.ts', formats: ['es'] }, outDir: 'out', rollupOptions: { external: (id) => builtinModules.includes(id.replace(/^node:/, '')) } },
    });
    rmSync(dir, { recursive: true, force: true });
    return names;
}

async function published(name) {
    const response = await fetch(`https://registry.npmjs.org/${name.replace('/', '%2f')}`, { signal: AbortSignal.timeout(30_000) });
    if (response.status === 404) return [];
    if (!response.ok) throw new Error(`npm answered ${response.status} for ${name}`);
    return Object.keys((await response.json()).versions);
}

async function main(args) {
    const [mode, name, ...rest] = args;
    if (args.length && (!['--verify', '--publish'].includes(mode) || !name || rest.length)) {
        throw new Error('usage: npm.mjs [--verify PACKAGE | --publish PACKAGE]');
    }
    const list = parseList(readFileSync(new URL('npm.txt', import.meta.url), 'utf8'));
    if (name && !list.includes(name)) throw new Error(`${name} is not in tools/release/npm.txt`);
    for (const each of name ? [name] : list) {
        const pkg = readJson(join(ROOT, 'packages', each, 'package.json'));
        const out = await published(pkg.name);
        const isOut = out.includes(pkg.version);
        console.log(`${pkg.name} ${pkg.version}: ${isOut ? 'out' : 'ready'} (npm has ${out.at(-1) ?? 'none'})`);
        if (name && isOut) throw new Error(`${pkg.name} ${pkg.version} is out; raise the version in packages/${name}/package.json`);
    }
    if (mode === '--verify') {
        const packed = await pack(name);
        for (const { path, size } of packed.files) console.log(`  ${String(size).padStart(9)}  ${path}`);
        for (const entry of await tryOut(packed)) console.log(`  installs, type checks and bundles: ${entry}`);
        cpSync(packed.tarball, join(OUT, `${name}.tgz`));
    }
    if (mode === '--publish') {
        execFileSync('npm', ['publish', join(OUT, `${name}.tgz`), '--access', 'public', '--provenance', '--ignore-scripts'], { stdio: 'inherit' });
    }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
    main(process.argv.slice(2)).catch((error) => {
        console.error(error.stdout || error.message);
        process.exitCode = 1;
    });
}
