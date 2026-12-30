#!/usr/bin/env node
/**
 * Read-only audit of every SVG variant the RareIcon catalog ships.
 *
 *   node apps/rareicon/web/codegen/icons/audit.mjs [--out <path>]
 *
 * Writes audit.json beside this file. The verdicts feed two decisions the
 * MDX alone cannot answer: whether a variant may ship inside a commercial
 * game as a relic (licence + trademark), and whether a re-run of the
 * scraper needs to normalise it (quality).
 *
 * The licence a variant is shown under is its own `license` block, falling
 * back to the term's default_license, which describes only the term's base
 * pack. It is checked against the licence of the pack that produced the
 * variant, so a variant merged in from another pack without its licence
 * shows up as a mismatch.
 */
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { auditSvg } from './scripts/svg-analyse.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WORKSPACE_ROOT = path.resolve(__dirname, '../../../../..');
const ICONS_DIR = path.join(
	WORKSPACE_ROOT,
	'apps/rareicon/web/astro/src/content/docs/icons',
);
const args = process.argv.slice(2);
const outIdx = args.indexOf('--out');
const OUT_FILE =
	outIdx >= 0 ? path.resolve(args[outIdx + 1]) : path.join(__dirname, 'audit.json');

// js-yaml is the codegen's own dependency, but node_modules here is usually
// cleaned after a regen; the root pnpm store keeps a copy for the site.
async function loadYaml() {
	try {
		return (await import('js-yaml')).default;
	} catch {}
	const store = path.join(WORKSPACE_ROOT, 'node_modules/.pnpm');
	const hit = fs.existsSync(store)
		? fs.readdirSync(store).filter((d) => /^js-yaml@4\./.test(d)).sort().pop()
		: null;
	if (!hit) {
		throw new Error(
			'js-yaml not found: run `pnpm install --ignore-workspace` in this directory',
		);
	}
	const req = createRequire(path.join(store, hit, 'node_modules/js-yaml/'));
	return req('js-yaml');
}

// ---------------------------------------------------------------------------
// Pack registry. Licences mirror what the generators stamp into MDX
// (scripts/gen-*.mjs); `note` records where that record is thinner than the
// licence actually demands.

const PACKS = {
	lucide: { license: 'isc', author: 'Lucide Contributors', line: 'Lucide (https://lucide.dev/) — ISC License' },
	'lucide-lab': { license: 'isc', author: 'Lucide contributors', line: 'Lucide Lab (https://lucide.dev/lab) — ISC License' },
	tabler: { license: 'mit', author: 'Paweł Kuna', line: 'Tabler Icons (https://tabler.io/icons) — MIT License' },
	phosphor: { license: 'mit', author: 'Phosphor Icons', line: 'Phosphor Icons (https://phosphoricons.com/) — MIT License' },
	heroicons: { license: 'mit', author: 'Refactoring UI Inc.', line: 'Heroicons (https://heroicons.com/) — MIT License' },
	octicons: { license: 'mit', author: 'GitHub Inc.', line: 'Octicons (https://primer.style/foundations/icons) — MIT License' },
	iconoir: { license: 'mit', author: 'Iconoir contributors', line: 'Iconoir (https://iconoir.com/) — MIT License' },
	fluent: { license: 'mit', author: 'Microsoft Corporation', line: 'Fluent UI System Icons — MIT License' },
	'akar-icons': { license: 'mit', author: 'Arturo Wibawa', line: 'Akar Icons (https://akaricons.com/) — MIT License' },
	'radix-icons': { license: 'mit', author: 'WorkOS / Radix UI', line: 'Radix Icons (https://www.radix-ui.com/icons) — MIT License' },
	carbon: { license: 'apache_2', author: 'IBM Corp.', line: 'Carbon Icons — Apache 2.0' },
	'material-symbols': { license: 'apache_2', author: 'Google LLC', line: 'Material Symbols (https://fonts.google.com/icons) — Apache 2.0' },
	mdi: { license: 'apache_2', author: 'Pictogrammers contributors', line: 'Material Design Icons (https://pictogrammers.com/library/mdi/) — Apache 2.0' },
	mingcute: { license: 'apache_2', author: 'MingCute Design', line: 'MingCute Icons (https://www.mingcute.com/) — Apache 2.0' },
	solar: {
		license: 'cc_by',
		version: '4.0',
		author: '480 Design',
		line: 'Solar Icons (https://solar-icons.com/) — CC BY 4.0 — 480 Design',
	},
	'game-icons': {
		license: 'cc_by',
		version: '3.0',
		author: 'Game Icons contributors',
		line: 'Game Icons (https://game-icons.net/) — CC BY 3.0',
		note: 'CC BY 3.0 credits the individual artist (Lorc, Delapouite, ...), so the credit is complete only when the variant names one',
		per_artist: true,
	},
	'simple-icons': {
		license: 'cc0',
		author: 'Simple Icons contributors',
		line: 'Simple Icons (https://simpleicons.org/) — CC0',
		brand: true,
		note: 'CC0 covers the SVG data only; every glyph is a third-party trademark',
	},
	logos: {
		license: 'cc0',
		author: 'Gil Barbara',
		line: 'SVG Logos (https://svgporn.com/) — CC0',
		brand: true,
		note: 'CC0 per the Iconify bundle; every glyph is a third-party trademark',
	},
	devicon: {
		license: 'mit',
		author: 'Devicon contributors',
		line: 'Devicon (https://devicon.dev/) — MIT License',
		brand: true,
		note: 'MIT covers the repository; the logos remain their owners\' trademarks',
	},
};

