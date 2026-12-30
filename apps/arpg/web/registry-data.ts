import { readFileSync } from 'node:fs';
import path from 'node:path';

import { createFileRegistry, fromBinary, toJson } from '@bufbuild/protobuf';
import { FileDescriptorSetSchema } from '@bufbuild/protobuf/wkt';
import type { Plugin } from 'vite';

// The registries kbve-registry bakes from docs/*db, as the proto3 JSON the
// client reads; the server embeds the same bytes.
const MODULES: Record<string, { db: string; type: string }> = {
	'@kbve/itemdb-data': { db: 'itemdb', type: 'kbve.item.v1.ItemRegistry' },
	'@kbve/spelldb-data': {
		db: 'spelldb',
		type: 'kbve.spell.v1.SpellRegistry',
	},
};

export function registryData(repoRoot: string): Plugin {
	const prefix = '\0registry:';
	let registry: ReturnType<typeof createFileRegistry> | undefined;
	const protoRegistry = () =>
		(registry ??= createFileRegistry(
			fromBinary(
				FileDescriptorSetSchema,
				readFileSync(
					path.join(
						repoRoot,
						'crates/kbve-proto/src/descriptor.binpb',
					),
				),
			),
		));
	return {
		name: 'kbve-registry-data',
		enforce: 'pre',
		resolveId(id) {
			return id in MODULES ? prefix + id : undefined;
		},
		load(id) {
			if (!id.startsWith(prefix)) return undefined;
			const { db, type } = MODULES[id.slice(prefix.length)];
			const desc = protoRegistry().getMessage(type);
			if (!desc) throw new Error(`${type} is not in the descriptor set`);
			const bytes = readFileSync(
				path.join(repoRoot, 'crates/kbve-registry/data', `${db}.binpb`),
			);
			const json = toJson(desc, fromBinary(desc, bytes), {
				registry: protoRegistry(),
			});
			return `export default ${JSON.stringify(json)};`;
		},
	};
}
