#!/usr/bin/env node
/**
 * Post-process merger that consolidates per-pack `<ref>-{tabler,phosphor,
 * game}.mdx` files into a single base `<ref>.mdx` IconTerm with variants
 * from every source pack.
 *
 * Why: each per-pack codegen script (gen-tabler-icons / gen-phosphor-icons
 * / gen-gameicons) renames on collision so packs don't clobber each other.
 * The catalog ends up with `sword.mdx` (Lucide outline) plus
 * `sword-tabler.mdx`, `sword-phosphor.mdx`, `sword-game.mdx`. This pass
 * folds the suffix files' variants into the base mdx so a search for
 * "sword" lands on one page that shows every visual treatment side by
 * side.
 *
 * Algorithm:
 *   1. Walk icons/, find every `<ref>-<pack>.mdx` where `<pack>` is one
 *      of tabler / phosphor / game.
 *   2. If `<ref>.mdx` exists AND was generator-emitted (lucide /
 *      simple-icons-generated tag prefix or already merged), parse its
 *      frontmatter, append the suffix file's `icons[]` entries, merge
 *      `tags`, `categories`, `pagefindFilters`, and refresh the term
 *      description to advertise the multi-source coverage.
 *   3. Delete the suffix file.
 *   4. Hand-crafted bases (not generated) are left alone — assume the
 *      author chose to keep the variant separate.
 *
 * The merger is idempotent: re-running with no suffix files left does
 * nothing.
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import yaml from 'js-yaml';
import { slugFromSourceUrl } from './brand.mjs';
import { bodyKey } from './svg-normalise.mjs';
import { dedupeByBody, finishVariant } from './variant-finish.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const WORKSPACE_ROOT = path.resolve(__dirname, '../../../../../..');
const ICONS_DIR = path.resolve(
	WORKSPACE_ROOT,
	'apps/rareicon/web/astro/src/content/docs/icons',
);
const DEDUP_KEYS_FILE = path.resolve(__dirname, '../dedup-keys.json');
const args = process.argv.slice(2);
const dryRun = args.includes('--dry-run');

const PACK_SUFFIXES = [
	'tabler',
	'phosphor',
	'game',
	'hero',
	'octicon',
	'iconoir',
	'carbon',
	'material',
	'fluent',
	'mdi',
	'akar',
	'radix',
	'lab',
	'solar',
	'mingcute',
	'devicon',
	'logos',
];
const PACK_RE = new RegExp(`^(.+)-(${PACK_SUFFIXES.join('|')})\\.mdx$`);

/**
 * Parse an MDX file into `{ frontmatter, body }`. The frontmatter is the
 * raw YAML between the first two `---` lines; everything after is the
 * MDX body (imports + JSX).
 */
function readMdx(file) {
	const raw = fs.readFileSync(file, 'utf8');
	const m = raw.match(/^---\n([\s\S]*?)\n---\n([\s\S]*)$/);
	if (!m) return null;
	const fm = yaml.load(m[1]);
	return { frontmatter: fm, body: m[2], raw };
}

function writeMdx(file, frontmatter, body) {
	const fmYaml = yaml.dump(frontmatter, {
		lineWidth: -1, // keep long URLs on one line
		noRefs: true,
	});
	const out = `---\n${fmYaml}---\n${body}`;
	fs.writeFileSync(file, out);
}

/**
 * Determine whether the base mdx is generator-emitted and therefore
 * eligible for variant injection. Hand-crafted files (with their own
 * narrative bodies + curated frontmatter) are left untouched so the
 * merger never overwrites manual content.
 */
