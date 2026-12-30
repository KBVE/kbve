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
 * Outputs (per-game sync — Unity-friendly, raw frontmatter):
 *   apps/rareicon/unity/Assets/StreamingAssets/itemdb.json
 *     — { version, count, entries: [...snake_case frontmatter...] }
 *     Mirrors the gen-mapdb-data.mjs wrapper convention so Newtonsoft can
 *     deserialise directly into an ItemDBBundle POCO (see ItemDBDef.cs).
 *   apps/rareicon/unity/Assets/StreamingAssets/itemdb.binpb
 *     — Byte-for-byte copy of the central binpb. Lets future Burst / uniti
 *     paths consume the same wire format.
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
// generated zod ItemRegistry/Item types verbatim. Lets TS consumers (cryptothrone)
// import the canonical `Item` type instead of hand-rolling a second shape. The
// camelCase CENTRAL_JSON stays the proto-canonical artifact for Unreal/binpb.
const WEB_JSON = resolve(GENERATED_DIR, 'itemdb.json');

// Per-game sync targets — each Unity game mirrors both formats into its
// StreamingAssets so the runtime loader finds them at boot, and gets
// ItemId.Generated.cs / ItemDBRefMap.Generated.cs dropped into Scripts/
// so new mdx entries flow through to C# without any handwritten edits.
const SYNC_TARGETS = [
	{
		name: 'rareicon',
		streamingAssetsDir: resolve(
			repoRoot,
			'apps/rareicon/unity/Assets/StreamingAssets',
		),
		itemIdPath: resolve(
			repoRoot,
			'apps/rareicon/unity/Assets/_RareIcon/Scripts/ECS/DB/Items/Data/ItemId.Generated.cs',
		),
		refMapPath: resolve(
			repoRoot,
			'apps/rareicon/unity/Assets/_RareIcon/Scripts/ECS/DB/Items/Data/ItemDBRefMap.Generated.cs',
		),
	},
	{
		// Godot rather than Unity: it reads the same two files out of its own asset
		// folder and has no use for the generated C#, so it names no C# paths.
		name: 'friendslop',
		streamingAssetsDir: resolve(
			repoRoot,
			'apps/friendslop/godot-friendslop/assets/itemdb',
		),
	},
];

// mdx `ref` slugs whose PascalCase would not match the existing ItemId
// enum member name. Empty by convention — every item's enum member name
// is the PascalCase of its mdx ref, with no manual aliasing.
const ENUM_NAME_ALIAS = {};

// Reserved for items that ever need a stable numeric id before their mdx
// file is authored. Empty under steady state, every item is mdx-first.
const LEGACY_ITEMS = [];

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

function pascalCase(slug) {
	return slug
		.split('-')
		.filter(Boolean)
		.map((w) => w.charAt(0).toUpperCase() + w.slice(1))
		.join('');
}

function enumNameForRef(ref) {
	return ENUM_NAME_ALIAS[ref] ?? pascalCase(ref);
}

function buildEnumMembers(records) {
	const byName = new Map();
	const members = [];
	for (const r of records) {
		const name = enumNameForRef(r.ref);
		if (byName.has(name)) {
			throw new Error(
				`Duplicate ItemId name '${name}' — refs '${r.ref}' and '${byName.get(name)}' both resolve to it`,
			);
		}
		if (r.key > 65535) {
			throw new Error(
				`Item '${r.ref}' has key ${r.key} which overflows ushort; ItemId enum is repr u16`,
			);
		}
		byName.set(name, r.ref);
		members.push({ name, id: r.key, ref: r.ref });
	}
	for (const legacy of LEGACY_ITEMS) {
		if (byName.has(legacy.name)) continue;
		byName.set(legacy.name, null);
		members.push({ name: legacy.name, id: legacy.id });
	}
	const byId = new Map();
	for (const m of members) {
		if (byId.has(m.id)) {
			throw new Error(
				`Duplicate ItemId numeric id ${m.id}: '${m.name}' collides with '${byId.get(m.id)}'`,
			);
		}
		byId.set(m.id, m.name);
	}
	members.sort((a, b) => a.id - b.id);
	return members;
}

