#!/usr/bin/env node
/**
 * Generate proto-canonical NPC data artifacts from the MDX source of truth.
 *
 * Mirrors gen-mapdb-data.mjs / gen-questdb-data.mjs.
 *
 * Inputs:
 *   docs/npcdb/*.mdx (authoritative catalog)
 *   packages/data/codegen/descriptors/npcdb.binpb     (proto schema descriptor)
 *
 * Outputs:
 *   packages/data/codegen/generated/npcdb-data.json   (proto-canonical camelCase JSON)
 *   packages/data/codegen/generated/npcdb-data.binpb  (wire-format proto binary)
 *   apps/rareicon/unity/Assets/StreamingAssets/npcdb.json   (mirror)
 *   apps/rareicon/unity/Assets/StreamingAssets/npcdb.binpb  (mirror)
 *
 * Also regenerates apps/rareicon/.../Generated/Proto/Npcdb.cs (+ Common.cs).
 *
 * Usage:
 *   node packages/data/codegen/gen-npcdb-data.mjs
 */

import {
	readFileSync,
	writeFileSync,
	readdirSync,
	mkdirSync,
	existsSync,
} from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import matter from 'gray-matter';
import { encodeRegistry } from './proto-encode.mjs';
import { kbveProtoDescriptor } from './lib/proto-descriptor.mjs';
import {
	takeI18n,
	collectLocales,
	encodeLocaleTables,
	assertLocaleParity,
} from './lib/i18n-slice.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, '../../..');
const npcdbDir = resolve(
	repoRoot,
	'docs/npcdb',
);
const generatedDir = resolve(__dirname, 'generated');
const outputJsonPath = resolve(generatedDir, 'npcdb-data.json');
const outputBinPath = resolve(generatedDir, 'npcdb-data.binpb');

const DB = 'npcdb';

const ENUM_PREFIX = {
	personality:      'PERSONALITY_',
	element:          'ELEMENT_',
	secondaryElement: 'ELEMENT_',
	rarity:           'RARITY_',
	rank:             'NPC_RANK_',
	family:           'CREATURE_FAMILY_',
	movementType:     'MOVEMENT_TYPE_',
	renderKind:       'CREATURE_RENDER_KIND_',
	schedule:         'CREATURE_SCHEDULE_',
	difficulty:       'DIFFICULTY_MODE_',
	slot:             'EQUIP_SLOT_',
	anim:             'SPRITE_ANIM_',
	growthRate:       'GROWTH_RATE_',
	category:         'MOVE_CATEGORY_',
	target:           'MOVE_TARGET_',
	stat:             'STAT_KIND_',
};

// Frontmatter keys that belong to the page rather than to the NPC. `template`
// and `sidebar` are Starlight's, and every npcdb entry carries them; encoding
// stopped at the first one with `key "template" is unknown`, so no npcdb
// artifact has been regenerated since the v1 schema landed.
//
// The names are checked at every nesting level, not just the top, so nothing
// here may collide with a real field name. None of the three appear anywhere
// in kbve/npc/v1.
const ASTRO_ONLY_FIELDS = new Set([
	'title',
	'template',
	'sidebar',
]);

// Authoring names the v1 schema spells differently, keyed `<parent>.<field>`.
//
// v1 folded the old FlavorPool and DialogueLine into one message, and the
// survivor kept DialogueLine's `trigger` over FlavorPool's `action`. The MDX
// still authors `action` -- 81 entries of it -- so the rename happens here
// rather than as a content migration, which would also have to wait on the
// npcdb Zod schema moving to packages/proto before the pages would validate.
//
// Keyed by parent so a rename can never reach a same-named field elsewhere.
const FIELD_RENAMES = {
	'flavorText.action': 'trigger',
};

// Keys the game-side JSON keeps but kbve/npc/v1 has no field for. Dropped on
// the way to the wire and nowhere else, so consumers of `npcdb.json` still see
// them.
//
// Mirrors the split gen-itemdb-data.mjs already draws: ASTRO_ONLY_FIELDS is
// page furniture and leaves the JSON too, these are real authoring data that
// simply has no wire representation. `role` is the clearest case -- neither the
// frozen npcdb.proto nor kbve/npc/v1 has ever had a field for it, so inventing
// a mapping onto `title` would be a schema decision made by a codegen script.
//
// `encodeRegistry` rejects an unknown key rather than silently encoding
// nothing, which is what makes the next renamed field fail the build instead of
// reaching consumers as a default -- so this set has to stay accurate.
// `dialogue` and `dialogue_tree` are RESERVED in kbve/npc/v1 (fields 24 and
// 50). v1 replaces them with `dialogue_graph_refs`, pointing at a
// kbve.dialogue.v1.DialogueGraph authored outside the NPC -- and no such graph
// exists yet, so there is nothing to point at. Converting the 8 inline
// `dialogue` blocks and 13 `dialogue_tree` blocks into graphs is its own lane
// with its own content decisions; parking them here keeps them in npcdb.json,
// where every current consumer reads them, instead of guessing a mapping.
const NOT_IN_PROTO = new Set(['role', 'dialogue', 'dialogueTree']);

