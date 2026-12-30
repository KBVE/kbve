#!/usr/bin/env node
/**
 * Generate IconTerm MDX files from `@iconify-json/game-icons`
 * (CC BY 3.0 — game-icons.net).
 *
 * Game Icons is the most thematically-relevant pack for RareIcon —
 * weapons, monsters, magic, dungeons, classes, status effects. The
 * Iconify bundle ships ~4100 icons as a single JSON map of body markup
 * keyed by slug. Each glyph is a single-path `<path fill="currentColor">`
 * inside a 512×512 viewBox.
 *
 * Curated whitelist below picks the ~80 highest-value gamedev terms.
 * Catalog can grow this list incrementally without touching the
 * codegen plumbing.
 *
 * License: CC BY 3.0 — `attribution_required: true` on every entry.
 * CC BY credits the artist, not the site, but the Iconify bundle only
 * names "GameIcons" collectively. The artist is the directory an icon sits
 * in upstream (`<artist>/<slug>.svg` in game-icons/icons), resolved once
 * over the network and pinned in game-icons-artists.json so re-runs stay
 * offline and deterministic. `--refresh-artists` re-resolves every slug.
 *
 * Hand-crafted lock: existing `<ref>.mdx` writes to `<ref>-game.mdx`.
 *
 * Generated marker: `tags: [game-icons-generated, ...]`.
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ICONS_DIR, cleanGenerated, writeTerm } from './catalog-io.mjs';
import { licenseFieldsYaml, variantLicenseYaml } from './variant-license.mjs';
import { finishVariant, flowList, renderYaml } from './variant-finish.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const PACKAGE_ROOT = path.resolve(__dirname, '..');
const GAME_ICONS_JSON = path.resolve(PACKAGE_ROOT, 'node_modules/@iconify-json/game-icons/icons.json');

const ARTISTS_FILE = path.resolve(PACKAGE_ROOT, 'game-icons-artists.json');
const UPSTREAM_TREE =
	'https://api.github.com/repos/game-icons/icons/git/trees/master?recursive=1';
const UPSTREAM_RAW = 'https://raw.githubusercontent.com/game-icons/icons/master';

const args = process.argv.slice(2);
const dryRun = args.includes('--dry-run');
const noClean = args.includes('--no-clean');
const refreshArtists = args.includes('--refresh-artists');

/**
 * Upstream directory -> credit, from game-icons/icons license.txt. Two
 * artists release under CC0 rather than CC BY 3.0.
 */
const ARTISTS = {
	andymeneely: { name: 'Andy Meneely', url: 'http://www.se.rit.edu/~andy/' },
	aussiesim: { name: 'Aussiesim' },
	'carl-olsen': { name: 'Carl Olsen', url: 'https://twitter.com/unstoppableCarl' },
	'caro-asercion': { name: 'Caro Asercion' },
	cathelineau: { name: 'Cathelineau' },
	catsu: { name: 'Catsu' },
	darkzaitzev: { name: 'DarkZaitzev', url: 'http://darkzaitzev.deviantart.com' },
	delapouite: { name: 'Delapouite', url: 'http://delapouite.com' },
	faithtoken: { name: 'Faithtoken', url: 'http://fungustoken.deviantart.com' },
	felbrigg: { name: 'Felbrigg', url: 'http://blackdogofdoom.blogspot.co.uk' },
	generalace135: { name: 'GeneralAce135' },
	guard13007: { name: 'Guard13007', url: 'https://guard13007.com' },
	'heavenly-dog': { name: 'HeavenlyDog', url: 'http://www.gnomosygoblins.blogspot.com' },
	irongamer: { name: 'Irongamer', url: 'http://ecesisllc.wix.com/home' },
	'john-colburn': { name: 'John Colburn', url: 'http://ninmunanmu.com' },
	'john-redman': { name: 'John Redman', url: 'http://www.uniquedicetowers.com' },
	'kier-heyl': { name: 'Kier Heyl' },
	lorc: { name: 'Lorc', url: 'http://lorcblog.blogspot.com' },
	'lord-berandas': { name: 'Lord Berandas', url: 'http://berandas.deviantart.com' },
	lucasms: { name: 'Lucas' },
	'pepijn-poolman': { name: 'Pepijn Poolman' },
	'pierre-leducq': { name: 'Pierre Leducq' },
	priorblue: { name: 'PriorBlue' },
	quoting: { name: 'Quoting' },
	rihlsul: { name: 'Rihlsul' },
	sbed: { name: 'Sbed', url: 'http://opengameart.org/content/95-game-icons' },
	seregacthtuf: { name: 'SeregaCthtuf' },
	skoll: { name: 'Skoll' },
	sparker: { name: 'Sparker', url: 'http://citizenparker.com' },
	spencerdub: { name: 'SpencerDub' },
	starseeker: { name: 'Starseeker' },
	'viscious-speed': {
		name: 'Viscious Speed',
		url: 'http://viscious-speed.deviantart.com',
		cc0: true,
	},
	willdabeast: { name: 'Willdabeast', url: 'http://wjbstories.blogspot.com' },
	zajkonur: { name: 'Zajkonur' },
	zeromancer: { name: 'Zeromancer', cc0: true },
};