function isGenerated(frontmatter) {
	const tags = frontmatter?.tags ?? [];
	if (!Array.isArray(tags)) return false;
	const sentinel = (t) =>
		typeof t === 'string' &&
		(t === 'lucide' ||
			t === 'simple-icons-generated' ||
			t === 'tabler-generated' ||
			t === 'phosphor-generated' ||
			t === 'game-icons-generated' ||
			t === 'heroicons-generated' ||
			t === 'octicons-generated' ||
			t === 'iconoir-generated' ||
			t === 'carbon-generated' ||
			t === 'material-symbols-generated' ||
			t === 'fluent-generated' ||
			t === 'mdi-generated' ||
			t === 'akar-icons-generated' ||
			t === 'radix-icons-generated' ||
			t === 'lucide-lab-generated' ||
			t === 'solar-generated' ||
			t === 'mingcute-generated' ||
			t === 'devicon-generated' ||
			t === 'logos-generated' ||
			t === 'merged-multi-source');
	return tags.some(sentinel);
}

function isNamespaced(ref) {
	return (
		typeof ref === 'string' &&
		PACK_SUFFIXES.some((p) => ref === p || ref.startsWith(`${p}-`))
	);
}

function arrayMerge(a = [], b = []) {
	const out = Array.isArray(a) ? [...a] : [];
	for (const v of Array.isArray(b) ? b : []) {
		if (!out.includes(v)) out.push(v);
	}
	return out;
}

/**
 * Inject one suffix-pack term's icons[] entries into the base mdx
 * frontmatter. Mutates `base` in place; returns the count of variants
 * actually added (so duplicates by `ref` are skipped — re-running stays
 * idempotent).
 */
function mergeFrontmatter(base, suffix, pack) {
	let added = 0;
	// A base promoted from this same pack already holds the pack's variants
	// under their own refs, and the incoming file is the pack's fresh output
	// for that term. Namespacing it would add every variant a second time
	// (`campfire#outline` beside `campfire#tabler-outline`), so it refreshes
	// them in place instead.
	const samePack =
		base.tags?.[0] !== undefined && base.tags[0] === suffix.tags?.[0];
	const baseRefs = new Set(
		(base.icons ?? []).map((i) => i?.ref).filter(Boolean),
	);
	const incoming = suffix.icons ?? [];
	const remapped = incoming.map((variant) => {
		const ref = variant?.ref ?? pack;
		// Namespace incoming variant refs with the pack name so the term
		// can carry e.g. "outline" (lucide) + "outline" (tabler) without
		// the second collapsing into the first.
		const namespacedRef =
			samePack || ref === pack || ref.startsWith(`${pack}-`)
				? ref
				: `${pack}-${ref}`;
		// The host term's default_license describes only its own pack, so a
		// variant arriving from another pack keeps the licence it came with.
		const license = variant?.license ?? suffix.default_license;
		return { ...variant, ref: namespacedRef, ...(license && { license }) };
	});
	// A base promoted from a suffix file is never regenerated in place, so
	// when the same pack's fresh output arrives its licence supersedes the
	// one the base was promoted with.
	if (samePack && suffix.default_license) {
		base.default_license = suffix.default_license;
	}
	for (const v of remapped) {
		if (baseRefs.has(v.ref)) {
			// The variant was merged on an earlier run; the incoming copy is the
			// generator's current word on it, SVG and licence alike.
			const at = base.icons.findIndex((i) => i?.ref === v.ref);
			base.icons[at] = v;
			continue;
		}
		base.icons = base.icons ?? [];
		// Another pack drew the same SVG (Tabler and Lucide share geometry,
		// a pack lists one glyph under two names): one copy is enough.
		const key = bodyKey(v.svg_body ?? '');
		if (base.icons.some((i) => bodyKey(i?.svg_body ?? '') === key)) continue;
		base.icons.push(v);
		baseRefs.add(v.ref);
		added++;
	}
	// The base's own variants are the pack its default_license describes;
	// stamp them so the term holds one licence per variant once it is mixed.
	for (const v of base.icons ?? []) {
		if (!v || !base.default_license || isNamespaced(v.ref)) continue;
		if (!v.license || samePack) v.license = base.default_license;
	}
	if (samePack) return added;

	// Tag + category merge
	base.tags = arrayMerge(base.tags, suffix.tags);
	if (!base.tags.includes('merged-multi-source')) {
		base.tags.push('merged-multi-source');
	}
	base.categories = arrayMerge(base.categories, suffix.categories);
	base.pagefindFilters = arrayMerge(
		base.pagefindFilters,
		suffix.pagefindFilters,
	);

	// Refresh description to advertise multi-source coverage when
	// variants land in plurality. Keep the original wording verbatim
	// when only one source is present.
	const total = base.icons?.length ?? 0;
	if (total > 1) {
		base.description = `${base.name ?? base.ref ?? 'Icon'} glyph with ${total} variants from multiple FOSS icon libraries — recolor via currentColor.`;
	}

	return added;
}

