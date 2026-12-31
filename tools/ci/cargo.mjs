// Which workspace packages a change to the root Cargo.toml or Cargo.lock reaches,
// so that adding a member stays narrow and changing a dependency does not.
// Read by hand because the Plan job runs before any package is installed.

// `full.dotted.key` -> value, without comments or layout.
function parseManifest(text) {
    const entries = new Map();
    let table = '';
    let statement = '';
    let depth = 0;
    for (const line of text.split(/\r?\n/)) {
        if (line.includes('"""') || line.includes("'''")) throw new Error('multi-line string in Cargo.toml');
        // Strings are matched first, so a `#` or bracket inside one is left alone.
        for (const [token] of line.matchAll(/"(?:\\.|[^"\\])*"|'[^']*'|#.*|\s+|./g)) {
            if (token.startsWith('#')) break;
            if (/^\s/.test(token)) continue;
            if (token === '[' || token === '{') depth++;
            if (token === ']' || token === '}') {
                depth--;
                statement = statement.replace(/,$/, '');
            }
            statement += token;
        }
        if (depth > 0 || !statement) continue;
        if (statement.startsWith('[')) {
            table = statement.replace(/["'[\]]/g, '');
        } else {
            const at = statement.indexOf('=');
            if (at < 0) throw new Error(`cannot read Cargo.toml line: ${statement}`);
            const key = statement.slice(0, at).replace(/["']/g, '');
            entries.set(table ? `${table}.${key}` : key, statement.slice(at + 1));
        }
        statement = '';
    }
    if (depth !== 0 || statement) throw new Error('cannot read Cargo.toml to its end');
    return entries;
}

const MEMBERSHIP = new Set(['workspace.members', 'workspace.exclude', 'workspace.default-members']);
const dependencyKey = (path) => path.match(/^workspace\.dependencies\.([^.]+)/)?.[1];

// The crates whose [workspace.dependencies] entry changed or went away, or null
// when something else changed that any member may inherit.
function changedDependencies(before, after) {
    const base = parseManifest(before);
    const head = parseManifest(after);
    const keys = new Set();
    for (const path of new Set([...base.keys(), ...head.keys()])) {
        if (MEMBERSHIP.has(path) || base.get(path) === head.get(path)) continue;
        const key = dependencyKey(path);
        if (!key) return null;
        keys.add(key);
    }
    const names = new Set();
    for (const key of keys) {
        const of = (entries) => [...entries].filter(([path]) => dependencyKey(path) === key);
        // Nothing could inherit a new entry without its own manifest changing.
        if (!of(base).length) continue;
        names.add(key);
        for (const [path, value] of [...of(base), ...of(head)]) {
            const renamed = path.endsWith('.package')
                ? value.slice(1, -1)
                : value.match(/[{,]package=["']([^"']+)/)?.[1];
            if (renamed) names.add(renamed);
        }
    }
    return names;
}

function parseLock(text) {
    if ([...text.matchAll(/^\[.*$/gm)].some(([section]) => section.trim() !== '[[package]]')) {
        throw new Error('unsupported Cargo.lock section');
    }
    const packages = text
        .replace(/\r/g, '')
        .split(/^(?=\[)/m)
        .filter((block) => block.startsWith('[[package]]'))
        .map((block) => {
            const fields = block
                .replace(/^\[\[package\]\]\s*$/m, '')
                .replace(/^dependencies\s*=\s*\[[\s\S]*?\]/m, '');
            if (
                fields.split('\n').some(
                    (line) =>
                        !/^\s*(?:#.*)?$/.test(line) &&
                        !/^(?:name|version|source|checksum)\s*=\s*"[^"\\]*"\s*(?:#.*)?$/.test(line),
                )
            ) {
                throw new Error('unsupported Cargo.lock package field');
            }
            const field = (key) => block.match(new RegExp(`^${key}\\s*=\\s*"([^"]*)"`, 'm'))?.[1] ?? '';
            const list = block.match(/^dependencies\s*=\s*\[([^\]]*)\]/m)?.[1] ?? '';
            return {
                name: field('name'),
                version: field('version'),
                source: field('source'),
                checksum: field('checksum'),
                dependencies: [...list.matchAll(/"([^"]+)"/g)].map((m) => m[1]),
            };
        });
    if (!packages.length) throw new Error('no packages in Cargo.lock');
    const byName = Map.groupBy(packages, (p) => p.name);
    // A dependency is written `name`, or with as much of `version (source)` as
    // it takes to tell two apart, so it is resolved before anything is compared.
    for (const p of packages) {
        p.dependencies = p.dependencies.map((ref) => {
            const [name, version, source] = ref.split(' ');
            const found = (byName.get(name) ?? []).filter(
                (d) =>
                    (!version || d.version === version) &&
                    (!source || `(${d.source.split('#')[0]})` === source),
            );
            if (found.length !== 1) throw new Error(`Cargo.lock cannot resolve ${ref}`);
            return found[0];
        });
    }
    return packages;
}

// A workspace package's own version is not part of what it is built from.
const identity = (p) => (p.source ? `${p.name} ${p.version} ${p.source} ${p.checksum}` : p.name);

// Everything a package is built from, as one comparable string.
function closure(start) {
    const seen = new Set([start]);
    const edges = [];
    for (const p of seen) {
        for (const d of p.dependencies) {
            edges.push(`${identity(p)} > ${identity(d)}`);
            seen.add(d);
        }
    }
    return edges.sort().join('\n');
}

// The names of the workspace packages reached, or null for all of them.
export function reachedPackages({ baseManifest, headManifest, baseLock, headLock }) {
    const dependencies = changedDependencies(baseManifest, headManifest);
    if (!dependencies) return null;
    const local = (text) => parseLock(text).filter((p) => !p.source);
    const base = local(baseLock);
    const head = local(headLock);
    const found = new Set();
    // A requirement or feature edit need not move the lock at all.
    for (const p of [...base, ...head]) {
        if (p.dependencies.some((d) => dependencies.has(d.name))) found.add(p.name);
    }
    const before = new Map(base.map((p) => [p.name, closure(p)]));
    for (const p of head) {
        if (before.get(p.name) !== closure(p)) found.add(p.name);
    }
    return found;
}

export function packageName(manifest) {
    const table = manifest.split(/^\s*(?=\[)/m).find((t) => t.startsWith('[package]'));
    return table?.match(/^\s*name\s*=\s*["']([^"']+)/m)?.[1] ?? null;
}