/**
 * Curated whitelist. Each `slug` matches an Iconify game-icons key;
 * `ref` is the catalog term ref. Categories use the catalog's
 * existing 'game' bucket plus 'social' for character / class icons.
 *
 * Pick principle: terms RareIcon's bullet-hell roguelite would actually
 * surface — weapons, classes, status effects, dungeon dressing.
 * Avoid niche / one-off illustrations.
 */
const CURATED = [
	// Bladed weapons
	{ slug: 'broadsword', ref: 'broadsword', cat: 'game' },
	{ slug: 'katana', ref: 'katana', cat: 'game' },
	{ slug: 'machete', ref: 'machete', cat: 'game' },
	{ slug: 'scythe', ref: 'scythe', cat: 'game' },
	{ slug: 'crossed-swords', ref: 'crossed-swords', cat: 'game' },
	{ slug: 'pointy-sword', ref: 'pointy-sword', cat: 'game' },
	{ slug: 'wooden-sign', ref: 'wooden-sign', cat: 'game' },

	// Ranged
	{ slug: 'crossbow', ref: 'crossbow', cat: 'game' },
	{ slug: 'high-shot', ref: 'high-shot', cat: 'game' },
	{ slug: 'bullets', ref: 'bullets', cat: 'game' },
	{ slug: 'arrow-cluster', ref: 'arrow-cluster', cat: 'game' },
	{ slug: 'crossed-pistols', ref: 'crossed-pistols', cat: 'game' },
	{ slug: 'pistol-gun', ref: 'pistol-gun', cat: 'game' },
	{ slug: 'desert-eagle', ref: 'desert-eagle', cat: 'game' },
	{ slug: 'machine-gun', ref: 'machine-gun', cat: 'game' },
	{ slug: 'rocket', ref: 'rocket-launcher', cat: 'game' },

	// Magic / spells
	{ slug: 'fireball', ref: 'fireball', cat: 'game' },
	{ slug: 'magic-swirl', ref: 'magic-swirl', cat: 'game' },
	{ slug: 'lightning-storm', ref: 'lightning-storm', cat: 'game' },
	{ slug: 'frostfire', ref: 'frostfire', cat: 'game' },
	{ slug: 'ice-spell-cast', ref: 'ice-spell-cast', cat: 'game' },
	{ slug: 'crystal-ball', ref: 'crystal-ball', cat: 'game' },
	{ slug: 'magic-lamp', ref: 'magic-lamp', cat: 'game' },
	{ slug: 'spell-book', ref: 'spell-book', cat: 'game' },
	{ slug: 'magic-portal', ref: 'magic-portal', cat: 'game' },

	// Armor / defense
	{ slug: 'cracked-shield', ref: 'cracked-shield', cat: 'game' },
	{ slug: 'shield-bounces', ref: 'shield-bounces', cat: 'game' },
	{ slug: 'magic-shield', ref: 'magic-shield', cat: 'game' },
	{ slug: 'breastplate', ref: 'breastplate', cat: 'game' },
	{ slug: 'visored-helm', ref: 'visored-helm', cat: 'game' },
	{ slug: 'royal-love', ref: 'royal-love', cat: 'game' },

	// Status / effects
	{ slug: 'health-normal', ref: 'health-normal', cat: 'game' },
	{ slug: 'health-decrease', ref: 'health-decrease', cat: 'game' },
	{ slug: 'health-increase', ref: 'health-increase', cat: 'game' },
	{ slug: 'mana-burn', ref: 'mana-burn', cat: 'game' },
	{ slug: 'shield-impact', ref: 'shield-impact', cat: 'game' },
	{ slug: 'poison-bottle', ref: 'poison-bottle', cat: 'game' },
	{ slug: 'flaming-claw', ref: 'flaming-claw', cat: 'game' },
	{ slug: 'frozen-orb', ref: 'frozen-orb', cat: 'game' },
	{ slug: 'electric', ref: 'electric-shock', cat: 'game' },

	// Classes / archetypes
	{ slug: 'warrior', ref: 'warrior', cat: 'game' },
	{ slug: 'archer', ref: 'archer', cat: 'game' },
	{ slug: 'wizard-face', ref: 'wizard-face', cat: 'game' },
	{ slug: 'ninja-mask', ref: 'ninja-mask', cat: 'game' },
	{ slug: 'rogue', ref: 'rogue', cat: 'game' },
	{ slug: 'paladin', ref: 'paladin', cat: 'game' },
	{ slug: 'cleric', ref: 'cleric', cat: 'game' },

	// Monsters / enemies
	{ slug: 'dragon-head', ref: 'dragon-head', cat: 'game' },
	{ slug: 'goblin-head', ref: 'goblin-head', cat: 'game' },
	{ slug: 'orc-head', ref: 'orc-head', cat: 'game' },
	{ slug: 'demon-skull', ref: 'demon-skull', cat: 'game' },
	{ slug: 'cyclops', ref: 'cyclops', cat: 'game' },
	{ slug: 'spider-face', ref: 'spider-face', cat: 'game' },
	{ slug: 'slime', ref: 'slime', cat: 'game' },
	{ slug: 'witch-face', ref: 'witch-face', cat: 'game' },

	// Loot / economy
	{ slug: 'treasure-map', ref: 'treasure-map', cat: 'game' },
	{ slug: 'open-treasure-chest', ref: 'open-treasure-chest', cat: 'game' },
	{ slug: 'closed-treasure-chest', ref: 'closed-treasure-chest', cat: 'game' },
	{ slug: 'gold-bar', ref: 'gold-bar', cat: 'commerce' },
	{ slug: 'two-coins', ref: 'two-coins', cat: 'commerce' },
	{ slug: 'cut-diamond', ref: 'cut-diamond', cat: 'commerce' },

	// World / environment
	{ slug: 'castle-emblem', ref: 'castle-emblem', cat: 'game' },
	{ slug: 'tower', ref: 'game-tower', cat: 'game' },
	{ slug: 'dungeon-gate', ref: 'dungeon-gate', cat: 'game' },
	{ slug: 'forest-camp', ref: 'forest-camp', cat: 'game' },
	{ slug: 'tombstone', ref: 'tombstone', cat: 'game' },
	{ slug: 'oak-leaf', ref: 'oak-leaf', cat: 'game' },

	// Misc gamedev
	{ slug: 'dice-six-faces-five', ref: 'dice-five', cat: 'game' },
	{ slug: 'rolling-dices', ref: 'rolling-dices', cat: 'game' },
	{ slug: 'invisible', ref: 'invisible', cat: 'game' },

	// Additional weapons
	{ slug: 'spiked-mace', ref: 'spiked-mace', cat: 'game' },
	{ slug: 'club', ref: 'club-weapon', cat: 'game' },
	{ slug: 'battle-axe', ref: 'battle-axe', cat: 'game' },
	{ slug: 'halberd', ref: 'halberd', cat: 'game' },
	{ slug: 'lance', ref: 'lance', cat: 'game' },
	{ slug: 'thrown-spear', ref: 'thrown-spear', cat: 'game' },
	{ slug: 'flying-shuriken', ref: 'flying-shuriken', cat: 'game' },
	{ slug: 'molotov', ref: 'molotov', cat: 'game' },

	// Additional magic / spells
	{ slug: 'ritual', ref: 'ritual', cat: 'game' },
	{ slug: 'sun-priest', ref: 'sun-priest', cat: 'game' },
	{ slug: 'eyeball', ref: 'eyeball', cat: 'game' },
	{ slug: 'snake-spiral', ref: 'snake-spiral', cat: 'game' },
	{ slug: 'evil-eyes', ref: 'evil-eyes', cat: 'game' },
	{ slug: 'shadow-grasp', ref: 'shadow-grasp', cat: 'game' },
	{ slug: 'pentagram-rose', ref: 'pentagram-rose', cat: 'game' },
	{ slug: 'star-swirl', ref: 'star-swirl', cat: 'game' },

	// Additional monsters / enemies
	{ slug: 'minotaur', ref: 'minotaur', cat: 'game' },
	{ slug: 'mummy-head', ref: 'mummy-head', cat: 'game' },
	{ slug: 'vampire-cape', ref: 'vampire-cape', cat: 'game' },
	{ slug: 'werewolf', ref: 'werewolf', cat: 'game' },
	{ slug: 'shark-jaws', ref: 'shark-jaws', cat: 'game' },
	{ slug: 'octopus', ref: 'octopus', cat: 'game' },
	{ slug: 'snake-totem', ref: 'snake-totem', cat: 'game' },
	{ slug: 'bat', ref: 'bat-creature', cat: 'game' },

	// Additional environments
	{ slug: 'cave-entrance', ref: 'cave-entrance', cat: 'game' },
	{ slug: 'mountains', ref: 'mountains', cat: 'game' },
	{ slug: 'desert', ref: 'desert', cat: 'game' },
	{ slug: 'palm-tree', ref: 'palm-tree', cat: 'game' },
	{ slug: 'volcano', ref: 'volcano', cat: 'game' },
	{ slug: 'iceberg', ref: 'iceberg', cat: 'game' },
	{ slug: 'lighthouse', ref: 'lighthouse-game', cat: 'game' },
	{ slug: 'wooden-door', ref: 'wooden-door', cat: 'game' },

	// Additional loot / economy
	{ slug: 'emerald', ref: 'emerald', cat: 'commerce' },
	{ slug: 'crystal-cluster', ref: 'crystal-cluster', cat: 'commerce' },
	{ slug: 'crystals', ref: 'crystals', cat: 'commerce' },
	{ slug: 'gold-stack', ref: 'gold-stack', cat: 'commerce' },
	{ slug: 'mining-helmet', ref: 'mining-helmet', cat: 'commerce' },

	// Additional classes / archetypes
	{ slug: 'barbarian', ref: 'barbarian', cat: 'game' },
	{ slug: 'monk-face', ref: 'monk-face', cat: 'game' },
	{ slug: 'druid', ref: 'druid', cat: 'game' },
	{ slug: 'pirate-grave', ref: 'pirate-grave', cat: 'game' },
	{ slug: 'visored-helm', ref: 'class-visored-helm', cat: 'game' },

	// Additional effects / status
	{ slug: 'cracked-glass', ref: 'cracked-glass', cat: 'game' },
	{ slug: 'force-field', ref: 'force-field', cat: 'game' },
	{ slug: 'glowing-shield', ref: 'glowing-shield', cat: 'game' },
	{ slug: 'hourglass-game', ref: 'hourglass-game', cat: 'game' },
	{ slug: 'hypnotic-eye', ref: 'hypnotic-eye', cat: 'game' },
	{ slug: 'time-trap', ref: 'time-trap', cat: 'game' },
	{ slug: 'cracked-disc', ref: 'cracked-disc', cat: 'game' },

	// Mythology / legendary
	{ slug: 'thor-hammer', ref: 'thor-hammer', cat: 'game' },
	{ slug: 'horus', ref: 'horus', cat: 'game' },
	{ slug: 'sphinx', ref: 'sphinx', cat: 'game' },
	{ slug: 'medusa-head', ref: 'medusa-head', cat: 'game' },
	{ slug: 'eye-of-horus', ref: 'eye-of-horus', cat: 'game' },
	{ slug: 'sun-cloud', ref: 'sun-cloud', cat: 'weather' },
	{ slug: 'celebration-fire', ref: 'celebration-fire', cat: 'game' },

	// More weapons
	{ slug: 'flail', ref: 'flail', cat: 'game' },
	{ slug: 'mace-head', ref: 'mace-head', cat: 'game' },
	{ slug: 'pike', ref: 'pike', cat: 'game' },
	{ slug: 'pirate-hook', ref: 'pirate-hook', cat: 'game' },
	{ slug: 'sai', ref: 'sai', cat: 'game' },
	{ slug: 'shuriken', ref: 'shuriken', cat: 'game' },
	{ slug: 'wood-axe', ref: 'wood-axe', cat: 'game' },

	// More monsters
	{ slug: 'frog-prince', ref: 'frog-prince', cat: 'game' },
	{ slug: 'rat', ref: 'rat-game', cat: 'game' },
	{ slug: 'wolverine-claws', ref: 'wolverine-claws', cat: 'game' },
	{ slug: 'centaur', ref: 'centaur', cat: 'game' },
	{ slug: 'unicorn', ref: 'unicorn-game', cat: 'game' },
	{ slug: 'phoenix', ref: 'phoenix', cat: 'game' },
	{ slug: 'crab', ref: 'crab-game', cat: 'game' },

	// More environments
	{ slug: 'oak', ref: 'oak', cat: 'game' },
	{ slug: 'wooden-fence', ref: 'wooden-fence', cat: 'game' },
	{ slug: 'mushroom-house', ref: 'mushroom-house', cat: 'game' },
	{ slug: 'fountain', ref: 'fountain-game', cat: 'game' },
	{ slug: 'moon-temple', ref: 'moon-temple', cat: 'game' },
	{ slug: 'tower-fall', ref: 'tower-fall', cat: 'game' },

	// Survival / crafting
	{ slug: 'wood-cabin', ref: 'wood-cabin', cat: 'game' },
	{ slug: 'mining', ref: 'mining', cat: 'game' },
	{ slug: 'meat-cleaver', ref: 'meat-cleaver', cat: 'game' },
	{ slug: 'cooking-pot', ref: 'cooking-pot', cat: 'game' },
	{ slug: 'water-bottle', ref: 'water-bottle', cat: 'game' },
	{ slug: 'canteen', ref: 'canteen', cat: 'game' },
	{ slug: 'campfire-game', ref: 'campfire-game', cat: 'game' },
];

