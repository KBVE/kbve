#!/usr/bin/env node
/**
 * Generate Zod schemas for the quest registry using @kbve/devops codegen.
 *
 * Reads `packages/proto` -- the same descriptor `gen-questdb-data.mjs` encodes
 * `questdb-data.binpb` against -- rather than the per-proto
 * `descriptors/questdb.binpb` compiled from `packages/data/proto`.
 *
 * v1 moves QuestStatus into `kbve.common.v1`, because dialogue gates on it and
 * it is not the quest domain's to own, and replaces QuestChoice's
 * consequence triple with `kbve.dialogue.v1` conditions and effects. Both
 * packages are read alongside `kbve.quest.v1` for that reason.
 *
 * Usage:
 *   npx tsx packages/data/codegen/gen-questdb-zod.mjs
 */

import { generateAndWriteZod } from '../../npm/devops/src/lib/codegen/index.js';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { kbveProtoDescriptor } from './lib/proto-descriptor.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));

await generateAndWriteZod({
	descriptorPath: kbveProtoDescriptor(),
	configPath: resolve(__dirname, 'questdb-zod-config.json'),
	outputPath: resolve(__dirname, 'generated/questdb-schema.ts'),
	protoPackage: [
		'kbve.quest.v1',
		'kbve.dialogue.v1',
		'kbve.common.v1',
		'kbve.type.v1',
	],
});

console.log('✓ Generated questdb-schema.ts');
