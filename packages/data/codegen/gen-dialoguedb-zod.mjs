#!/usr/bin/env node
/**
 * Generate Zod schemas for the dialogue registry using @kbve/devops codegen.
 *
 * Reads `packages/proto` -- the same descriptor `gen-dialoguedb-data.mjs`
 * encodes the artifacts against. There is no frozen counterpart: dialogue is
 * the first domain authored against kbve.dialogue.v1 from the start, rather
 * than migrated into it.
 *
 * QuestStatus lives in `kbve.common.v1`, because a dialogue condition gates on
 * it, so that package is read alongside `kbve.dialogue.v1`.
 *
 * Usage:
 *   npx tsx packages/data/codegen/gen-dialoguedb-zod.mjs
 */

import { generateAndWriteZod } from '../../npm/devops/src/lib/codegen/index.js';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { kbveProtoDescriptor } from './lib/proto-descriptor.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));

await generateAndWriteZod({
	descriptorPath: kbveProtoDescriptor(),
	configPath: resolve(__dirname, 'dialoguedb-zod-config.json'),
	outputPath: resolve(__dirname, 'generated/dialoguedb-schema.ts'),
	protoPackage: ['kbve.dialogue.v1', 'kbve.common.v1', 'kbve.type.v1'],
});

console.log('✓ Generated dialoguedb-schema.ts');