function titleCase(str) {
	return str
		.split('-')
		.map((w) => (w ? w[0].toUpperCase() + w.slice(1) : w))
		.join(' ');
}

function loadGameIconsBundle() {
	if (!fs.existsSync(GAME_ICONS_JSON)) return null;
	const json = JSON.parse(fs.readFileSync(GAME_ICONS_JSON, 'utf8'));
	return json;
}

function buildSvg(body, width, height) {
	// Collapse internal whitespace so `svg_body: |` stays single-line.
	const inner = body.replace(/\s+/g, ' ').trim();
	return (
		`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}"` +
		` fill="currentColor">${inner}</svg>`
	);
}

function licenseFor(slug, artistDir) {
	const artist = ARTISTS[artistDir];
	if (!artist) throw new Error(`no credit recorded for artist ${artistDir}`);
	const terms = artist.cc0 ? 'CC0' : 'CC BY 3.0';
	return {
		license: artist.cc0 ? 'cc0' : 'cc_by',
		attribution_required: !artist.cc0,
		attribution_line: `"${titleCase(slug)}" by ${artist.name} (game-icons.net), ${terms}`,
		author: artist.name,
		author_url: artist.url,
		source_url: `https://game-icons.net/1x1/${artistDir}/${slug}.html`,
	};
}

