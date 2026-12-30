export type ProtoKind = 'message' | 'enum' | 'service' | 'oneof' | 'rpc';

export interface ProtoDecl {
	kind: ProtoKind;
	name: string;
	// Package-qualified, nested names joined by dots: kbve.item.v1.Item.Stats.
	full: string;
	line: number;
	end: number;
	depth: number;
}

export interface ProtoImport {
	path: string;
	line: number;
}

export interface ProtoOutline {
	pkg: string | null;
	imports: ProtoImport[];
	decls: ProtoDecl[];
}

// Comments and strings are blanked rather than removed, so columns and braces
// inside them neither shift nor count.
export function blank(src: string): string {
	let out = '';
	let i = 0;
	while (i < src.length) {
		const c = src[i];
		const n = src[i + 1];
		if (c === '/' && n === '/') {
			while (i < src.length && src[i] !== '\n') ((out += ' '), i++);
		} else if (c === '/' && n === '*') {
			while (i < src.length && !(src[i] === '*' && src[i + 1] === '/'))
				((out += src[i] === '\n' ? '\n' : ' '), i++);
			out += '  ';
			i += 2;
		} else if (c === '"' || c === "'") {
			out += c;
			i++;
			while (i < src.length && src[i] !== c && src[i] !== '\n') {
				if (src[i] === '\\') ((out += ' '), i++);
				out += ' ';
				i++;
			}
			if (i < src.length) out += src[i++];
		} else {
			out += c;
			i++;
		}
	}
	return out;
}

const TOKEN =
	/\b(message|enum|service|oneof)\s+([A-Za-z_]\w*)\s*\{|\brpc\s+([A-Za-z_]\w*)|[{}]/g;

export function protoOutline(src: string): ProtoOutline {
	const lines = src.split('\n');
	const bare = blank(src).split('\n');
	let pkg: string | null = null;
	const imports: ProtoImport[] = [];
	const decls: ProtoDecl[] = [];
	// One entry per open brace; named ones are the scopes a nested name joins.
	const stack: { name: string | null; decl: ProtoDecl | null }[] = [];
	bare.forEach((text, i) => {
		const line = i + 1;
		const p = /^\s*package\s+([\w.]+)\s*;/.exec(text);
		if (p) pkg = p[1];
		if (/^\s*import\b/.test(text)) {
			const m = /^\s*import\s+(?:public\s+|weak\s+)?"([^"]+)"/.exec(lines[i]);
			if (m) imports.push({ path: m[1], line });
		}
		for (const m of text.matchAll(TOKEN)) {
			const scope = stack.flatMap((s) => (s.name ? [s.name] : []));
			const qualify = (name: string) =>
				[pkg, ...scope, name].filter(Boolean).join('.');
			if (m[1]) {
				const decl: ProtoDecl = {
					kind: m[1] as ProtoKind,
					name: m[2],
					full: qualify(m[2]),
					line,
					end: line,
					depth: scope.length,
				};
				decls.push(decl);
				// A oneof's fields belong to its message, not to a scope of its own.
				stack.push({ name: m[1] === 'oneof' ? null : m[2], decl });
			} else if (m[3]) {
				decls.push({
					kind: 'rpc',
					name: m[3],
					full: qualify(m[3]),
					line,
					end: line,
					depth: scope.length,
				});
			} else if (m[0] === '{') {
				stack.push({ name: null, decl: null });
			} else {
				const open = stack.pop();
				if (open?.decl) open.decl.end = line;
			}
		}
	});
	return { pkg, imports, decls };
}

// The innermost message enclosing a line, as the scope its type names resolve in.
export function scopeAt(outline: ProtoOutline, line: number): string {
	let best: ProtoDecl | null = null;
	for (const d of outline.decls)
		if (d.kind === 'message' && d.line <= line && line <= d.end)
			if (!best || d.depth > best.depth) best = d;
	return best?.full ?? outline.pkg ?? '';
}

export interface ProtoSymbol {
	path: string;
	line: number;
	kind: ProtoKind;
}

// Every message and enum a field can name, by full name, across one repo.
export function protoSymbols(
	files: { path: string; outline: ProtoOutline }[],
): Map<string, ProtoSymbol> {
	const out = new Map<string, ProtoSymbol>();
	for (const { path, outline } of files)
		for (const d of outline.decls)
			if (d.kind === 'message' || d.kind === 'enum')
				out.set(d.full, { path, line: d.line, kind: d.kind });
	return out;
}

// protobuf's own scoping: a relative name is tried in the innermost scope first
// and then each enclosing one, out to the root; a leading dot is already full.
export function resolveType(
	name: string,
	scope: string,
	symbols: Map<string, ProtoSymbol>,
): ProtoSymbol | null {
	if (name.startsWith('.')) return symbols.get(name.slice(1)) ?? null;
	const parts = scope ? scope.split('.') : [];
	for (let i = parts.length; i >= 0; i--) {
		const hit = symbols.get([...parts.slice(0, i), name].join('.'));
		if (hit) return hit;
	}
	return null;
}
