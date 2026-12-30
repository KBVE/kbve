// Which of the affected projects a pull request checks while the repo is moving
// over from GitLab. current.mjs finds what has moved.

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

// The entries of a Cargo.lock that come from outside the repo.
const outside = (lock) =>
    lock
        .split('[[package]]')
        .filter((entry) => /^source = /m.test(entry))
        .map((entry) => entry.trim())
        .sort()
        .join('\n');

export const sameOutsidePackages = (before, after) => outside(before) === outside(after);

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
// `lockIsLocal` says that Cargo.lock changed for this repo's own crates only. moon
// counts every crate as affected then, so a change to crates alone is followed here.
export function scope({ affected, projects, changedFiles, current, lockIsLocal = false }) {
    const byId = new Map(projects.map((p) => [p.id, p]));
    const changed = changedProjects(projects, changedFiles);
    // Only a folder written with a slash at its end takes in the projects below it:
    // apps/arcade has moved, and the old games inside it have not.
    const isCurrent = (p) => current.some((c) => (c.endsWith('/') ? under(p.source, c) : p.source === c));
    const moved = new Set([...changed].filter((id) => isCurrent(byId.get(id))));
    const cratesOnly = changedFiles.every(
        (f) => f === 'Cargo.lock' || owner(projects, f)?.source.startsWith('crates/'),
    );
    const reached = lockIsLocal && cratesOnly && changed.size > 0 ? reach(projects, changed) : null;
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
            ((!reached || reached.has(id)) && (isCurrent(p) || usesMoved()));
        (checked ? keep : skipped).push(id);
    }
    return { keep, skipped };
}
