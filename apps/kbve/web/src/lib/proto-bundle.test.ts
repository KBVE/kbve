import { readdirSync } from 'node:fs';
import { join } from 'node:path';

import { describe, expect, it } from 'vitest';

import { createFileRegistry, equals, fromBinary, fromJson } from '@bufbuild/protobuf';
import { FileDescriptorSetSchema } from '@bufbuild/protobuf/wkt';

import {
	REGISTRIES,
	type RegistryDb,
	allFiles,
	closure,
	dbRoots,
	descriptorSet,
	registryBytes,
	registryJson,
	wellKnownImports,
} from './proto-bundle';
import { findRepoRoot } from '@/data/platform/pins';

describe('proto bundle', () => {
	it('publishes every registry kbve-registry bakes', () => {
		const baked = readdirSync(join(findRepoRoot(), 'crates/kbve-registry/data'))
			.filter((f) => f.endsWith('.binpb'))
			.map((f) => f.replace(/\.binpb$/, ''))
			.sort();
		expect(Object.keys(REGISTRIES).sort()).toEqual(baked);
	});

	it('carries every import a served file names, so protoc resolves from /api/proto/ alone', () => {
		const files = allFiles();
		const served = new Set(files.map((f) => f.path));
		const wellKnown = new Set(wellKnownImports(files));
		for (const file of files) {
			for (const imp of file.imports) {
				expect(served.has(imp) || wellKnown.has(imp), `${file.path} -> ${imp}`).toBe(true);
			}
		}
	});

	it('serves the versioned tree and not the superseded pair', () => {
		const paths = allFiles().map((f) => f.path);
		expect(paths).not.toContain('kbve/common.proto');
		expect(paths.every((p) => /^kbve\/[^/]+\/v\d+\//.test(p))).toBe(true);
	});

	it('roots each db at a served file in its own package', () => {
		const served = new Set(allFiles().map((f) => f.path));
		for (const [db, root] of Object.entries(dbRoots())) {
			expect(served.has(root), db).toBe(true);
			expect(closure(root).find((f) => f.path === root)?.package, db).toMatch(/^kbve\.\w+\.v1$/);
		}
	});
});

describe('registry', () => {
	const reg = createFileRegistry(fromBinary(FileDescriptorSetSchema, descriptorSet()));

	// The published JSON is only the contract if a stock protobuf runtime reads
	// it back to the very message the game embeds.
	it.each(Object.keys(REGISTRIES) as RegistryDb[])('%s round-trips through proto JSON', (db) => {
		const desc = reg.getMessage(REGISTRIES[db])!;
		const embedded = fromBinary(desc, registryBytes(db));
		const published = fromJson(desc, registryJson(db) as never, { registry: reg });
		expect(equals(desc, published, embedded)).toBe(true);
	});
});
