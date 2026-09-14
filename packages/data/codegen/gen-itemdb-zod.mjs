#!/usr/bin/env node
/**
 * Generate Zod schemas for the item registry using @kbve/devops codegen.
 *
 * Reads `packages/proto` -- the same descriptor `proto-encode.mjs` encodes the
 * data artifacts against -- rather than the per-proto `descriptors/*.binpb`
 * compiled from `packages/data/proto`. Those two trees both defined an item
 * schema, and only the first one is what the `.binpb` on disk actually holds.
 *
 * Rarity, Element and EquipSlot live in `kbve.common.v1` there, and an item's
 * id is a `kbve.type.v1.Ulid` rather than a string, so those packages are read
 * alongside `kbve.item.v1`. Only four of their messages are referenced by an
 * item; the rest of `kbve.common.v1` is excluded rather than emitted into a
 * schema module about items.
 *
 * Usage:
 *   npx tsx packages/data/codegen/gen-itemdb-zod.mjs
 */

import { generateAndWriteZod } from '../../npm/devops/src/lib/codegen/index.js';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

import { kbveProtoDescriptor } from './lib/proto-descriptor.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));

await generateAndWriteZod({
	descriptorPath: kbveProtoDescriptor(),
	configPath: resolve(__dirname, 'itemdb-zod-config.json'),
	outputPath: resolve(__dirname, 'generated/itemdb-schema.ts'),
	protoPackage: ['kbve.item.v1', 'kbve.common.v1', 'kbve.type.v1'],
});

console.log('✓ Generated itemdb-schema.ts');