// Variant refs the merger namespaced with a filename suffix.
const SUFFIX_TO_PACK = {
	tabler: 'tabler', phosphor: 'phosphor', game: 'game-icons', hero: 'heroicons',
	octicon: 'octicons', iconoir: 'iconoir', carbon: 'carbon', material: 'material-symbols',
	fluent: 'fluent', mdi: 'mdi', akar: 'akar-icons', radix: 'radix-icons', lab: 'lucide-lab',
	solar: 'solar', mingcute: 'mingcute', devicon: 'devicon', logos: 'logos',
};
const GENTAG_TO_PACK = {
	lucide: 'lucide',
	'simple-icons-generated': 'simple-icons',
	'game-icons-generated': 'game-icons',
	'tabler-generated': 'tabler',
	'phosphor-generated': 'phosphor',
	'heroicons-generated': 'heroicons',
	'octicons-generated': 'octicons',
	'iconoir-generated': 'iconoir',
	'carbon-generated': 'carbon',
	'material-symbols-generated': 'material-symbols',
	'fluent-generated': 'fluent',
	'mdi-generated': 'mdi',
	'akar-icons-generated': 'akar-icons',
	'radix-icons-generated': 'radix-icons',
	'lucide-lab-generated': 'lucide-lab',
	'solar-generated': 'solar',
	'mingcute-generated': 'mingcute',
	'devicon-generated': 'devicon',
	'logos-generated': 'logos',
};

const PERMISSIVE = new Set(['cc0', 'mit', 'isc', 'apache_2', 'ofl', 'bsd_2', 'bsd_3', 'unlicense', 'wtfpl']);
const ATTRIBUTION = new Set(['cc_by']);
const NOTICE = new Set(['mit', 'isc', 'apache_2', 'bsd_2', 'bsd_3', 'ofl']);

// Marks that are trademarks even when drawn by a general-purpose pack (Lucide
// still ships its deprecated brand glyphs; Carbon and Octicons carry their
// owners' logos). Only unambiguous names: `apple` in this catalog is the
// fruit, `x` is a close glyph.
const BRAND_REFS = new Set([
	'chromium', 'chrome', 'codepen', 'codesandbox', 'dribbble', 'facebook', 'figma', 'framer',
	'github', 'gitlab', 'instagram', 'linkedin', 'pocket', 'slack', 'trello', 'twitch',
	'twitter', 'youtube', 'logo-github', 'mark-github', 'watson', 'cloud-foundry',
	'steam', 'discord', 'python', 'react', 'docker', 'itch',
]);
const BRAND_REF_RE = /^(brand|logo|mark)-|-(logo|brand)$/;

// ---------------------------------------------------------------------------
// Relic fit lexicon, matched against ref tokens, tags, categories, keywords.

