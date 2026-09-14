#!/usr/bin/env node
/**
 * Generate Zod schemas for the NPC registry using @kbve/devops codegen.
 *
 * Reads `packages/proto` -- the same descriptor `gen-npcdb-data.mjs` encodes
 * `npcdb-data.binpb` against -- rather than the per-proto
 * `descriptors/npcdb.binpb` compiled from `packages/data/proto`. Both trees
 * define an NPC and they disagree, so the schema validating npcdb MDX was not
 * the schema the data was written with.
 *
 * Rarity, Element and EquipSlot live in `kbve.common.v1` there, and an NPC's id
 * is a `kbve.type.v1.Ulid`, so those packages are read alongside `kbve.npc.v1`.
 * Only Extension and RegistryMeta are referenced from common; the rest of it is
 * excluded rather than emitted into a schema module about NPCs.
 *
 * Usage:
 *   npx tsx packages/data/codegen/gen-npcdb-zod.mjs
 */

import { generateAndWriteZod } from '../../npm/devops/src/lib/codegen/index.js';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { kbveProtoDescriptor } from './lib/proto-descriptor.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));

await generateAndWriteZod({
	descriptorPath: kbveProtoDescriptor(),
	configPath: resolve(__dirname, 'npcdb-zod-config.json'),
	outputPath: resolve(__dirname, 'generated/npcdb-schema.ts'),
	protoPackage: ['kbve.npc.v1', 'kbve.common.v1', 'kbve.type.v1'],
});

console.log('✓ Generated npcdb-schema.ts');
