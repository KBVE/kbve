/**
 * proto-to-zod.mjs — Zod schemas for what the site reads, from the canonical protos.
 *
 * Usage: node apps/rareicon/web/codegen/proto-to-zod.mjs
 *
 * Each entry in TARGETS is one proto and the file its schemas land in:
 * icon.proto for the icon catalog's frontmatter, and facts.proto for the
 * facts.json the game writes and the landing, Steam and press pages render.
 *
 * The site validates every icon MDX frontmatter against these, so the schema
 * has to be the proto's and not a hand-written echo of it: a field added to
 * IconTerm and not to the collection schema is a field Astro strips on the way
 * in, silently, page by page.
 *
 * Unlike apps/memesh, one file is not enough -- icon.proto cites Extension,
 * RegistryMeta and Ulid from other modules -- so the imports are followed one
 * level and the messages that come back are emitted alongside. The parser is a
 * line reader rather than a compiler, which is what the memesh generator does
 * and is all proto3 with no maps and one oneof requires.
 */

import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { resolve, dirname, basename } from 'node:path';

// ── Config ──────────────────────────────────────────────────────────────────

const PROTO_ROOT = resolve('schemas/proto');
const GENERATED = 'apps/rareicon/web/astro/src/schemas/generated';
const TARGETS = [
	{ entry: 'kbve/icon/v1/icon.proto', output: `${GENERATED}/icon.zod.ts` },
	{ entry: 'kbve/rareicon/v1/facts.proto', output: `${GENERATED}/facts.zod.ts` },
];

// Scalar messages with no useful structure on the wire's far side. A Ulid is
// sixteen bytes in protobuf and twenty-six characters everywhere a human or a
// URL touches it, and frontmatter is the latter.
const WELL_KNOWN = {
	'google.protobuf.Timestamp': 'z.iso.datetime()',
	'kbve.type.v1.Ulid': 'z.string()',
	'kbve.type.v1.Uuid': 'z.string()',
};

// Enum -> const array, so the values read as the lowercase slugs the MDX
// writes rather than the SCREAMING_CASE the wire carries. The prefix is the
// enum's own name, and UNSPECIFIED drops: it is proto3's zero value, not a
// style anybody picks.
const stripEnumPrefix = (enumName, value) => {
	const prefix =
		enumName.replace(/([a-z0-9])([A-Z])/g, '$1_$2').toUpperCase() + '_';
	return value.startsWith(prefix) ? value.slice(prefix.length) : value;
};

const SCALARS = {
	double: 'z.number()',
	float: 'z.number()',
	int32: 'z.number()',
	int64: 'z.number()',
	uint32: 'z.number()',
	uint64: 'z.number()',
	sint32: 'z.number()',
	sint64: 'z.number()',
	fixed32: 'z.number()',
	fixed64: 'z.number()',
	sfixed32: 'z.number()',
	sfixed64: 'z.number()',
	bool: 'z.boolean()',
	string: 'z.string()',
	bytes: 'z.string()',
};

// ── Parse ───────────────────────────────────────────────────────────────────