function mdxForTerm({ slug, ref, cat, artist }, svgBody) {
	const name = titleCase(ref);
	const license = licenseFor(slug, artist);
	const f = finishVariant({
		svg: svgBody,
		pack: 'game-icons',
		slug,
		termRef: ref,
		variantRef: 'filled',
		style: 'filled',
		render: {},
		viewbox: { min_x: 0, min_y: 0, width: 512, height: 512 },
		tags: ['game-icons', 'gamedev'],
	});
	const keywords = JSON.stringify(
		Array.from(
			new Set([
				ref,
				...ref.split('-').filter((w) => w.length > 1),
				slug,
				name.toLowerCase(),
			]),
		),
	).slice(1, -1);

	return `---
ref: ${ref}
name: ${name}
title: ${name} Icon
description: ${name} glyph from the Game Icons library (CC BY 3.0), 1 variant — filled, recolor via currentColor.
primary_category: ${cat}
categories: [${cat}, library, gamedev]
tags: [game-icons-generated, gamedev, filled]
search:
  keywords: [${keywords}]
  primary_category: ${cat}
default_license:
${licenseFieldsYaml(license, '  ')}default_offering:
  offering: free
icons:
  - ref: "filled"
    label: "Filled"
    style: ${f.style}
    format: svg
    viewbox: { min_x: 0, min_y: 0, width: 512, height: 512 }
${renderYaml(f.render)}    recommended_sizes: ${flowList(f.sizes)}
    tags: ${flowList(f.tags)}
${variantLicenseYaml(license)}    svg_body: |
      ${f.svg}
pagefindFilters: [game-icons, gamedev, ${cat}]
---

import IconTermPanel from '@/components/icons/IconTermPanel.astro';

${name} — gamedev glyph from the [Game Icons library](https://game-icons.net/) (CC BY 3.0). Attribution required: see the source page for the per-artist credit.

<IconTermPanel
	termRef={frontmatter.ref}
	name={frontmatter.name}
	description={frontmatter.description}
	primary_category={frontmatter.primary_category}
	categories={frontmatter.categories}
	tags={frontmatter.tags}
	default_license={frontmatter.default_license}
	keywords={frontmatter.search?.keywords}
	pagefindFilters={frontmatter.pagefindFilters}
	icons={frontmatter.icons}
/>
`;
}

