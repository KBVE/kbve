#!/usr/bin/env node
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import openapiTS, { astToString } from 'openapi-typescript';

const root = new URL('../../../', import.meta.url);
const spec = 'apps/kbve/web/src/data/openapi.json';
const outputs = ['packages/core/src/api/schema.ts', 'packages/devops/src/lib/client/kbve/openapi-types.ts'];
const check = process.argv.includes('--check');

const types = astToString(await openapiTS(JSON.parse(readFileSync(new URL(spec, root), 'utf8'))));
const text = `/**
 * Auto-generated from ${spec} by \`moon run data-codegen:sync-openapi\`.
 * Do not edit.
 */

${types}`;

const stale = outputs.filter((path) => readFileSync(new URL(path, root), 'utf8') !== text);
if (!check) for (const path of stale) writeFileSync(fileURLToPath(new URL(path, root)), text);
for (const path of stale) console.log(`${check ? 'stale' : 'wrote'}: ${path}`);
if (check && stale.length) {
	console.error('Run `moon run data-codegen:sync-openapi` and commit what it writes.');
	process.exit(1);
}
