import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createFileRegistry, fromBinary, ScalarType, toJson, type DescField, type DescMessage, type FileRegistry } from '@bufbuild/protobuf';
import { scalarZeroValue } from '@bufbuild/protobuf/reflect';
import { FeatureSet_FieldPresence, FileDescriptorSetSchema } from '@bufbuild/protobuf/wkt';
import { ItemSchema } from '../src/itemdb-schema.ts';
import { WorldObjectDefSchema, ZoneSchema } from '../src/mapdb-schema.ts';
import { NpcSchema } from '../src/npcdb-schema.ts';
import { ProfessionSchema } from '../src/professiondb-schema.ts';
import { QuestSchema } from '../src/questdb-schema.ts';
import { SpellSchema } from '../src/spelldb-schema.ts';
import { StatusRuleSchema } from '../src/statusdb-schema.ts';
import { transformEnumValue } from './enum-mapper.ts';
import type { EnumConfig } from './types.ts';

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const root = resolve(pkg, '../..');
const CROCKFORD = '0123456789ABCDEFGHJKMNPQRSTVWXYZ';

const TABLES = {
	itemdb: { registry: 'kbve.item.v1.ItemRegistry', schema: ItemSchema },
	mapdb: { registry: 'kbve.map.v1.MapRegistry', schema: WorldObjectDefSchema, field: 'object_defs' },
	zonedb: { registry: 'kbve.map.v1.MapRegistry', schema: ZoneSchema, field: 'zones', file: 'mapdb' },
	npcdb: { registry: 'kbve.npc.v1.NpcRegistry', schema: NpcSchema },
	spelldb: { registry: 'kbve.spell.v1.SpellRegistry', schema: SpellSchema },
	statusdb: { registry: 'kbve.status.v1.StatusRegistry', schema: StatusRuleSchema },
	questdb: { registry: 'kbve.quest.v1.QuestRegistry', schema: QuestSchema },
	professiondb: { registry: 'kbve.profession.v1.ProfessionRegistry', schema: ProfessionSchema },
};
export type Table = keyof typeof TABLES;
type Row = Record<string, unknown> & { ref?: unknown };
type Enums = Record<string, EnumConfig>;

/** Games that carry their rows in their own source: the list of them, and the files it makes. */
export const GAMES = [{ list: 'apps/chuckrpg/game/bake/rows.json', out: 'apps/chuckrpg/game/src/rows.ts', rust: 'apps/chuckrpg/game/sim/src/rows.rs' }];

function ulid(base64: string): string {
	let n = BigInt(`0x${Buffer.from(base64, 'base64').toString('hex')}`);
	let text = '';
	for (let i = 0; i < 26; i++, n >>= 5n) text = CROCKFORD[Number(n & 31n)] + text;
	return text;
}

const WIDE = [ScalarType.INT64, ScalarType.UINT64, ScalarType.SINT64, ScalarType.FIXED64, ScalarType.SFIXED64];

/** Proto JSON as the Zod schemas read it: ids as text, enums by their short names, floats as they were written. */
function plain(desc: DescMessage, json: Row, enums: Enums): Row {
	const row: Row = {};
	for (const field of desc.fields) {
		const value = json[field.name];
		if (value === undefined) {
			// Proto JSON leaves a zero out, and the schemas want it.
			if (field.fieldKind === 'scalar' && field.presence === FeatureSet_FieldPresence.IMPLICIT) row[field.name] = scalarZeroValue(field.scalar, false);
			continue;
		}
		const one = (v: unknown): unknown => {
			if (field.enum) {
				const named = field.enum.values.find((e) => e.name === v);
				return named && (transformEnumValue(named, field.enum, enums[field.enum.typeName]) ?? undefined);
			}
			if (field.message?.name.toLowerCase() === 'ulid') return ulid((v as { value: string }).value);
			if (field.message) return plain(field.message, v as Row, enums);
			// Proto JSON writes a 64-bit integer as text, and the schemas want a number.
			if (typeof v === 'string' && field.scalar !== undefined && WIDE.includes(field.scalar)) return Number(v);
			return typeof v === 'number' ? Number(v.toPrecision(7)) : v;
		};
		if (field.fieldKind === 'list') row[field.name] = (value as unknown[]).map(one);
		else if (field.fieldKind === 'map') row[field.name] = Object.fromEntries(Object.entries(value as Row).map(([k, v]) => [k, one(v)]));
		// The schemas hold a oneof's member under the oneof's name.
		else if (field.oneof) row[field.oneof.name] = { [field.name]: one(value) };
		else row[field.name] = one(value);
	}
	return row;
}

const registry = (): FileRegistry => createFileRegistry(fromBinary(FileDescriptorSetSchema, readFileSync(resolve(root, 'crates/kbve-proto/src/descriptor.binpb'))));

