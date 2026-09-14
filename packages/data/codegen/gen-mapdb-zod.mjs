#!/usr/bin/env node
/**
 * Generate Zod schemas for the map registry using @kbve/devops codegen.
 *
 * Reads `packages/proto` -- the same descriptor `gen-mapdb-data.mjs` encodes
 * `mapdb-data.binpb` against -- rather than the per-proto
 * `descriptors/mapdb.binpb` compiled from `packages/data/proto`.
 *
 * v1 splits the domain across climate, hex, object, politics, terrain,
 * tilemap, trade and zone, and moves Color, Bounds, Vec and Extension into
 * `kbve.common.v1`, so that package is read alongside `kbve.map.v1`. Only the
 * six common messages the map actually references are emitted.
 *
 * Usage:
 *   npx tsx packages/data/codegen/gen-mapdb-zod.mjs
 */

import { generateAndWriteZod } from '../../npm/devops/src/lib/codegen/index.js';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { kbveProtoDescriptor } from './lib/proto-descriptor.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));

await generateAndWriteZod({
	descriptorPath: kbveProtoDescriptor(),
	configPath: resolve(__dirname, 'mapdb-zod-config.json'),
	outputPath: resolve(__dirname, 'generated/mapdb-schema.ts'),
	protoPackage: ['kbve.map.v1', 'kbve.common.v1', 'kbve.type.v1'],
});

console.log('✓ Generated mapdb-schema.ts');