function leadingNumbers(svg) {
	const d = [...svg.matchAll(/ d="([^"]+)"/g)]
		.map((m) => m[1])
		// Upstream SVGs paint a full-bleed background square first.
		.filter((p) => p !== 'M0 0h512v512H0z');
	return (d.join(' ').match(/-?\d*\.?\d+/g) ?? []).slice(0, 20).map(Number);
}

async function fetchOk(url, as) {
	const res = await fetch(url, { headers: { 'User-Agent': 'rareicon-codegen' } });
	if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
	return as === 'json' ? res.json() : res.text();
}

/**
 * Slug -> upstream artist directory. Names repeat across artists upstream
 * (bat, shuriken, tombstone, ...) and Iconify keeps only one of them, so a
 * repeated name is settled by matching the bundle's path data against each
 * candidate's SVG.
 */
async function resolveArtists(bundle, slugs) {
	const pinned =
		!refreshArtists && fs.existsSync(ARTISTS_FILE)
			? JSON.parse(fs.readFileSync(ARTISTS_FILE, 'utf8'))
			: {};
	const missing = slugs.filter((s) => !pinned[s]);
	if (missing.length) {
		console.log(`resolving ${missing.length} game-icons artists upstream`);
		const tree = await fetchOk(UPSTREAM_TREE, 'json');
		if (tree.truncated) throw new Error('game-icons tree listing truncated');
		const bySlug = new Map();
		for (const { path: p } of tree.tree) {
			const m = p.match(/^([^/]+)\/([^/]+)\.svg$/);
			if (!m) continue;
			if (!bySlug.has(m[2])) bySlug.set(m[2], []);
			bySlug.get(m[2]).push(m[1]);
		}
		const unresolved = [];
		for (const slug of missing) {
			const candidates = bySlug.get(slug) ?? [];
			if (candidates.length === 1) {
				pinned[slug] = candidates[0];
				continue;
			}
			const want = leadingNumbers(bundle.icons[slug].body).join(',');
			for (const dir of candidates) {
				const svg = await fetchOk(`${UPSTREAM_RAW}/${dir}/${slug}.svg`);
				if (leadingNumbers(svg).join(',') === want) pinned[slug] = dir;
			}
			if (!pinned[slug]) unresolved.push(`${slug} [${candidates.join(', ')}]`);
		}
		if (unresolved.length) {
			throw new Error(`no upstream artist for: ${unresolved.join('; ')}`);
		}
		const sorted = Object.fromEntries(
			Object.keys(pinned)
				.sort()
				.map((k) => [k, pinned[k]]),
		);
		if (!dryRun) {
			fs.writeFileSync(ARTISTS_FILE, JSON.stringify(sorted, null, '\t') + '\n');
		}
	}
	return pinned;
}


