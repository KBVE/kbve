#!/usr/bin/env node
/**
 * Generate item data artifacts from the MDX source of truth.
 *
 * Inputs:
 *   docs/itemdb/*.mdx  (authoritative catalog)
 *   packages/data/codegen/descriptors/itemdb.binpb       (proto schema descriptor)
 *
 * Outputs (central — proto-canonical, for any cross-language consumer):
 *   packages/data/codegen/generated/itemdb-data.json      (camelCase + enum prefixes)
 *   packages/data/codegen/generated/itemdb-data.binpb     (wire-format proto binary)
 *
 * Outputs (per-game sync): SYNC_TARGETS, each getting itemdb.json as
 *   { version, count, entries: [...snake_case frontmatter...] } and a copy of the
 *   central binpb.
 *
 * Usage:
 *   node packages/data/codegen/gen-itemdb-data.mjs
 *   moon run data-codegen:sync-itemdb
 */

import {
	readdirSync,
	readFileSync,
	writeFileSync,
	mkdirSync,
	existsSync,
} from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import matter from 'gray-matter';
import { takeI18n, collectLocales, encodeLocaleTables } from './lib/i18n-slice.mjs';
import { encodeRegistry } from './proto-encode.mjs';
import { kbveProtoDescriptor } from './lib/proto-descriptor.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, '../../..');

const MDX_DIR = resolve(
	repoRoot,
	'docs/itemdb',
);
const GENERATED_DIR = resolve(__dirname, 'generated');
const CENTRAL_JSON = resolve(GENERATED_DIR, 'itemdb-data.json');
const CENTRAL_BINPB = resolve(GENERATED_DIR, 'itemdb-data.binpb');
// Web bundle: snake_case + bare enums, shaped { items: [...] } to match the
// generated zod ItemRegistry/Item types verbatim. Lets TS consumers
// import the canonical `Item` type instead of hand-rolling a second shape. The
// camelCase CENTRAL_JSON stays the proto-canonical artifact for Unreal/binpb.
const WEB_JSON = resolve(GENERATED_DIR, 'itemdb.json');

const SYNC_TARGETS = [
	{
		name: 'friendslop',
		streamingAssetsDir: resolve(
			repoRoot,
			'apps/friendslop/godot-friendslop/assets/itemdb',
		),
	},
];

// Astro-only fields that have no place in the game-side JSON.
const ASTRO_ONLY = new Set([
	'title',
	'img',
	'icon',
	'pixel_density',
	'sorting_layer',
	'sorting_order',
	'effects',
	'equipped',
	'credits',
	'steam_market_url',
	'exchange_url',
	'drafted',
]);

// Keys the game-side JSON keeps but the item schema has no field for, dropped
// on the way to the wire and nowhere else.
//
// `encodeRegistry` rejects an unknown key rather than encoding nothing for it,
// which is what makes the next renamed field fail the build instead of quietly
// reaching consumers as a default. That check can only run against an object
// this set has already cleared.
//
// It is deliberately not folded into ASTRO_ONLY. These are real authoring data
// that readers of `itemdb.json` depend on -- herbmail's paperdoll resolves
// armor coverage out of `model.slot_keys` -- so they are proto-unknown, not
// Astro-only, and stripping them earlier would take them from the JSON too.
const NOT_IN_PROTO = new Set([
	// Starlight page configuration.
	'template',
	'sidebar',
	'tableOfContents',
	'editUrl',
	'lastUpdated',
	'next',
	'prev',
	'ogTitle',
	'ogDescription',
	'ogImage',
	'jsonld',
	// Authoring-side 3D model binding ({ pack, set, nodes, slot_keys }).
	// Distinct from the schema's `model_ref`, which is a single string.
	'model',
]);

/** Drop the top-level keys the item schema cannot accept. */
function stripNonProtoFields(entry) {
	const out = {};
	for (const [k, v] of Object.entries(entry)) {
		if (NOT_IN_PROTO.has(k)) continue;
		out[k] = v;
	}
	return out;
}

// Proto enum prefixes — applied during proto-canonical JSON emission so
// Google.Protobuf.JsonParser (and equivalents in other languages) accept
// the enum values as fully-qualified strings.
const ENUM_PREFIX = {
	rarity: 'RARITY_',
	slot: 'EQUIP_SLOT_',
	element: 'ELEMENT_',
	damageElement: 'ELEMENT_',
	type: 'USE_EFFECT_TYPE_',
	special: 'GEAR_SPECIAL_TYPE_',
	statusEffect: 'STATUS_EFFECT_KIND_',
};

function snakeToCamel(key) {
	return key.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());
}