const FIT_GROUPS = {
	weapon: ['sword', 'swords', 'blade', 'broadsword', 'axe', 'battle-axe', 'wood-axe', 'bow', 'bow-arrow', 'crossbow', 'dagger', 'mace', 'mace-head', 'spiked-mace', 'flail', 'halberd', 'katana', 'machete', 'scythe', 'spear', 'thrown-spear', 'shuriken', 'flying-shuriken', 'pistol', 'pistol-gun', 'desert-eagle', 'machine-gun', 'rocket-launcher', 'bomb', 'molotov', 'arrow-projectile', 'arrow-cluster', 'crossed-swords', 'sword-cross', 'pointy-sword', 'thor-hammer', 'meat-cleaver', 'bullets', 'crossed-pistols', 'pirate-hook', 'wolverine-claws', 'flaming-claw', 'weapon', 'combat', 'melee', 'knife'],
	magic: ['magic', 'magic-wand', 'magic-stick', 'magic-swirl', 'magic-portal', 'magic-lamp', 'magic-shield', 'wand', 'spell', 'spell-book', 'ice-spell-cast', 'crystal-ball', 'fireball', 'frozen-orb', 'frostfire', 'pentagram-rose', 'eye-of-horus', 'horus', 'star-swirl', 'sparkles', 'sparkle', 'rune', 'orb', 'arcane', 'wizard-hat', 'shadow-grasp', 'electric-shock', 'time-trap', 'omega', 'infinity', 'snake-totem', 'mana'],
	potion: ['potion', 'flask', 'flask-empty', 'flask-round-bottom', 'bottle-tonic', 'poison-bottle', 'elixir', 'vial', 'beaker', 'test-pipe', 'water-bottle', 'tonic', 'poison'],
	creature: ['dragon', 'dragon-head', 'goblin-head', 'orc-head', 'minotaur', 'centaur', 'cyclops', 'medusa-head', 'werewolf', 'vampire-cape', 'spider', 'spider-face', 'snake', 'snake-spiral', 'bat-creature', 'slime', 'unicorn', 'unicorn-head', 'ghost', 'ghost-2', 'skull', 'mummy-head', 'monster', 'rat', 'octopus', 'shark-jaws', 'jellyfish', 'frog-prince', 'witch-face', 'wizard-face', 'monk-face', 'evil-eyes', 'eyeball', 'worm', 'snail', 'squirrel', 'creature', 'turtle', 'crab', 'bird', 'cat', 'dog', 'horse', 'fish', 'rabbit', 'shrimp', 'paw'],
	nature: ['leaf', 'leafy', 'tree', 'oak', 'oak-leaf', 'flower', 'rose', 'sprout', 'plant', 'shrub', 'forest', 'mountain', 'mountains', 'volcano', 'fire', 'flame', 'campfire', 'droplet', 'water', 'wind', 'tornado', 'sun', 'moon', 'eclipse', 'clover', 'wheat', 'grass', 'mushroom-house', 'snowflake', 'ice', 'iceberg', 'lightning-bolt', 'lightning-storm', 'feather', 'bone', 'stone', 'earth', 'planet', 'grape', 'cherry', 'carrot'],
	tool: ['pickaxe', 'shovel', 'hammer', 'anvil', 'wrench', 'key', 'lamp', 'lantern', 'torch', 'flashlight', 'compass', 'scroll', 'map', 'treasure-map', 'rope', 'fishing', 'drill', 'hourglass', 'telescope', 'binoculars', 'magnet', 'lockpick', 'lock', 'backpack', 'book', 'feather', 'mining', 'mining-helmet', 'construct-3', 'scale', 'bell', 'candle', 'cooking-pot', 'barrel', 'amphora'],
	treasure: ['crown', 'crown-simple', 'royal-love', 'gem', 'diamond', 'cut-diamond', 'emerald', 'crystal', 'crystal-cluster', 'gold-bar', 'gold-stack', 'coin', 'coins', 'two-coins', 'treasure', 'open-treasure-chest', 'chest', 'trophy', 'medal', 'medal-star', 'award', 'ring', 'amulet', 'chalice', 'ruby', 'vault', 'dice', 'dice-five', 'dice-multiple', 'rolling-dices', 'cards-playing'],
	armour: ['shield', 'shield-half', 'shield-impact', 'shield-bounces', 'shield-sword', 'cracked-shield', 'breastplate', 'helm', 'helmet', 'visored-helm', 'class-visored-helm', 'armor', 'armour', 'gauntlet', 'defense'],
	place: ['castle', 'castle-turret', 'dungeon-gate', 'tower', 'tower-fall', 'tower-fire', 'cave-entrance', 'tombstone', 'pirate-grave', 'church', 'pyramid', 'wood-cabin', 'wooden-door', 'forest-camp', 'fountain', 'lighthouse', 'tent'],
	class: ['archer', 'barbarian', 'ninja-mask', 'pirate', 'rogue', 'sun-priest', 'wizard', 'witch'],
};
const STRONG_GROUPS = new Set(['weapon', 'magic', 'potion', 'creature', 'treasure', 'armour', 'class']);

