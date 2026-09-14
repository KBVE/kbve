#!/usr/bin/env node
/**
 * Generate Zod schemas for the profession registry using @kbve/devops codegen.
 *
 * Reads `packages/proto` -- the same descriptor `gen-professiondb-data.mjs`
 * encodes the data artifacts against -- rather than the per-proto
 * `descriptors/professiondb.binpb` compiled from `packages/data/proto`.
 *
 * v1 replaces profession.ResourceAmount with the shared
 * `kbve.common.v1.ItemAmount`, which is the same message item.CraftingIngredient
 * also collapsed into, so that package is read alongside
 * `kbve.profession.v1`.
 *
 * Usage:
 *   npx tsx packages/data/codegen/gen-professiondb-zod.mjs
 */

import { generateAndWriteZod } from '../../npm/devops/src/lib/codegen/index.js';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { kbveProtoDescriptor } from './lib/proto-descriptor.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));

await generateAndWriteZod({
	descriptorPath: kbveProtoDescriptor(),
	configPath: resolve(__dirname, 'professiondb-zod-config.json'),
	outputPath: resolve(__dirname, 'generated/professiondb-schema.ts'),
	protoPackage: ['kbve.profession.v1', 'kbve.common.v1', 'kbve.type.v1'],
});

console.log('✓ Generated professiondb-schema.ts');
