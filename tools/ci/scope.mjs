// Which of the affected projects a pull request checks while the repo is moving
// over from GitLab. See current.txt for the rule.

export function parseCurrent(text) {
    return text
        .split('\n')
        .map((l) => l.trim())
        .filter((l) => l && !l.startsWith('#'));
}

const under = (path, folder) => path === folder || path.startsWith(`${folder.replace(/\/$/, '')}/`);

// The project with the deepest folder holding the file, or null for the root's.
function owner(projects, file) {
    let best = null;
    for (const p of projects) {
        if (p.source === '.' || !under(file, p.source)) continue;
        if (!best || p.source.length > best.source.length) best = p;
    }
    return best;
}

// Takes the ids moon calls affected and returns those to check and those left out.
export function scope({ affected, projects, changedFiles, current }) {
    const byId = new Map(projects.map((p) => [p.id, p]));
    const changed = new Set(changedFiles.map((f) => owner(projects, f)?.id).filter(Boolean));
    const isCurrent = (p) => current.some((c) => under(p.source, c));
    const moved = new Set([...changed].filter((id) => isCurrent(byId.get(id))));
    const keep = [];
    const skipped = [];
    for (const id of affected) {
        const p = byId.get(id);
        const checked =
            !p ||
            p.source === '.' ||
            changed.has(id) ||
            isCurrent(p) ||
            p.dependencies.some((d) => moved.has(d));
        (checked ? keep : skipped).push(id);
    }
    return { keep, skipped };
}