const UI_CHROME = new Set([
	'close', 'x', 'x-circle', 'xmark-circle', 'menu', 'hamburger', 'arrow', 'arrows', 'chevron', 'chevrons', 'plus', 'minus', 'check', 'check-circle',
	'ellipsis', 'grid', 'layout', 'panel', 'columns', 'rows', 'toggle', 'align', 'bold', 'italic', 'underline', 'strikethrough',
	'subscript', 'superscript', 'heading', 'text', 'type', 'pilcrow', 'list', 'sort', 'filter', 'funnel', 'refresh', 'undo', 'redo',
	'copy', 'clipboard', 'download', 'upload', 'link', 'unlink', 'external', 'external-link', 'expand', 'shrink', 'maximize', 'minimize',
	'fullscreen', 'search', 'zoom', 'settings', 'cog', 'gear', 'sliders', 'adjustments', 'more', 'dot', 'circle', 'square',
	'rectangle', 'separator', 'divide', 'equal', 'percent', 'hash', 'at', 'asterisk', 'ampersand', 'slash', 'option',
	'command', 'corner', 'split', 'merge', 'move', 'rotate', 'flip', 'crop', 'repeat', 'shuffle', 'skip', 'rewind',
	'forward', 'play', 'pause', 'stop', 'volume', 'mic', 'wifi', 'bluetooth', 'battery', 'signal', 'loader', 'inbox', 'mail',
	'calendar', 'clock', 'table', 'chart', 'trash', 'delete', 'remove', 'edit', 'pen', 'pencil', 'save', 'file', 'folder',
	'user', 'users', 'chat', 'message', 'bell-alert', 'info', 'question', 'warning', 'ban', 'qr', 'barcode', 'cast',
	'monitor', 'laptop', 'smartphone', 'tablet', 'keyboard', 'mouse', 'printer', 'usb', 'hdmi', 'ethernet', 'cable', 'git',
	'repo', 'commit', 'branch', 'issue', 'terminal', 'code', 'braces', 'brackets', 'database', 'server', 'cloud', 'webhook',
]);
const UI_CATEGORIES = new Set(['ui', 'navigation', 'action', 'file', 'tech', 'comms', 'media']);
const GAME_CATEGORIES = new Set(['game', 'gamedev', 'fantasy', 'weapon', 'combat', 'sci-fi']);

// ---------------------------------------------------------------------------

function packOf(term, variant) {
	const vt = (variant.tags ?? [])[0];
	if (vt && PACKS[vt]) return vt;
	const ref = String(variant.ref ?? '');
	const pre = ref.split('-')[0];
	if (SUFFIX_TO_PACK[pre]) return SUFFIX_TO_PACK[pre];
	const tt = (term.tags ?? []).find((t) => GENTAG_TO_PACK[t]);
	if (tt) return GENTAG_TO_PACK[tt];
	return 'hand-crafted';
}

function tokensOf(term) {
	const out = new Set();
	const push = (s) => {
		if (typeof s !== 'string') return;
		const v = s.toLowerCase();
		out.add(v);
		for (const p of v.split(/[-\s_]+/)) if (p) out.add(p);
	};
	push(term.ref);
	for (const t of term.tags ?? []) push(t);
	for (const c of term.categories ?? []) push(c);
	for (const k of term.search?.keywords ?? []) push(k);
	for (const k of term.search?.aliases ?? []) push(k);
	return out;
}

