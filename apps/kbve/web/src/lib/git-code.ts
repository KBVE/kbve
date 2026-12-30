import {
	type ShikiHighlighter,
	createShikiHighlighter,
} from '@astrojs/markdown-remark/shiki';

import {
	type MirrorFile,
	type MirrorRepo,
	fileHref,
	mirrorSource,
} from './git-mirror';
import {
	type ProtoOutline,
	type ProtoSymbol,
	blank,
	protoOutline,
	protoSymbols,
	resolveType,
	scopeAt,
} from './proto-outline';

let highlighter: Promise<ShikiHighlighter> | undefined;

// Both themes ride on every token as CSS variables; the page picks one from
// Starlight's data-theme, so the code follows the site's theme toggle.
const shiki = () =>
	(highlighter ??= createShikiHighlighter({
		themes: { light: 'github-light', dark: 'github-dark' },
	}));

export interface CodeLink {
	start: number;
	end: number;
	href: string;
	title: string;
}

export type Linker = (text: string, line: number, col: number) => CodeLink[];

export async function renderCode(
	code: string,
	lang: string,
	link?: Linker,
): Promise<string> {
	const h = await shiki();
	return h.codeToHtml(code.replace(/\n$/, ''), lang, {
		defaultColor: false,
		wrap: null,
		transformers: [
			{
				pre(node) {
					delete node.properties.style;
					delete node.properties.tabindex;
					node.properties.class = 'git-code-pre';
				},
				line(node, n) {
					node.properties.id = `L${n}`;
					node.children.unshift({
						type: 'element',
						tagName: 'a',
						properties: {
							class: 'git-ln',
							href: `#L${n}`,
							'data-n': String(n),
							'aria-label': `Line ${n}`,
						},
						children: [],
					});
				},
				span(node, line, col, _el, token) {
					const hits = link?.(token.content, line, col) ?? [];
					if (!hits.length) return;
					const text = token.content;
					const children: typeof node.children = [];
					let at = 0;
					for (const hit of hits) {
						if (hit.start > at)
							children.push({ type: 'text', value: text.slice(at, hit.start) });
						children.push({
							type: 'element',
							tagName: 'a',
							properties: {
								class: 'git-ref',
								href: hit.href,
								title: hit.title,
							},
							children: [
								{ type: 'text', value: text.slice(hit.start, hit.end) },
							],
						});
						at = hit.end;
					}
					if (at < text.length)
						children.push({ type: 'text', value: text.slice(at) });
					node.children = children;
				},
			},
		],
	});
}

export interface ProtoIndex {
	outlines: Map<string, ProtoOutline>;
	symbols: Map<string, ProtoSymbol>;
	// Who imports each file, the way back up a dependency.
	importers: Map<string, string[]>;
}

const indexes = new WeakMap<MirrorRepo, ProtoIndex>();

export function protoIndex(repo: MirrorRepo): ProtoIndex {
	const hit = indexes.get(repo);
	if (hit) return hit;
	const outlines = new Map<string, ProtoOutline>();
	for (const f of repo.files)
		if (f.path.endsWith('.proto'))
			outlines.set(f.path, protoOutline(mirrorSource(repo, f)));
	const symbols = protoSymbols(
		[...outlines].map(([path, outline]) => ({ path, outline })),
	);
	const importers = new Map<string, string[]>();
	for (const [path, o] of outlines)
		for (const imp of o.imports)
			if (outlines.has(imp.path))
				importers.set(imp.path, [...(importers.get(imp.path) ?? []), path]);
	const index = { outlines, symbols, importers };
	indexes.set(repo, index);
	return index;
}

const IDENT = /\.?[A-Za-z_]\w*(?:\.[A-Za-z_]\w*)*/g;

// Imports open the file they name; a type name opens its declaration. Neither
// fires inside a comment, which the blanked source shows as spaces.
export function protoLinker(
	repo: MirrorRepo,
	file: MirrorFile,
	src: string,
): Linker {
	const { outlines, symbols } = protoIndex(repo);
	const outline = outlines.get(file.path)!;
	const bare = blank(src).split('\n');
	const byPath = new Map(repo.files.map((f) => [f.path, f]));
	const here = (sym: ProtoSymbol) =>
		sym.path === file.path
			? `#L${sym.line}`
			: `${fileHref(repo, byPath.get(sym.path)!)}#L${sym.line}`;
	return (text, line, col) => {
		const code = bare[line - 1] ?? '';
		const imp = outline.imports.find((i) => i.line === line);
		if (imp) {
			const target = byPath.get(imp.path);
			const at = text.indexOf(imp.path);
			return target && at >= 0
				? [
						{
							start: at,
							end: at + imp.path.length,
							href: fileHref(repo, target),
							title: imp.path,
						},
					]
				: [];
		}
		const hits: CodeLink[] = [];
		for (const m of text.matchAll(IDENT)) {
			const start = m.index;
			if (code.slice(col + start, col + start + m[0].length) !== m[0]) continue;
			const sym = resolveType(m[0], scopeAt(outline, line), symbols);
			if (!sym || (sym.path === file.path && sym.line === line)) continue;
			hits.push({
				start,
				end: start + m[0].length,
				href: here(sym),
				title: `${sym.kind} in ${sym.path}`,
			});
		}
		return hits;
	};
}
