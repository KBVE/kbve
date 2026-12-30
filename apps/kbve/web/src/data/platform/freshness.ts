import { readDocsFreshness } from './feed';
import { findRepoRoot } from './pins';

export const STALE_DAYS = 60;

let changed: Map<string, string> | undefined;

// YYYY-MM-DD the page's source last changed on main, from the weekly feed.
export function lastChanged(path: string): string | undefined {
	changed ??= new Map(
		(readDocsFreshness(findRepoRoot())?.pages ?? []).map((p) => [
			p.path,
			p.last_changed,
		]),
	);
	return changed.get(path);
}

export const isStale = (date: string, now = new Date()) =>
	(now.getTime() - Date.parse(date)) / 86_400_000 > STALE_DAYS;

export function applicationSource(pathname: string): string | undefined {
	const slug = pathname.match(/^\/application\/([^/]+)\/?$/)?.[1];
	return slug && `docs/application/${slug}.mdx`;
}