function relicFit(term, brandReason) {
	const ref = String(term.ref).toLowerCase();
	const refTokens = new Set([ref, ...ref.split('-')]);
	const all = tokensOf(term);
	const cats = new Set([...(term.categories ?? []), term.primary_category].filter(Boolean));
	const tags = [];
	let score = 0;
	for (const [group, words] of Object.entries(FIT_GROUPS)) {
		const direct = words.some((w) => refTokens.has(w) || ref === w);
		const indirect = !direct && words.some((w) => all.has(w));
		if (direct || indirect) {
			tags.push(group);
			const w = STRONG_GROUPS.has(group) ? 40 : 25;
			score = Math.max(score, direct ? w + 20 : w);
		}
	}
	const gameCat = [...cats].some((c) => GAME_CATEGORIES.has(c));
	if (gameCat) score += 20;
	if ((term.tags ?? []).includes('game-icons-generated')) score += 10;
	const chrome = refTokens.has(ref) && (UI_CHROME.has(ref) || [...refTokens].some((t) => UI_CHROME.has(t) && ref.startsWith(t)));
	if (chrome && !tags.length) {
		tags.push('ui-chrome');
		score = Math.min(score, 5);
	} else if (!gameCat && [...cats].some((c) => UI_CATEGORIES.has(c))) score -= 10;
	if (cats.has('brand') || brandReason) {
		tags.push('brand');
		score = 0;
	}
	if (!tags.length) tags.push(gameCat ? 'game-misc' : 'generic');
	score = Math.max(0, Math.min(100, score));
	const tier = score >= 60 ? 'strong' : score >= 35 ? 'fair' : score >= 15 ? 'weak' : 'poor';
	return { score, tier, tags };
}

function isBrandTerm(term) {
	const cats = term.categories ?? [];
	const tags = term.tags ?? [];
	const ref = String(term.ref);
	if (cats.includes('brand') || tags.includes('brand')) return 'brand category/tag';
	if (BRAND_REFS.has(ref)) return 'known trademark name';
	if (BRAND_REF_RE.test(ref)) return 'brand-/logo-/mark- slug';
	const src = term.default_license?.source_url ?? '';
	if (/\/(brand|logo|mark)-/.test(src)) return 'brand slug in source_url';
	return null;
}

function relicVerdict(lic, brand) {
	if (brand) return 'site-only';
	if (!lic) return 'site-only';
	if (PERMISSIVE.has(lic)) return 'eligible';
	if (ATTRIBUTION.has(lic)) return 'eligible-with-credit';
	return 'site-only';
}

const inc = (o, k, n = 1) => {
	o[k] = (o[k] ?? 0) + n;
};

