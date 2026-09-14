#!/usr/bin/env node
/**
 * Generate proto-canonical dialogue graph artifacts from the MDX source of truth.
 *
 * A conversation is authored here rather than on the NPC that holds it: several
 * NPCs can share one graph, a quest can drop the player into the middle of one,
 * and a conversation can exist before anyone speaks it. NPCs point at graphs
 * with `dialogue_graph_refs`.
 *
 * Inputs:
 *   docs/dialoguedb/*.mdx                                (authoritative catalog)
 *   packages/proto/kbve/dialogue/v1/dialogue.proto       (proto schema)
 *
 * Outputs:
 *   packages/data/codegen/generated/dialoguedb-data.json   (proto-canonical camelCase)
 *   packages/data/codegen/generated/dialoguedb-data.binpb  (wire-format proto binary)
 *
 * Usage:
 *   node packages/data/codegen/gen-dialoguedb-data.mjs
 */

import { readFileSync, writeFileSync, readdirSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import matter from 'gray-matter';
import {
	takeI18n,
	collectLocales,
	encodeLocaleTables,
} from './lib/i18n-slice.mjs';
import { encodeRegistry } from './proto-encode.mjs';
import { kbveProtoDescriptor } from './lib/proto-descriptor.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, '../../..');
const dialoguedbDir = resolve(repoRoot, 'docs/dialoguedb');
const generatedDir = resolve(__dirname, 'generated');
const outputJsonPath = resolve(generatedDir, 'dialoguedb-data.json');
const outputBinPath = resolve(generatedDir, 'dialoguedb-data.binpb');

// Keyed by `<parent>.<field>`, because `kind` means two different enums here:
// DialogueNode.kind and DialogueEffect.kind. Every other catalog can key on the
// field name alone; this one cannot, and a single table would silently prefix
// an effect with the node enum's name.
const ENUM_PREFIX = {
	'nodes.kind': 'DIALOGUE_NODE_KIND_',
	'onEnter.kind': 'DIALOGUE_EFFECT_KIND_',
	'onExit.kind': 'DIALOGUE_EFFECT_KIND_',
	'effects.kind': 'DIALOGUE_EFFECT_KIND_',
};

const ASTRO_ONLY_FIELDS = new Set(['title', 'template', 'sidebar']);

function snakeToCamel(key) {
	return key.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());
}

function transform(node, parentFieldCamel, grandparentFieldCamel) {
	if (node === null || node === undefined) return node;
	// An array shares its parent's name: `nodes: [...]` means each element is
	// still under `nodes`.
	if (Array.isArray(node)) {
		return node.map((c) =>
			transform(c, parentFieldCamel, grandparentFieldCamel),
		);
	}
	if (typeof node === 'object') {
		const out = {};
		for (const [rawKey, rawValue] of Object.entries(node)) {
			const camelKey = snakeToCamel(rawKey);
			if (ASTRO_ONLY_FIELDS.has(camelKey)) continue;
			out[camelKey] = transform(rawValue, camelKey, parentFieldCamel);
		}
		return out;
	}
	const prefix = ENUM_PREFIX[`${grandparentFieldCamel}.${parentFieldCamel}`];
	if (prefix && typeof node === 'string') {
		return `${prefix}${node.toUpperCase()}`;
	}
	return node;
}

function loadGraphsFromMdx(locales) {
	// readdir order is filesystem-dependent; sort so the artifacts come out
	// byte-identical on a contributor's macOS and in Linux CI.
	const files = readdirSync(dialoguedbDir)
		.filter((f) => f.endsWith('.mdx') && f !== 'index.mdx')
		.sort();
	const graphs = [];
	for (const file of files) {
		const { data } = matter(readFileSync(resolve(dialoguedbDir, file), 'utf8'));
		// Lift translations before the entry is read, so they never reach the
		// registry. A line is the most translated thing in the catalog.
		const i18n = takeI18n(data);
		if (!data.id || !data.ref || !data.name) continue;
		if (data.drafted === true) continue;
		locales.add(String(data.ref), i18n);
		graphs.push(transform(data));
	}
	return graphs;
}

function main() {
	const locales = collectLocales();
	const graphs = loadGraphsFromMdx(locales);
	console.log(`Loaded ${graphs.length} dialogue graphs from MDX`);

	const registryJson = { graphs };
	writeFileSync(outputJsonPath, JSON.stringify(registryJson, null, 2));
	console.log(`Wrote ${outputJsonPath}`);

	const wire = encodeRegistry(
		kbveProtoDescriptor(),
		'kbve.dialogue.v1.DialogueRegistry',
		registryJson,
	);
	writeFileSync(outputBinPath, wire);
	console.log(`Wrote ${outputBinPath} (${wire.length} bytes)`);

	// Locale tables ride alongside the registry, one file per language.
	for (const { table, encoded } of encodeLocaleTables(locales, 'dialoguedb')) {
		writeFileSync(
			resolve(generatedDir, `dialoguedb.${table.locale}.json`),
			JSON.stringify(table),
		);
		writeFileSync(
			resolve(generatedDir, `dialoguedb.${table.locale}.binpb`),
			encoded,
		);
	}
}

main();