function parseProto(source) {
	const imports = [];
	const enums = [];
	const messages = [];
	let pkg = '';

	const lines = source.split('\n');
	let i = 0;

	while (i < lines.length) {
		const line = lines[i].trim();

		if (!line || line.startsWith('//') || line.startsWith('syntax')) {
			i++;
			continue;
		}

		const pkgMatch = line.match(/^package\s+([\w.]+)\s*;/);
		if (pkgMatch) {
			pkg = pkgMatch[1];
			i++;
			continue;
		}

		const importMatch = line.match(/^import\s+"([^"]+)"\s*;/);
		if (importMatch) {
			imports.push(importMatch[1]);
			i++;
			continue;
		}

		// Services carry no data. Skip the whole block.
		if (line.startsWith('service ')) {
			let depth = 0;
			for (; i < lines.length; i++) {
				depth += (lines[i].match(/{/g) || []).length;
				depth -= (lines[i].match(/}/g) || []).length;
				if (depth <= 0 && lines[i].includes('}')) {
					i++;
					break;
				}
			}
			continue;
		}

		const enumMatch = line.match(/^enum\s+(\w+)\s*\{/);
		if (enumMatch) {
			const name = enumMatch[1];
			const values = [];
			i++;
			while (i < lines.length && lines[i].trim() !== '}') {
				const v = lines[i].trim().match(/^(\w+)\s*=\s*\d+\s*;/);
				if (v && !v[1].endsWith('_UNSPECIFIED')) {
					values.push(stripEnumPrefix(name, v[1]).toLowerCase());
				}
				i++;
			}
			i++;
			enums.push({ name, values });
			continue;
		}

		const msgMatch = line.match(/^message\s+(\w+)\s*\{/);
		if (msgMatch) {
			const { message, next } = parseMessage(lines, i, msgMatch[1]);
			messages.push(message);
			i = next;
			continue;
		}

		i++;
	}

	return { pkg, imports, enums, messages };
}

function parseField(line) {
	// `repeated string tags = 7;` / `optional IconViewBox viewbox = 13;`
	const m = line.match(
		/^(repeated\s+|optional\s+)?([\w.]+)\s+(\w+)\s*=\s*\d+\s*(\[[^\]]*\])?\s*;/,
	);
	if (!m) return null;
	return {
		rule: (m[1] || '').trim(),
		type: m[2],
		name: m[3],
	};
}