async function main() {
	const bundle = loadGameIconsBundle();
	if (!bundle) {
		console.error(
			`game-icons bundle not found: ${GAME_ICONS_JSON}\nRun \`pnpm install\` first.`,
		);
		process.exit(1);
	}

	// Resolved before the clean, so a failed lookup leaves the catalog intact.
	const artists = await resolveArtists(
		bundle,
		[...new Set(CURATED.map((e) => e.slug))].filter((s) => bundle.icons[s]?.body),
	);

	if (!noClean) {
		const removed = cleanGenerated('game-icons-generated', { dryRun });
		console.log(
			`cleaned ${removed} previously-generated game-icons MDX files`,
		);
	}

	const handCrafted = new Set(
		fs
			.readdirSync(ICONS_DIR)
			.filter((f) => f.endsWith('.mdx') && f !== 'index.mdx')
			.map((f) => f.replace(/\.mdx$/, '')),
	);

	const width = bundle.width ?? 512;
	const height = bundle.height ?? 512;

	let written = 0;
	let collisionsRenamed = 0;
	let missingSource = 0;

	for (const entry of CURATED) {
		const icon = bundle.icons[entry.slug];
		if (!icon || !icon.body) {
			console.warn(`  ! source missing in bundle: ${entry.slug}`);
			missingSource++;
			continue;
		}
		const svg = buildSvg(icon.body, icon.width ?? width, icon.height ?? height);

		let finalRef = entry.ref;
		if (handCrafted.has(finalRef)) {
			finalRef = `${entry.ref}-game`;
			if (handCrafted.has(finalRef)) continue;
			collisionsRenamed++;
		}
		const mdx = mdxForTerm(
			{ ...entry, ref: finalRef, artist: artists[entry.slug] },
			svg,
		);
		if (!dryRun) {
			writeTerm(finalRef, mdx);
		}
		written++;
	}

	console.log(
		`wrote ${written} game-icons terms (${collisionsRenamed} collision-renamed), ${missingSource} missing source${dryRun ? ' (dry-run)' : ''}`,
	);
}

main().catch((err) => {
	console.error(err);
	process.exit(1);
});
