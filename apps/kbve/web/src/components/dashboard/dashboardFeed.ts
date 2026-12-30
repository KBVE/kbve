import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { findRepoRoot } from '@/data/platform/pins';

/** A committed feed as the build sees it; null when it is absent or unreadable. */
export function readFeed<T>(name: string, view: (raw: unknown) => T | null): T | null {
	try {
		const file = join(findRepoRoot(), 'apps/kbve/web/public/data/dashboard', `${name}.json`);
		return view(JSON.parse(readFileSync(file, 'utf8')));
	} catch {
		return null;
	}
}
