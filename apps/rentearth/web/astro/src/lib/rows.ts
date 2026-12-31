import { existsSync } from 'node:fs';
import { dirname, join } from 'node:path';

function root(from: string): string {
	if (existsSync(join(from, 'pnpm-workspace.yaml'))) return from;
	const up = dirname(from);
	if (up === from) throw new Error('no workspace root above the build');
	return root(up);
}

const docs = join(root(process.cwd()), 'docs');

// The databases kbve.com has pages for; a row of another is named, not linked.
const PAGED = new Set(['mapdb', 'npcdb', 'itemdb', 'professiondb', 'vehicledb', 'dialoguedb']);

export type Db = 'mapdb' | 'npcdb' | 'itemdb' | 'vehicledb' | 'dialoguedb' | 'professiondb';

/** A row's page on kbve.com, or null where kbve.com has none; a row that is not there fails the build. */
export function row(db: Db, id: string): string | null {
	const at = (p: string) => ['.mdx', '.md'].some((x) => existsSync(p + x));
	if (!at(join(docs, db, id)) && !at(join(docs, db, id, 'index'))) throw new Error(`docs/${db} has no row ${id}`);
	return PAGED.has(db) ? `https://kbve.com/${db}/${id}/` : null;
}