/**
 * Build a stable concept-keyed dedup ledger. For each base ref the
 * catalog ends up holding, record which upstream pack contributed which
 * source slug — i.e. `{ "sword": { "lucide": "sword", "tabler": "sword",
 * "phosphor": "sword", "game": "broadsword" } }`.
 *
 * The ledger is committed to git (`apps/rareicon/web/codegen/icons/
 * dedup-keys.json`) so re-runs of the codegen pipeline stay deterministic
 * and merges are auditable — a reviewer can grep the ledger to see what
 * a "sword" page actually pulls from upstream.
 */
function loadLedger() {
	if (!fs.existsSync(DEDUP_KEYS_FILE)) return {};
	try {
		return JSON.parse(fs.readFileSync(DEDUP_KEYS_FILE, 'utf8'));
	} catch {
		return {};
	}
}

function writeLedger(ledger) {
	const sorted = {};
	// `synonyms` carries a curated alias map (`{ ref: [...aliases] }`)
	// distinct from the per-concept pack-source entries below — keep it
	// pinned at the top so reviewers find it first.
	if (ledger['synonyms'] && typeof ledger['synonyms'] === 'object') {
		const synonymsSorted = {};
		const synKeys = Object.keys(ledger['synonyms']).sort();
		for (const sk of synKeys) {
			const arr = ledger['synonyms'][sk];
			synonymsSorted[sk] = Array.isArray(arr)
				? Array.from(new Set(arr)).sort()
				: arr;
		}
		sorted['synonyms'] = synonymsSorted;
	}
	for (const k of Object.keys(ledger).sort()) {
		if (k === 'synonyms') continue;
		const inner = ledger[k];
		if (!inner || typeof inner !== 'object') continue;
		const sortedInner = {};
		for (const ik of Object.keys(inner).sort()) sortedInner[ik] = inner[ik];
		sorted[k] = sortedInner;
	}
	const json = JSON.stringify(sorted, null, '\t').replace(
		/\[\n\s*([^[\]{}]*?)\n\s*\]/g,
		(_, items) => `[${items.split(/,\n\s*/).join(', ')}]`,
	);
	fs.writeFileSync(DEDUP_KEYS_FILE, json + '\n');
}

/**
 * Best-effort guess at the upstream pack-source slug a variant came from.
 * Variant frontmatter doesn't carry the original slug verbatim, so fall
 * back to the ref + namespace the per-pack codegen wrote.
 */
function recordVariantOrigin(ledger, baseRef, pack, variantOrSourceSlug) {
	if (!ledger[baseRef]) ledger[baseRef] = {};
	ledger[baseRef][pack] = variantOrSourceSlug;
}

// Variant tags[0] is the pack id every generator writes.
const KNOWN_PACKS = new Set([
	'lucide',
	'simple-icons',
	'tabler',
	'phosphor',
	'game-icons',
	'heroicons',
	'octicons',
	'iconoir',
	'material-symbols',
	'fluent',
	'mdi',
	'akar-icons',
	'radix-icons',
	'lucide-lab',
	'solar',
	'mingcute',
	'logos',
	'devicon',
	'carbon',
]);

function variantSlug(term, v) {
	const url = v.license?.source_url ?? term.default_license?.source_url;
	const slug = slugFromSourceUrl(url);
	// Lucide variants share their term's source_url once merged, so a
	// sibling's slug is rebuilt from the group root and its own ref.
	if (v.tags?.[0] === 'lucide' && v.ref !== 'outline') return `${slug}-${v.ref}`;
	return slug;
}