/** Deep copy with every NOT_IN_PROTO key removed, for the wire encode only. */
function stripNotInProto(node) {
	if (Array.isArray(node)) return node.map(stripNotInProto);
	if (node !== null && typeof node === 'object') {
		const out = {};
		for (const [key, value] of Object.entries(node)) {
			if (NOT_IN_PROTO.has(key)) continue;
			out[key] = stripNotInProto(value);
		}
		return out;
	}
	return node;
}

function snakeToCamel(key) {
	return key.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());
}

function transform(node, parentFieldCamel) {
	if (node === null || node === undefined) return node;
	if (Array.isArray(node)) return node.map((c) => transform(c, parentFieldCamel));
	if (typeof node === 'object') {
		const out = {};
		for (const [rawKey, rawValue] of Object.entries(node)) {
			const camelKey = snakeToCamel(rawKey);
			if (ASTRO_ONLY_FIELDS.has(camelKey)) continue;
			const outKey =
				FIELD_RENAMES[`${parentFieldCamel}.${camelKey}`] ?? camelKey;
			out[outKey] = transform(rawValue, outKey);
		}
		return out;
	}
	if (
		parentFieldCamel &&
		ENUM_PREFIX[parentFieldCamel] &&
		typeof node === 'string'
	) {
		return `${ENUM_PREFIX[parentFieldCamel]}${node.toUpperCase()}`;
	}
	return node;
}

function loadNpcsFromMdx(locales) {
	// readdir order is filesystem-dependent; sort so the artifacts come out
	// byte-identical on a contributor's macOS and in Linux CI.
	const files = readdirSync(npcdbDir)
		.filter((f) => f.endsWith('.mdx') && f !== 'index.mdx')
		.sort();
	const npcs = [];
	for (const file of files) {
		const full = resolve(npcdbDir, file);
		const { data } = matter(readFileSync(full, 'utf8'));
		// Lift translations before anything else reads the entry, so they can never
		// reach the canonical registry.
		const i18n = takeI18n(data);
		if (!data.id || !data.ref || !data.name) continue;
		if (data.drafted === true) continue;
		locales.add(String(data.ref), i18n);
		npcs.push(transform(data));
	}
	return npcs;
}

function main() {
	const locales = collectLocales();
	const npcs = loadNpcsFromMdx(locales);
	console.log(`Loaded ${npcs.length} npc defs from MDX`);
	assertLocaleParity(locales, DB);

	const registryJson = { npcs };
	writeFileSync(outputJsonPath, JSON.stringify(registryJson, null, 2));
	console.log(`Wrote ${outputJsonPath}`);

	const wire = encodeRegistry(
		kbveProtoDescriptor(),
		'kbve.npc.v1.NpcRegistry',
		stripNotInProto(registryJson),
	);
	writeFileSync(outputBinPath, wire);
	console.log(`Wrote ${outputBinPath} (${wire.length} bytes)`);

	// Locale tables ride alongside the registry: same mirrors, one file per language,
	// so a runtime loads only the language it is showing.
	const localeArtifacts = encodeLocaleTables(locales, DB);

	const syncTargets = [
		{
			name: 'rareicon',
			dir: resolve(
				repoRoot,
				'apps/rareicon/unity/Assets/StreamingAssets',
			),
		},
		{
			name: 'friendslop',
			dir: resolve(repoRoot, 'apps/friendslop/godot-friendslop/assets/npcdb'),
		},
	];
	for (const t of syncTargets) {
		if (!existsSync(t.dir)) mkdirSync(t.dir, { recursive: true });
		writeFileSync(resolve(t.dir, 'npcdb.json'), JSON.stringify(registryJson));
		writeFileSync(resolve(t.dir, 'npcdb.binpb'), wire);
		for (const { table, encoded } of localeArtifacts) {
			writeFileSync(
				resolve(t.dir, `npcdb.${table.locale}.json`),
				JSON.stringify(table),
			);
			writeFileSync(resolve(t.dir, `npcdb.${table.locale}.binpb`), encoded);
		}
		console.log(`Synced ${t.name} → ${t.dir}`);
	}

}

main();
