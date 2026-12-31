// Which of the affected projects a pull request checks while the repo is moving
// over from GitLab. current.mjs finds what has moved.

import { packageName, reachedPackages } from './cargo.mjs';

const under = (path, folder) => `${path}/`.startsWith(`${folder.replace(/\/$/, '')}/`);

// The project with the deepest folder holding the file, or null for the root's.
function owner(projects, file) {
    let best = null;
    for (const p of projects) {
        if (p.source === '.' || !under(file, p.source)) continue;
        if (!best || p.source.length > best.source.length) best = p;
    }
    return best;
}

// Files that list every project or package. moon counts all Rust projects as affected
// by the Cargo ones, and moving any project in edits them.
const LISTS = new Set(['Cargo.lock', 'Cargo.toml', 'pnpm-lock.yaml', 'pnpm-workspace.yaml']);
const name = (file) => file.slice(file.lastIndexOf('/') + 1);
// Written by tools/guards/sync-cargo-workspace-stubs.py.
const isStub = (file) => name(file) === 'Cargo.workspace.toml';
const MANIFESTS = new Set(['Cargo.toml', 'package.json', 'version.toml']);

// The changed files that decide what to check: without the lists, unless dependencies
// are all that changed.
export function deciding(files) {
    const isList = (f) => LISTS.has(f) || isStub(f);
    if (files.every((f) => isList(f) || MANIFESTS.has(name(f)))) return files;
    return files.filter((f) => !isList(f));
}

// deciding() leaves the root Cargo files out of a change that also has source in
// it, so what a dependency change there reaches is found from their contents.
// `full` means it could be anything, and moon is to be given those files after all.
// `before` and `after` read a file at either end; `manifests` are every Cargo.toml.
export function cargoImpact({ files, projects, manifests, before, after }) {
    const roots = files.filter((f) => f === 'Cargo.toml' || f === 'Cargo.lock');
    const narrow = (ids) => ({ files: deciding(files), ids, full: false });
    if (!roots.length || deciding(files).length === files.length) return narrow([]);
    const names = reachedPackages({
        baseManifest: before('Cargo.toml'),
        headManifest: after('Cargo.toml'),
        baseLock: before('Cargo.lock'),
        headLock: after('Cargo.lock'),
    });
    const everything = { files: [...deciding(files), ...roots], ids: [], full: true };
    if (!names) return everything;
    if (!names.size) return narrow([]);
    const found = manifests
        .map((file) => ({ name: packageName(after(file)), id: owner(projects, file)?.id }))
        .filter((m) => names.has(m.name));
    if ([...names].some((n) => !found.some((m) => m.name === n && m.id))) return everything;
    return narrow([...new Set(found.map((m) => m.id).filter(Boolean))]);
}

// The projects whose folders hold a changed file.
export const changedProjects = (projects, files) =>
    new Set(files.map((f) => owner(projects, f)?.id).filter(Boolean));

// Those projects and everything built on them.
export function reach(projects, changed) {
    const found = new Set(changed);
    let size;
    do {
        size = found.size;
        for (const p of projects) if (p.dependencies.some((d) => found.has(d))) found.add(p.id);
    } while (found.size > size);
    return found;
}

// Takes the ids moon calls affected and returns those to check and those left out.
export function scope({ affected, projects, changedFiles, current }) {
    const byId = new Map(projects.map((p) => [p.id, p]));
    const changed = changedProjects(projects, changedFiles);
    // Only a folder written with a slash at its end takes in the projects below it:
    // apps/arcade has moved, and the old games inside it have not.
    const isCurrent = (p) => current.some((c) => (c.endsWith('/') ? under(p.source, c) : p.source === c));
    const moved = new Set([...changed].filter((id) => isCurrent(byId.get(id))));
    const keep = [];
    const skipped = [];
    for (const id of affected) {
        const p = byId.get(id);
        // An old game takes half an hour, and its GitLab copy replaces it.
        const usesMoved = () => !under(p.source, 'apps') && p.dependencies.some((d) => moved.has(d));
        const checked =
            !p ||
            p.source === '.' ||
            changed.has(id) ||
            isCurrent(p) ||
            usesMoved();
        (checked ? keep : skipped).push(id);
    }
    return { keep, skipped };
}