// Variants the normaliser will not touch, listed for a person to judge.
const review = { transform: [], multicolour: [] };

function finishTerm(term, termRef) {
	const before = JSON.stringify(term);
	const finished = (term.icons ?? []).map((v) => {
		const pack = v?.tags?.[0];
		if (!KNOWN_PACKS.has(pack) || typeof v.svg_body !== 'string') return v;
		const f = finishVariant({
			svg: v.svg_body,
			pack,
			slug: variantSlug(term, v),
			termRef,
			variantRef: v.ref,
			style: v.style,
			render: v.render ?? {},
			viewbox: v.viewbox,
			sizes: v.recommended_sizes,
			tags: v.tags,
		});
		if (f.report.transforms) review.transform.push(`${termRef}#${v.ref}`);
		if (f.report.multicolour && !f.trademark) review.multicolour.push(`${termRef}#${v.ref}`);
		return {
			...v,
			style: f.style,
			render: f.render,
			recommended_sizes: f.sizes,
			tags: f.tags,
			svg_body: v.svg_body.endsWith('\n') ? `${f.svg}\n` : f.svg,
		};
	});
	const kept = dedupeByBody(finished);
	const dropped = finished.length - kept.length;
	term.icons = kept;
	if (kept.some((v) => v.tags?.includes('trademark'))) {
		term.categories = arrayMerge(term.categories, ['brand']);
	}
	const MULTI = / glyph with \d+ variants from multiple FOSS icon libraries — .*$/;
	if (typeof term.description === 'string' && MULTI.test(term.description)) {
		const fixed = kept.every((v) => v.render?.uses_current_color !== false)
			? 'recolor via currentColor.'
			: 'recolor via currentColor, except fixed-colour marks.';
		term.description = term.description.replace(
			MULTI,
			` glyph with ${kept.length} variants from multiple FOSS icon libraries — ${fixed}`,
		);
	}
	return { changed: JSON.stringify(term) !== before, dropped };
}

/**
 * Every generator-owned term is finished once more after merging: merged
 * and promoted terms are never regenerated in place (their Lucide variants
 * included), so this is where they pick up normalisation, render, size and
 * trademark fixes. A pack-written file should already be finished; one that
 * is not is reported, not rewritten, since rewriting it in block style would
 * take it out of its pack's regen.
 */