function protoTransform(node, parentFieldCamel, coerceLeafToString = false) {
	if (node === null || node === undefined) return node;
	if (Array.isArray(node))
		return node.map((c) =>
			protoTransform(c, parentFieldCamel, coerceLeafToString),
		);
	if (typeof node === 'object') {
		const out = {};
		for (const [rawKey, rawValue] of Object.entries(node)) {
			const camelKey = snakeToCamel(rawKey);
			// ScriptBinding.vars is `map<string, string>` in the proto; Astro's
			// schema widens it to number|bool. Coerce at emission time.
			const nextCoerce = coerceLeafToString || camelKey === 'vars';
			out[camelKey] = protoTransform(rawValue, camelKey, nextCoerce);
		}
		return out;
	}
	if (coerceLeafToString && typeof node !== 'string') return String(node);
	if (
		parentFieldCamel &&
		ENUM_PREFIX[parentFieldCamel] &&
		typeof node === 'string'
	) {
		return `${ENUM_PREFIX[parentFieldCamel]}${node.toUpperCase()}`;
	}
	return node;
}

function loadAllMdx(locales) {
	// readdir order is filesystem-dependent; sort so the artifacts come out
	// byte-identical on a contributor's macOS and in Linux CI.
	const files = readdirSync(MDX_DIR)
		.filter((f) => f.endsWith('.mdx') && f !== 'index.mdx')
		.sort();
	const records = [];
	for (const file of files) {
		const { data } = matter(readFileSync(resolve(MDX_DIR, file), 'utf8'));
		if (!data || typeof data !== 'object') continue;
		// Lift translations before any field survey runs, so they can never reach
		// the registry, the web bundle or the generated C#.
		const i18n = takeI18n(data);
		if (!data.ref || !data.name || data.key === undefined || !data.id) continue;
		if (data.drafted === true) continue;
		if (locales) locales.add(String(data.ref), i18n);
		records.push(data);
	}
	return records;
}

function stripAstroFields(raw) {
	const game = {};
	for (const [k, v] of Object.entries(raw)) {
		if (ASTRO_ONLY.has(k)) continue;
		game[k] = v;
	}
	if (typeof raw.img === 'string' && raw.img.trim().length > 0) {
		// `img_present`, not `has_img`: the schema renamed this to keep C# from
		// generating a property that collides with `optional string img`'s own
		// presence accessor. Emitting the old name encoded nothing at all.
		game.img_present = true;
	}
	return game;
}

function ensureDir(path) {
	if (!existsSync(path)) mkdirSync(path, { recursive: true });
}

function assertUniqueKeys(records) {
	const byKey = new Map();
	for (const { key, ref } of records) {
		if (key > 65535) throw new Error(`Item '${ref}' has key ${key}, over the u16 the games store`);
		if (byKey.has(key)) throw new Error(`Items '${byKey.get(key)}' and '${ref}' both have key ${key}`);
		byKey.set(key, ref);
	}
}

function main() {
	const locales = collectLocales();
	const records = loadAllMdx(locales);
	console.log(`Loaded ${records.length} items from MDX`);
	assertUniqueKeys(records);

	// 1. Per-game bundle (raw snake_case, wrapped).
	const entries = records.map(stripAstroFields);
	const bundle = {
		version: 1,
		count: entries.length,
		entries,
	};
	const bundleJson = JSON.stringify(bundle, null, 2) + '\n';

	// 2. Proto-canonical bundle (camelCase + enum prefixes) for cross-lang.
	const protoItems = entries.map((entry) =>
		protoTransform(stripNonProtoFields(entry)),
	);
	const protoBundle = { items: protoItems };

	// 3. Encode to proto binary using the descriptor reflection.
	const wire = encodeRegistry(
		kbveProtoDescriptor(),
		'kbve.item.v1.ItemRegistry',
		protoBundle,
	);

	// 4. Write central artifacts.
	ensureDir(GENERATED_DIR);
	writeFileSync(CENTRAL_JSON, JSON.stringify(protoBundle, null, 2));
	writeFileSync(CENTRAL_BINPB, wire);
	console.log(`Wrote ${CENTRAL_JSON}`);
	console.log(`Wrote ${CENTRAL_BINPB} (${wire.length} bytes)`);

	writeFileSync(
		WEB_JSON,
		JSON.stringify({ items: entries }, null, 2) + '\n',
	);
	console.log(`Wrote ${WEB_JSON}`);

	// 5. Sync per-game.
	const localeArtifacts = encodeLocaleTables(locales, 'itemdb');
	for (const t of SYNC_TARGETS) {
		ensureDir(t.streamingAssetsDir);
		writeFileSync(resolve(t.streamingAssetsDir, 'itemdb.json'), bundleJson);
		writeFileSync(resolve(t.streamingAssetsDir, 'itemdb.binpb'), wire);
		for (const { table, encoded } of localeArtifacts) {
			writeFileSync(
				resolve(t.streamingAssetsDir, `itemdb.${table.locale}.json`),
				JSON.stringify(table),
			);
			writeFileSync(
				resolve(t.streamingAssetsDir, `itemdb.${table.locale}.binpb`),
				encoded,
			);
		}
		console.log(`Synced ${t.name} → ${t.streamingAssetsDir}`);
	}
}

main();