async function main() {
	const yaml = await loadYaml();
	const files = fs.readdirSync(ICONS_DIR).filter((f) => f.endsWith('.mdx')).sort();
	const variants = [];
	const bodyIndex = new Map();
	let termCount = 0;
	const skipped = [];

	for (const f of files) {
		const raw = fs.readFileSync(path.join(ICONS_DIR, f), 'utf8');
		const m = raw.match(/^---\r?\n([\s\S]*?)\r?\n---/);
		if (!m) {
			skipped.push({ file: f, reason: 'no frontmatter' });
			continue;
		}
		let term;
		try {
			term = yaml.load(m[1]);
		} catch (e) {
			skipped.push({ file: f, reason: `yaml: ${e.message.split('\n')[0]}` });
			continue;
		}
		if (!Array.isArray(term?.icons) || !term.icons.length) {
			skipped.push({ file: f, reason: 'no icons[]' });
			continue;
		}
		termCount++;
		const brandReason = isBrandTerm(term);
		const fit = relicFit(term, brandReason);
		const dl = term.default_license ?? null;

		for (const v of term.icons) {
			const pack = packOf(term, v);
			const reg = PACKS[pack];
			const own = v.license ?? null;
			const declared = own?.license ?? dl?.license ?? null;
			// Game Icons licences per artist: two of them release CC0, so the
			// variant's own record, stamped from the artist, is the truth.
			const effective = reg?.per_artist && own ? own.license : reg ? reg.license : declared;
			const provenanceUnverified = !reg;
			// Lucide groups sibling glyphs into one term (pocket + pocket-knife),
			// so a trademark name on the term covers only its base glyph.
			const siblingOfBrand =
				brandReason === 'known trademark name' &&
				pack === 'lucide' &&
				v.ref !== 'outline' &&
				!BRAND_REFS.has(`${term.ref}-${v.ref}`);
			// Generators tag each trademark variant, which is exact where the
			// term-level guess is not (`flask` holds a lab flask and a logo).
			const tagged = term.icons.some((i) => i.tags?.includes('trademark'));
			const brand = tagged
				? !!(reg?.brand || v.tags?.includes('trademark'))
				: !!(reg?.brand || (brandReason && !siblingOfBrand));
			const brandWhy = reg?.brand
				? `${pack} pack`
				: tagged
					? 'trademark tag'
					: brandReason;
			const quality = auditSvg(v.svg_body, v);
			// The risk is blur at 16px; a variant not offered at 16px has
			// already been sized around it.
			if (Array.isArray(v.recommended_sizes) && !v.recommended_sizes.includes(16)) {
				quality.issues = quality.issues.filter((i) => i !== 'small-size-risk-high');
			}
			const relic = relicVerdict(effective, brand);
			const attributionRequired = ATTRIBUTION.has(effective);
			const credit = attributionRequired
				? own?.attribution_line ?? reg?.line ?? dl?.attribution_line ?? null
				: null;
			const creditAuthor = own?.author ?? dl?.author ?? '';
			const attributionIncomplete =
				attributionRequired &&
				!!reg?.per_artist &&
				(!creditAuthor || /contributors/i.test(creditAuthor) || !/\/1x1\/[^/]+\/[^/]+\.html$/.test(own?.source_url ?? ''));
			const notes = [];
			if (reg?.note) notes.push(reg.note);
			if (provenanceUnverified) notes.push('hand-crafted variant with no upstream record; declared licence is unverified');
			if (declared && effective && declared !== effective) notes.push(`shown as ${declared} but the variant comes from ${pack} (${effective})`);
			if (!declared) notes.push('neither the variant nor its term has a licence');
			if (effective === 'cc_by' && !(own ?? dl)?.attribution_required) notes.push('CC BY variant shown without attribution marked as required');

			const key = String(v.svg_body ?? '').trim();
			if (!bodyIndex.has(key)) bodyIndex.set(key, []);
			bodyIndex.get(key).push(`${term.ref}#${v.ref}`);

			variants.push({
				term: term.ref,
				variant: v.ref,
				style: v.style ?? null,
				file: f,
				pack,
				packs: [pack],
				declared_license: declared,
				license: effective,
				license_version:
					own?.license_url?.match(/\/by\/(\d\.\d)\/$/)?.[1] ??
					(effective === reg?.license ? reg?.version ?? null : null),
				license_mismatch: !!(declared && effective && declared !== effective),
				attribution_required: attributionRequired,
				attribution: credit,
				attribution_incomplete: attributionIncomplete,
				notice_required: NOTICE.has(effective),
				provenance_unverified: provenanceUnverified,
				brand,
				brand_reason: brand ? brandWhy : null,
				relic,
				relic_fit: fit,
				categories: term.categories ?? [],
				quality,
				notes,
			});
		}
	}

	const dupes = [...bodyIndex.values()].filter((l) => l.length > 1);
	const dupeSet = new Set(dupes.flat());
	for (const v of variants) {
		if (dupeSet.has(`${v.term}#${v.variant}`)) v.quality.issues.push('duplicate-svg');
	}

	const summary = {
		generated_at: new Date().toISOString(),
		terms: termCount,
		variants: variants.length,
		skipped,
		by_license: {},
		by_declared_license: {},
		by_pack: {},
		by_relic: {},
		by_relic_and_pack: {},
		brand_variants: 0,
		license_mismatches: 0,
		attribution_incomplete: 0,
		provenance_unverified: 0,
		by_issue: {},
		by_junk: {},
		by_small_size_risk: {},
		hardcoded_color_variants: 0,
		by_relic_fit_tier: {},
		duplicate_svg_groups: dupes.length,
		duplicate_svg_examples: dupes.slice(0, 15),
	};
	for (const v of variants) {
		inc(summary.by_license, v.license ?? 'missing');
		inc(summary.by_declared_license, v.declared_license ?? 'missing');
		inc(summary.by_pack, v.pack);
		inc(summary.by_relic, v.relic);
		summary.by_relic_and_pack[v.pack] ??= {};
		inc(summary.by_relic_and_pack[v.pack], v.relic);
		if (v.brand) summary.brand_variants++;
		if (v.license_mismatch) summary.license_mismatches++;
		if (v.attribution_incomplete) summary.attribution_incomplete++;
		if (v.provenance_unverified) summary.provenance_unverified++;
		for (const i of new Set(v.quality.issues)) inc(summary.by_issue, i);
		for (const j of v.quality.junk) inc(summary.by_junk, j);
		inc(summary.by_small_size_risk, v.quality.small_size_risk);
		if (v.quality.hardcoded_colors.length) summary.hardcoded_color_variants++;
		inc(summary.by_relic_fit_tier, v.relic_fit.tier);
	}

	// One best variant per term: shippable, strong fit, verified provenance,
	// smallest risk, then simplest geometry. Split by whether the game must
	// carry a credit, since that is the cost the relic plan actually pays.
	const riskRank = { low: 0, medium: 1, high: 2, unknown: 3 };
	const rank = (v) => [
		v.provenance_unverified ? 1 : 0,
		riskRank[v.quality.small_size_risk],
		-v.relic_fit.score,
		v.quality.subpath_count,
		v.quality.path_data_length,
	];
	const cmp = (a, b) => {
		const ra = rank(a);
		const rb = rank(b);
		for (let j = 0; j < ra.length; j++) if (ra[j] !== rb[j]) return ra[j] - rb[j];
		return 0;
	};
	const pick = (relic) => {
		const best = new Map();
		for (const v of variants) {
			if (v.relic !== relic || !v.quality.xml_ok) continue;
			if (v.relic_fit.tier !== 'strong' || v.quality.small_size_risk === 'high') continue;
			const cur = best.get(v.term);
			if (!cur || cmp(v, cur) < 0) best.set(v.term, v);
		}
		return [...best.values()].sort(cmp).map((v) => ({
			term: v.term,
			variant: v.variant,
			pack: v.pack,
			license: v.license,
			relic: v.relic,
			fit: v.relic_fit.score,
			fit_tags: v.relic_fit.tags,
			small_size_risk: v.quality.small_size_risk,
			subpaths: v.quality.subpath_count,
			provenance_unverified: v.provenance_unverified,
			issues: v.quality.issues,
		}));
	};
	summary.relic_candidates = {
		eligible: pick('eligible'),
		'eligible-with-credit': pick('eligible-with-credit'),
	};

	const worst = variants
		.filter((v) => v.quality.issues.length)
		.map((v) => ({
			term: v.term,
			variant: v.variant,
			pack: v.pack,
			issues: v.quality.issues,
			junk: v.quality.junk,
			colors: v.quality.hardcoded_colors.slice(0, 6),
			subpaths: v.quality.subpath_count,
			path_data_length: v.quality.path_data_length,
			xml_error: v.quality.xml_error,
			small_size_reasons: v.quality.small_size_reasons,
		}))
		.sort((a, b) => b.issues.length - a.issues.length || b.path_data_length - a.path_data_length);
	summary.worst_quality_examples = worst.slice(0, 25);

	const out = { summary, variants };
	fs.writeFileSync(OUT_FILE, JSON.stringify(out, null, 2) + '\n');
	console.log(
		`audited ${variants.length} variants across ${termCount} terms -> ${path.relative(WORKSPACE_ROOT, OUT_FILE)}`,
	);
	console.log('relic:', JSON.stringify(summary.by_relic));
	console.log('issues:', JSON.stringify(summary.by_issue));
}

main().catch((e) => {
	console.error(e);
	process.exit(1);
});
