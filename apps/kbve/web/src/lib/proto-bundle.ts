import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

import {
	type DescMessage,
	type Registry,
	createFileRegistry,
	fromBinary,
	toJson,
} from '@bufbuild/protobuf';
import { FileDescriptorSetSchema } from '@bufbuild/protobuf/wkt';

import { findRepoRoot } from '@/data/platform/pins';

// Each db kbve-registry encodes, by the message its .binpb holds. The rows are
// published from those bytes rather than converted a second time here, so an
// outside decoder reads exactly what the game embeds.
export const REGISTRIES = {
	itemdb: 'kbve.item.v1.ItemRegistry',
	npcdb: 'kbve.npc.v1.NpcRegistry',
	mapdb: 'kbve.map.v1.MapRegistry',
	spelldb: 'kbve.spell.v1.SpellRegistry',
	callingdb: 'kbve.calling.v1.CallingRegistry',
	statusdb: 'kbve.status.v1.StatusRegistry',
	battledb: 'kbve.battle.v1.BattleRegistry',
	ruledb: 'kbve.rule.v1.RuleRegistry',
	grounddb: 'kbve.map.v1.GroundRegistry',
	habitatdb: 'kbve.map.v1.HabitatRegistry',
	dialoguedb: 'kbve.dialogue.v1.DialogueRegistry',
	professiondb: 'kbve.profession.v1.ProfessionRegistry',
	bonedb: 'kbve.bones.v1.BoneRegistry',
	questdb: 'kbve.quest.v1.QuestRegistry',
	vehicledb: 'kbve.vehicle.v1.VehicleRegistry',
} as const;

export type RegistryDb = keyof typeof REGISTRIES;

export interface ProtoFile {
	path: string;
	package: string;
	imports: string[];
	sha256: string;
	source: string;
}

const IMPORT_RE = /^\s*import\s+(?:public\s+|weak\s+)?"([^"]+)"\s*;/gm;
const PACKAGE_RE = /^\s*package\s+([\w.]+)\s*;/m;

// google/protobuf/* ships with every protoc and buf, so a consumer already has it.
const isWellKnown = (path: string) => path.startsWith('google/protobuf/');

const repo = () => findRepoRoot();
// The kbve-web image sets GIT_MIRROR_FILES to the tree kbve.com/git publishes,
// so a schema is public here only once it is screened and reviewed there.
const includeRoot = () =>
	process.env.GIT_MIRROR_FILES
		? join(process.env.GIT_MIRROR_FILES, 'kbve/proto')
		: join(repo(), 'schemas/proto');

const cache = new Map<string, ProtoFile>();

function load(path: string): ProtoFile {
	const hit = cache.get(path);
	if (hit) return hit;
	const source = readFileSync(join(includeRoot(), path), 'utf8');
	const file: ProtoFile = {
		path,
		package: PACKAGE_RE.exec(source)?.[1] ?? '',
		imports: [...source.matchAll(IMPORT_RE)].map((m) => m[1]),
		sha256: createHash('sha256').update(source).digest('hex'),
		source,
	};
	cache.set(path, file);
	return file;
}

const byPath = (a: ProtoFile, b: ProtoFile) => a.path.localeCompare(b.path);

export function closure(root: string): ProtoFile[] {
	const seen = new Map<string, ProtoFile>();
	const walk = (path: string) => {
		if (seen.has(path) || isWellKnown(path)) return;
		const file = load(path);
		seen.set(path, file);
		file.imports.forEach(walk);
	};
	walk(root);
	return [...seen.values()].sort(byPath);
}

// Only the versioned kbve/<domain>/v1 tree: kbve/common.proto and meme/ are the
// superseded pair the README keeps for memes-web, not a contract to hand out.
export function allFiles(): ProtoFile[] {
	return readdirSync(join(includeRoot(), 'kbve'), { recursive: true })
		.map(String)
		.filter((rel) => /^[^/]+\/v\d+\/[^/]+\.proto$/.test(rel))
		.map((rel) => load(`kbve/${rel}`))
		.sort(byPath);
}

export function wellKnownImports(files: ProtoFile[]): string[] {
	return [
		...new Set(files.flatMap((f) => f.imports.filter(isWellKnown))),
	].sort();
}

let descriptor: Uint8Array | undefined;

// Compiled here rather than committed: the .proto files stay the only artifact,
// and buf is the same compiler kbve-proto and @kbve/proto generate with.
export function descriptorSet(): Uint8Array {
	descriptor ??= execFileSync(
		join(repo(), 'node_modules/.bin/buf'),
		[
			'build',
			includeRoot(),
			'--exclude-source-info',
			'--exclude-path',
			join(includeRoot(), 'meme'),
			'--exclude-path',
			join(includeRoot(), 'kbve/common.proto'),
			'-o',
			'-#format=binpb',
		],
		{ cwd: repo(), maxBuffer: 64 * 1024 * 1024 },
	);
	return descriptor;
}

let registry: Registry | undefined;

function protoRegistry(): Registry {
	registry ??= createFileRegistry(
		fromBinary(FileDescriptorSetSchema, descriptorSet()),
	);
	return registry;
}

function message(typeName: string): DescMessage {
	const desc = protoRegistry().getMessage(typeName);
	if (!desc) throw new Error(`${typeName} is not in schemas/proto`);
	return desc;
}

export function registryBytes(db: RegistryDb): Uint8Array {
	return readFileSync(join(repo(), 'crates/kbve-registry/data', `${db}.binpb`));
}

export function registryJson(db: RegistryDb): unknown {
	const desc = message(REGISTRIES[db]);
	return toJson(desc, fromBinary(desc, registryBytes(db)), {
		registry: protoRegistry(),
	});
}

export function dbRoots(): Record<string, string> {
	return {
		...Object.fromEntries(
			Object.entries(REGISTRIES).map(([db, type]) => [
				db,
				message(type).file.proto.name,
			]),
		),
	};
}

export const isRegistryDb = (db: string): db is RegistryDb => db in REGISTRIES;