function parseMessage(lines, start, name) {
	const fields = [];
	const oneofs = [];
	let i = start + 1;

	while (i < lines.length) {
		const line = lines[i].trim();

		if (line === '}') {
			i++;
			break;
		}

		if (!line || line.startsWith('//')) {
			i++;
			continue;
		}

		const oneofMatch = line.match(/^oneof\s+(\w+)\s*\{/);
		if (oneofMatch) {
			const variants = [];
			i++;
			while (i < lines.length && lines[i].trim() !== '}') {
				const f = parseField(lines[i].trim());
				if (f) variants.push(f);
				i++;
			}
			i++;
			oneofs.push({ name: oneofMatch[1], variants });
			continue;
		}

		// Nested messages and enums are not used by this tree. Refuse rather
		// than emit a schema that silently omits them.
		if (/^(message|enum)\s+/.test(line)) {
			throw new Error(
				`${name}: nested type at "${line}" -- the generator does not handle these`,
			);
		}

		const field = parseField(line);
		if (field) fields.push(field);
		i++;
	}

	return { message: { name, fields, oneofs }, next: i };
}

// ── Resolve ─────────────────────────────────────────────────────────────────

// Reads the entry and everything it imports, one level deep, which is as deep
// as icon.proto goes. A transitive import that is not well-known would surface
// as an unresolved type below rather than as silence.
function load(path, seen = new Map()) {
	if (seen.has(path)) return seen;
	const source = readFileSync(resolve(PROTO_ROOT, path), 'utf8');
	const parsed = parseProto(source);
	seen.set(path, parsed);
	for (const imp of parsed.imports) {
		if (imp.startsWith('google/protobuf/')) continue;
		load(imp, seen);
	}
	return seen;
}

// ── Emit ────────────────────────────────────────────────────────────────────

function zodFor(type, known) {
	if (SCALARS[type]) return SCALARS[type];
	if (WELL_KNOWN[type]) return WELL_KNOWN[type];

	// Qualified name from another module, e.g. kbve.common.v1.Extension.
	const local = type.includes('.') ? type.split('.').pop() : type;
	if (known.enums.has(local)) return `${local}Schema`;
	if (known.messages.has(local)) return `${local}Schema`;

	throw new Error(`unresolved type: ${type}`);
}

function emitMessage(msg, known) {
	const lines = [`// ${msg.name}`, `export const ${msg.name}Schema = z.object({`];

	for (const f of msg.fields) {
		const base = zodFor(f.type, known);
		// proto3 has no presence on a repeated field: an empty list and an
		// absent one are the same thing, so both are accepted here.
		if (f.rule === 'repeated') {
			lines.push(`\t${f.name}: z.array(${base}).optional(),`);
		} else if (f.rule === 'optional') {
			lines.push(`\t${f.name}: ${base}.optional(),`);
		} else {
			lines.push(`\t${f.name}: ${base},`);
		}
	}

	for (const o of msg.oneofs) {
		const variants = o.variants
			.map((v) => `\t\t\tz.object({ ${v.name}: ${zodFor(v.type, known)} }),`)
			.join('\n');
		lines.push(`\t${o.name}: z`);
		lines.push('\t\t.union([');
		lines.push(variants);
		lines.push('\t\t])');
		lines.push('\t\t.optional(),');
	}

	lines.push('});');
	lines.push('');
	lines.push(`export type ${msg.name} = z.infer<typeof ${msg.name}Schema>;`);
	lines.push('');
	return lines.join('\n');
}

function emitEnum(e) {
	const plural = `${e.name}s`;
	const values = e.values.map((v) => `\t'${v}',`).join('\n');
	return [
		`export const ${plural} = [`,
		values,
		`] as const;`,
		'',
		`export type ${e.name}Value = (typeof ${plural})[number];`,
		'',
		`export const ${e.name}Schema = z.enum(${plural});`,
		'',
	].join('\n');
}

// A message may only cite messages already emitted, or the const reference is
// a temporal dead zone at import time rather than a type error at build time.
function ordered(messages, known) {
	const byName = new Map(messages.map((m) => [m.name, m]));
	const out = [];
	const done = new Set();

	const visit = (m, stack = new Set()) => {
		if (done.has(m.name)) return;
		if (stack.has(m.name)) {
			throw new Error(`cycle through ${m.name} -- zod needs a lazy schema here`);
		}
		stack.add(m.name);
		const cited = [
			...m.fields.map((f) => f.type),
			...m.oneofs.flatMap((o) => o.variants.map((v) => v.type)),
		];
		for (const type of cited) {
			const local = type.includes('.') ? type.split('.').pop() : type;
			if (byName.has(local) && local !== m.name) visit(byName.get(local), stack);
		}
		stack.delete(m.name);
		done.add(m.name);
		out.push(m);
	};

	for (const m of messages) visit(m);
	return out;
}

function generate({ entry, output }) {
	const modules = load(entry);

	const enums = [];
	const messages = [];
	for (const parsed of modules.values()) {
		enums.push(...parsed.enums);
		// A message the emitter already has a scalar for is not emitted as a
		// shape of its own -- Ulid would arrive as { value: string } and nothing
		// in the site would know to unwrap it.
		for (const m of parsed.messages) {
			if (WELL_KNOWN[`${parsed.pkg}.${m.name}`]) continue;
			messages.push(m);
		}
	}

	const known = {
		enums: new Map(enums.map((e) => [e.name, e])),
		messages: new Map(messages.map((m) => [m.name, m])),
	};

	const body = [
		'/**',
		' * AUTO-GENERATED by apps/rareicon/web/codegen/proto-to-zod.mjs -- DO NOT EDIT',
		' *',
		` * Source: schemas/proto/${entry}`,
		' */',
		'',
		"import { z } from 'zod';",
		'',
		...enums.map(emitEnum),
		...ordered(messages, known).map((m) => emitMessage(m, known)),
	].join('\n');

	const path = resolve(output);
	mkdirSync(dirname(path), { recursive: true });
	writeFileSync(path, body);
	console.log(
		`${basename(path)}: ${enums.length} enums, ${messages.length} messages -> ${path}`,
	);
}

for (const target of TARGETS) generate(target);