/** Every row of a table, from the registry the games embed. */
export function read(table: Table): Row[] {
	const types = registry();
	const desc = types.getMessage(TABLES[table].registry);
	if (!desc) throw new Error(`${TABLES[table].registry} is not in the descriptor set`);
	const { field, file = table } = TABLES[table] as { field?: string; file?: string };
	const { enums } = JSON.parse(readFileSync(resolve(pkg, 'config', `${file}.json`), 'utf8')) as { enums: Enums };
	const json = toJson(desc, fromBinary(desc, readFileSync(resolve(root, 'crates/kbve-registry/data', `${file}.binpb`))), { registry: types, useProtoFieldName: true });
	const all = plain(desc, json as Row, enums);
	return (field ? all[field] : Object.values(all).find(Array.isArray)) as Row[];
}

const SCALARS: Partial<Record<ScalarType, string>> = {
	[ScalarType.STRING]: 'string',
	[ScalarType.BOOL]: 'boolean',
	...Object.fromEntries([ScalarType.INT32, ScalarType.UINT32, ScalarType.SINT32, ScalarType.FIXED32, ScalarType.SFIXED32, ScalarType.FLOAT, ScalarType.DOUBLE].map((s) => [s, 'number'])),
};

function typeOf(field: DescField): string {
	const one = field.message?.name ?? (field.scalar && SCALARS[field.scalar]);
	if (!one) throw new Error(`${field.parent.typeName} ${field.name} has no type a game can hold`);
	return field.fieldKind === 'list' ? `${one}[]` : field.fieldKind === 'map' ? `Record<string, ${one}>` : one;
}

/** The messages named, as interfaces with the proto's own field names, for what a game keeps itself. */
export function interfaces(names: string[]): string {
	const types = registry();
	return names.map((name) => {
		const desc = types.getMessage(name);
		if (!desc) throw new Error(`${name} is not in the descriptor set`);
		const missing = desc.fields.find((f) => f.message && !names.includes(f.message.typeName));
		if (missing) throw new Error(`${name} needs ${missing.message!.typeName} beside it`);
		const fields = desc.fields.map((f) => `\t${f.name}${f.presence === FeatureSet_FieldPresence.EXPLICIT ? '?' : ''}: ${typeOf(f)};\n`);
		return `\n/** ${name} */\nexport interface ${desc.name} {\n${fields.join('')}}\n`;
	}).join('');
}

/** The numbers of the enums named, by their short names in small letters. */
export function numbers(names: string[]): string {
	const types = registry();
	return names.map((name) => {
		const desc = types.getEnum(name);
		if (!desc) throw new Error(`${name} is not in the descriptor set`);
		const values = desc.values.map((v) => `\t${v.name.slice(desc.sharedPrefix?.length ?? 0).toLowerCase()}: ${v.number},\n`);
		return `\n/** ${name} */\nexport const ${desc.name} = {\n${values.join('')}} as const;\n`;
	}).join('');
}

const HEADER = '// Generated by `moon run proto-zod:rows` from schemas/proto and docs/*db. Edit them there, or the list in bake/rows.json.\n';

type Wanted = Partial<Record<Table, Record<string, string[]>>>;
type List = { types?: string[]; enums?: string[]; rust?: Wanted } & Wanted;

function find(all: Row[], table: Table, ref: string): Row {
	const found = all.find((r) => r.ref === ref);
	if (!found) throw new Error(`${table} has no row ${ref}`);
	return TABLES[table].schema.parse(found) as Row;
}

/** The source of a game's rows: the messages and enums it names, and from each table, the fields it names of the rows it names. */
export function rows({ types = [], enums = [], rust: _, ...list }: List): string {
	let source = HEADER;
	source += interfaces(types) + numbers(enums);
	for (const [table, wanted] of Object.entries(list) as [Table, Record<string, string[]>][]) {
		const all = read(table);
		const picked = Object.entries(wanted).map(([ref, fields]) => {
			const row = find(all, table, ref);
			return [ref, Object.fromEntries(fields.map((f) => {
				if (row[f] === undefined) throw new Error(`${table} ${ref} has no ${f}`);
				return [f, row[f]];
			}))];
		});
		source += `\nexport const ${table} = ${JSON.stringify(Object.fromEntries(picked), null, '\t')} as const;\n`;
	}
	return source;
}

/** The numbers a list names under `rust`, each by its path in the row, as consts named for the row and the path's last part. */
export function rust({ rust: list = {} }: List): string {
	let source = HEADER;
	for (const [table, wanted] of Object.entries(list) as [Table, Record<string, string[]>][]) {
		const all = read(table);
		for (const [ref, paths] of Object.entries(wanted)) {
			const row = find(all, table, ref);
			source += '\n';
			for (const path of paths) {
				const value = path.split('.').reduce<unknown>((v, key) => (v as Row | undefined)?.[key], row);
				if (typeof value !== 'number') throw new Error(`${table} ${ref} has no number ${path}`);
				const name = `${ref}_${path.split('.').at(-1)}`.replaceAll('-', '_').toUpperCase();
				source += `pub const ${name}: f32 = ${Number.isInteger(value) ? value.toFixed(1) : value};\n`;
			}
		}
	}
	return source;
}

if (process.argv[1] === fileURLToPath(import.meta.url))
	for (const game of GAMES) {
		const list = JSON.parse(readFileSync(resolve(root, game.list), 'utf8')) as List;
		writeFileSync(resolve(root, game.out), rows(list));
		writeFileSync(resolve(root, game.rust), rust(list));
	}
