/**
 * Catalog file I/O shared by the pack generators.
 *
 * A pack deletes the files it wrote last run and writes them afresh, so any
 * frontmatter key a person or another commit added to one of those files
 * (`featured`, say) used to vanish on the next regen. The clean records every
 * top-level key the generators do not own, and the write puts it back in the
 * same place, so a regen reproduces the committed file.
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WORKSPACE_ROOT = path.resolve(__dirname, '../../../../../..');

export const ICONS_DIR = path.resolve(
	WORKSPACE_ROOT,
	'apps/rareicon/web/astro/src/content/docs/icons',
);

// Every top-level key a pack template writes. Anything else in a generated
// file was put there by hand and survives the regen.
const OWNED_KEYS = new Set([
	'ref',
	'name',
	'title',
	'description',
	'primary_category',
	'categories',
	'tags',
	'search',
	'default_license',
	'default_offering',
	'icons',
	'pagefindFilters',
]);

const preserved = new Map();

function frontmatterLines(raw) {
	const m = raw.match(/^---\n([\s\S]*?)\n---\n/);
	return m ? m[1].split('\n') : null;
}

// Top-level key blocks in source order: a key line plus its indented or
// list continuation lines.
function keyBlocks(lines) {
	const blocks = [];
	for (const line of lines) {
		const key = /^([A-Za-z_][\w-]*):/.exec(line)?.[1];
		if (key) blocks.push({ key, lines: [line] });
		else if (blocks.length) blocks[blocks.length - 1].lines.push(line);
	}
	return blocks;
}

function handSetBlocks(raw) {
	const lines = frontmatterLines(raw);
	if (!lines) return [];
	const out = [];
	let after = null;
	for (const block of keyBlocks(lines)) {
		if (OWNED_KEYS.has(block.key)) after = block.key;
		else out.push({ after, text: block.lines.join('\n') });
	}
	return out;
}

/**
 * Delete every file whose first top-level tag starts with `genTag` written in
 * the generators' flow style. Block-style files are merger output and are
 * left for the merger to refresh. The match is a prefix on purpose: Lucide
 * runs first and clears `lucide-lab-generated` files too, so a Lucide root
 * claims its ref before Lucide Lab lands beside it as a `-lab` variant.
 */
export function cleanGenerated(genTag, { dryRun = false } = {}) {
	if (!fs.existsSync(ICONS_DIR)) return 0;
	const re = new RegExp(`^tags: \\[${genTag}`, 'm');
	let removed = 0;
	for (const f of fs.readdirSync(ICONS_DIR).sort()) {
		if (!f.endsWith('.mdx') || f === 'index.mdx') continue;
		const p = path.join(ICONS_DIR, f);
		if (fs.statSync(p).isDirectory()) continue;
		const raw = fs.readFileSync(p, 'utf8');
		if (!re.test(raw.slice(0, 800))) continue;
		const keep = handSetBlocks(raw);
		if (keep.length) preserved.set(f, keep);
		if (!dryRun) fs.unlinkSync(p);
		removed++;
	}
	return removed;
}

function restoreHandSet(file, mdx) {
	const keep = preserved.get(file);
	if (!keep) return mdx;
	const m = mdx.match(/^---\n([\s\S]*?)\n---\n/);
	if (!m) return mdx;
	const blocks = keyBlocks(m[1].split('\n'));
	for (const { after, text } of keep) {
		const at = after ? blocks.findIndex((b) => b.key === after) : -1;
		blocks.splice(at + 1, 0, { key: null, lines: [text] });
	}
	preserved.delete(file);
	const fm = blocks.map((b) => b.lines.join('\n')).join('\n');
	return `---\n${fm}\n---\n${mdx.slice(m[0].length)}`;
}

export function writeTerm(ref, mdx, { dryRun = false } = {}) {
	const file = `${ref}.mdx`;
	const out = restoreHandSet(file, mdx);
	if (!dryRun) fs.writeFileSync(path.join(ICONS_DIR, file), out);
	return out;
}