function emitItemIdSource(members) {
	const lines = [
		'// <auto-generated/>',
		'// Source: packages/data/codegen/gen-itemdb-data.mjs',
		'// Regenerate: moon run data-codegen:sync-itemdb',
		'',
		'namespace RareIcon',
		'{',
		'    /// <summary>mdx-driven item identifiers. Numeric values are each mdx `key`; legacy-only members live in the 60000+ range until they graduate to mdx.</summary>',
		'    public enum ItemId : ushort',
		'    {',
	];
	for (const m of members) {
		const comment = m.ref ? `  // ${m.ref}` : '  // legacy';
		lines.push(`        ${m.name} = ${m.id},${comment}`);
	}
	lines.push('    }');
	lines.push('}');
	return lines.join('\n') + '\n';
}

function emitRefMapSource(members) {
	const mdxMembers = members.filter((m) => m.ref);
	const lines = [
		'// <auto-generated/>',
		'// Source: packages/data/codegen/gen-itemdb-data.mjs',
		'// Regenerate: moon run data-codegen:sync-itemdb',
		'',
		'using System.Collections.Generic;',
		'',
		'namespace RareIcon',
		'{',
		'    /// <summary>Generated mdx ref → <see cref="ItemId"/> lookup. <see cref="ItemDB"/> walks <see cref="ItemDBCache"/> and resolves each entry through this map to materialise its blittable <see cref="ItemDef"/>.</summary>',
		'    public static class ItemDBRefMap',
		'    {',
		'        public static readonly IReadOnlyDictionary<string, ItemId> RefToId = new Dictionary<string, ItemId>',
		'        {',
	];
	for (const m of mdxMembers) {
		lines.push(`            { "${m.ref}", ItemId.${m.name} },`);
	}
	lines.push('        };');
	lines.push('    }');
	lines.push('}');
	return lines.join('\n') + '\n';
}

function main() {
	const locales = collectLocales();
	const records = loadAllMdx(locales);
	console.log(`Loaded ${records.length} items from MDX`);

	// 1. Unity-friendly bundle (raw snake_case, wrapped).
	const unityEntries = records.map(stripAstroFields);
	const unityBundle = {
		version: 1,
		count: unityEntries.length,
		entries: unityEntries,
	};
	const unityJson = JSON.stringify(unityBundle, null, 2) + '\n';

	// 2. Proto-canonical bundle (camelCase + enum prefixes) for cross-lang.
	const protoItems = unityEntries.map((entry) =>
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
		JSON.stringify({ items: unityEntries }, null, 2) + '\n',
	);
	console.log(`Wrote ${WEB_JSON}`);

	// 5. Build ItemId enum + ref map from mdx + legacy holdouts.
	const members = buildEnumMembers(records);
	const itemIdSource = emitItemIdSource(members);
	const refMapSource = emitRefMapSource(members);
	const mdxCount = members.filter((m) => m.ref).length;
	const legacyCount = members.length - mdxCount;
	console.log(
		`Built ItemId enum: ${members.length} members (${mdxCount} mdx + ${legacyCount} legacy)`,
	);

	// 6. Sync per-game.
	const localeArtifacts = encodeLocaleTables(locales, 'itemdb');
	for (const t of SYNC_TARGETS) {
		ensureDir(t.streamingAssetsDir);
		writeFileSync(resolve(t.streamingAssetsDir, 'itemdb.json'), unityJson);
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
		// The generated C# is for the Unity consumers; a target that names no
		// paths for it is one that reads the data another way.
		if (!t.itemIdPath || !t.refMapPath) continue;
		ensureDir(dirname(t.itemIdPath));
		ensureDir(dirname(t.refMapPath));
		writeFileSync(t.itemIdPath, itemIdSource);
		writeFileSync(t.refMapPath, refMapSource);
		console.log(`         ${t.itemIdPath}`);
		console.log(`         ${t.refMapPath}`);
	}
}

main();