function finaliseCatalog() {
	let rewritten = 0;
	let dropped = 0;
	const drift = [];
	for (const f of fs.readdirSync(ICONS_DIR).sort()) {
		if (!f.endsWith('.mdx') || f === 'index.mdx') continue;
		const file = path.join(ICONS_DIR, f);
		if (fs.statSync(file).isDirectory()) continue;
		const doc = readMdx(file);
		if (!doc || !isGenerated(doc.frontmatter)) continue;
		const result = finishTerm(doc.frontmatter, f.replace(/\.mdx$/, ''));
		if (!result.changed) continue;
		if (/^tags: \[/m.test(doc.raw)) {
			drift.push(f);
			continue;
		}
		dropped += result.dropped;
		rewritten++;
		if (!dryRun) writeMdx(file, doc.frontmatter, doc.body);
	}
	return { rewritten, drift, dropped };
}

function main() {
	if (!fs.existsSync(ICONS_DIR)) {
		console.error(`icons dir not found: ${ICONS_DIR}`);
		process.exit(1);
	}

	const ledger = loadLedger();

	let merged = 0;
	let variantsAdded = 0;
	let skippedHandCrafted = 0;
	let skippedNoBase = 0;

	for (const f of fs.readdirSync(ICONS_DIR).sort()) {
		const m = f.match(PACK_RE);
		if (!m) continue;
		const baseRef = m[1];
		const pack = m[2];
		const suffixFile = path.join(ICONS_DIR, f);
		const baseFile = path.join(ICONS_DIR, `${baseRef}.mdx`);

		const suffixDoc = readMdx(suffixFile);
		if (!suffixDoc) continue;

		// Track origin even when promoting to a fresh base (no Lucide
		// existed for this concept) so the ledger captures pack-only refs.
		const sourceSlug =
			suffixDoc.frontmatter?.search?.keywords?.[0] ?? baseRef;

		if (!fs.existsSync(baseFile)) {
			const newPath = path.join(ICONS_DIR, `${baseRef}.mdx`);
			suffixDoc.frontmatter.ref = baseRef;
			if (!dryRun) {
				writeMdx(newPath, suffixDoc.frontmatter, suffixDoc.body);
				fs.unlinkSync(suffixFile);
			}
			recordVariantOrigin(ledger, baseRef, pack, sourceSlug);
			skippedNoBase++;
			continue;
		}

		const baseDoc = readMdx(baseFile);
		if (!baseDoc) continue;

		if (!isGenerated(baseDoc.frontmatter)) {
			skippedHandCrafted++;
			continue;
		}

		const samePack =
			baseDoc.frontmatter.tags?.[0] === suffixDoc.frontmatter.tags?.[0];
		const added = mergeFrontmatter(
			baseDoc.frontmatter,
			suffixDoc.frontmatter,
			pack,
		);
		variantsAdded += added;
		merged++;
		if (!samePack) recordVariantOrigin(ledger, baseRef, pack, sourceSlug);

		if (!dryRun) {
			writeMdx(baseFile, baseDoc.frontmatter, baseDoc.body);
			fs.unlinkSync(suffixFile);
		}
	}

	// Walk the catalog to backfill ledger entries for already-merged
	// terms (terms that carried `merged-multi-source` from a prior run
	// but never had their origin recorded because the suffix files were
	// already consolidated).
	for (const f of fs.readdirSync(ICONS_DIR).sort()) {
		if (!f.endsWith('.mdx') || f === 'index.mdx') continue;
		const baseRef = f.replace(/\.mdx$/, '');
		// Skip suffix-named files
		if (PACK_RE.test(f)) continue;
		const doc = readMdx(path.join(ICONS_DIR, f));
		if (!doc?.frontmatter?.tags?.includes?.('merged-multi-source'))
			continue;
		if (!ledger[baseRef]) ledger[baseRef] = {};
		// Record source pack from the variant's own ref namespace
		// (e.g. variant ref "tabler-outline" → pack "tabler").
		for (const variant of doc.frontmatter.icons ?? []) {
			const ref = variant?.ref;
			if (typeof ref !== 'string') continue;
			const dash = ref.indexOf('-');
			if (dash <= 0) continue;
			const packName = ref.slice(0, dash);
			if (!ledger[baseRef][packName]) {
				ledger[baseRef][packName] = baseRef;
			}
		}
	}

	if (!dryRun) writeLedger(ledger);

	const { rewritten, drift, dropped } = finaliseCatalog();
	console.log(
		`rewrote ${rewritten} merged terms, dropped ${dropped} duplicate variants${dryRun ? ' (dry-run)' : ''}`,
	);
	if (review.transform.length) {
		console.log(`  transform left in place (not flattened): ${review.transform.join(', ')}`);
	}
	if (review.multicolour.length) {
		console.log(`  multicolour, not a trademark, not recoloured: ${review.multicolour.join(', ')}`);
	}
	if (drift.length) {
		console.warn(
			`  ! ${drift.length} generator-written terms differ from their finished form: ${drift.join(', ')}`,
		);
	}

	const conceptsTracked = Object.keys(ledger).length;
	console.log(
		`merged ${merged} files (${variantsAdded} new variants), promoted ${skippedNoBase} suffix-only files to base ref, skipped ${skippedHandCrafted} hand-crafted bases${dryRun ? ' (dry-run)' : ''}`,
	);
	console.log(`dedup ledger: ${conceptsTracked} concepts tracked`);
}

main();
