#!/usr/bin/env node
/**
 * Generate Zod schemas for the spell registry using @kbve/devops codegen.
 *
 * Reads `packages/proto` -- the same descriptor `gen-spelldb-data.mjs` encodes
 * `spelldb-data.binpb` against -- rather than the per-proto
 * `descriptors/spelldb.binpb` compiled from `packages/data/proto`. Both trees
 * define a spell, and they disagree: the legacy one numbers `ref`/`key`/`id` as
 * 1/2/3 where the canonical one leads with the id, and carries its own
 * SpellSchool and SpellRarity ladders. The bytes on disk are the canonical
 * shape, so that is the shape the validating schema has to describe.
 *
 * A spell's school is an elemental affinity and its rarity is the shared
 * quality tier, so both come from `kbve.common.v1`, and its id is a
 * `kbve.type.v1.Ulid`. Those packages are read alongside `kbve.spell.v1`;
 * only RegistryMeta is referenced from common, so the rest of its messages are
 * excluded rather than emitted into a schema module about spells.
 *
 * Usage:
 *   npx tsx packages/data/codegen/gen-spelldb-zod.mjs
 */

import { generateAndWriteZod } from '../../npm/devops/src/lib/codegen/index.js';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { kbveProtoDescriptor } from './lib/proto-descriptor.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));

await generateAndWriteZod({
	descriptorPath: kbveProtoDescriptor(),
	configPath: resolve(__dirname, 'spelldb-zod-config.json'),
	outputPath: resolve(__dirname, 'generated/spelldb-schema.ts'),
	protoPackage: ['kbve.spell.v1', 'kbve.common.v1', 'kbve.type.v1'],
});

console.log('✓ Generated spelldb-schema.ts');
