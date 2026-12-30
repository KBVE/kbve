/**
 * llms.txt and llms-full.txt (https://llmstxt.org/) for every KBVE site.
 *
 * Pure renderers: each site gathers its own docs collection and spec at build
 * time and hands plain data in, so kbve.com and herbmail.com share one format
 * and nothing here depends on `astro:content`.
 */

export interface LlmsLink {
	title: string;
	url: string;
	description?: string;
}

export interface LlmsSection {
	heading: string;
	links: LlmsLink[];
	/** Entries past `limit` collapse into one line pointing here. */
	limit?: number;
	moreUrl?: string;
}

export interface LlmsEndpoint {
	method: string;
	path: string;
	summary: string;
}

export interface LlmsApi {
	heading: string;
	links?: LlmsLink[];
	groups: { heading: string; endpoints: LlmsEndpoint[] }[];
}

export interface LlmsIndex {
	title: string;
	summary: string;
	about?: string[];
	sections: LlmsSection[];
	api?: LlmsApi;
	optional?: LlmsLink[];
}

function link(l: LlmsLink): string {
	return `- [${l.title}](${l.url})${l.description ? ` — ${l.description}` : ''}`;
}

export function renderLlmsIndex(doc: LlmsIndex): string {
	const lines: string[] = [`# ${doc.title}`, '', `> ${doc.summary}`, ''];
	for (const p of doc.about ?? []) lines.push(p, '');

	for (const s of doc.sections) {
		if (!s.links.length) continue;
		lines.push(`## ${s.heading}`, '');
		const shown = s.limit ? s.links.slice(0, s.limit) : s.links;
		for (const l of shown) lines.push(link(l));
		const rest = s.links.length - shown.length;
		if (rest > 0 && s.moreUrl) {
			lines.push(
				`- ${rest} more entries in this section — see [/llms-full.txt](${s.moreUrl}) for the full corpus`,
			);
		}
		lines.push('');
	}

	if (doc.api) {
		lines.push(`## ${doc.api.heading}`, '');
		if (doc.api.links?.length) {
			for (const l of doc.api.links) lines.push(link(l));
			lines.push('');
		}
		for (const g of doc.api.groups) {
			if (!g.endpoints.length) continue;
			lines.push(`### ${g.heading}`, '');
			for (const ep of g.endpoints) lines.push(`- \`${ep.method} ${ep.path}\` — ${ep.summary}`);
			lines.push('');
		}
	}

	if (doc.optional?.length) {
		lines.push('## Optional', '');
		for (const l of doc.optional) lines.push(link(l));
		lines.push('');
	}

	return lines.join('\n');
}

export interface LlmsFullEntry {
	title: string;
	url: string;
	description?: string;
	body?: string;
}

export interface LlmsFull {
	title: string;
	summary: string;
	note?: string;
	entries: LlmsFullEntry[];
}

export function renderLlmsFull(doc: LlmsFull): string {
	const header = [`# ${doc.title}`, '', `> ${doc.summary}`, ''];
	if (doc.note) header.push(doc.note, '');
	header.push('---', '');

	const blocks = doc.entries.map((e) => {
		const block = [`# ${e.title}`];
		if (e.description) block.push('', `> ${e.description}`);
		block.push('', `Source: ${e.url}`, '');
		if (e.body) block.push(e.body, '');
		block.push('---', '');
		return block.join('\n');
	});

	return header.join('\n') + blocks.join('');
}

/** One docs page as plain Markdown, for agents that fetch `<page>.md`. */
export function renderMarkdownPage(page: { title: string; description?: string; url: string; body: string }): string {
	const head = [`# ${page.title}`, ''];
	if (page.description) head.push(`> ${page.description}`, '');
	head.push(`Source: ${page.url}`, '');
	return `${head.join('\n')}\n${page.body.trim()}\n`;
}

export function markdownResponse(body: string): Response {
	return new Response(body, {
		headers: {
			'Content-Type': 'text/markdown; charset=utf-8',
			'Cache-Control': 'public, max-age=3600',
		},
	});
}

export function truncateBody(s: string, max: number): string {
	return s.length <= max ? s : `${s.slice(0, max)}\n\n[…truncated, full source at MDX]`;
}

const HTTP_METHODS = ['get', 'post', 'put', 'patch', 'delete', 'head', 'options', 'trace'] as const;

interface OpenApiOperation {
	summary?: string;
	description?: string;
	operationId?: string;
	tags?: string[];
}

/**
 * Paths × methods of an OpenAPI spec, grouped by first tag. `order` puts
 * known tags first; the rest follow alphabetically.
 */
export function openApiGroups(
	spec: { paths?: Record<string, unknown> },
	opts: { order?: string[]; titles?: Record<string, string> } = {},
): LlmsApi['groups'] {
	const byTag = new Map<string, LlmsEndpoint[]>();
	for (const [path, raw] of Object.entries(spec.paths ?? {})) {
		const item = raw as Record<string, OpenApiOperation | undefined>;
		for (const method of HTTP_METHODS) {
			const op = item[method];
			if (!op) continue;
			const tag = op.tags?.[0] ?? 'untagged';
			const summary =
				op.summary?.trim() ||
				op.description?.split('\n')[0]?.trim() ||
				op.operationId ||
				'(no summary)';
			const list = byTag.get(tag) ?? [];
			list.push({ method: method.toUpperCase(), path, summary });
			byTag.set(tag, list);
		}
	}
	for (const list of byTag.values()) {
		list.sort((a, b) => a.path.localeCompare(b.path) || a.method.localeCompare(b.method));
	}
	const order = opts.order ?? [];
	const tags = [
		...order.filter((t) => byTag.has(t)),
		...[...byTag.keys()].filter((t) => !order.includes(t)).sort(),
	];
	return tags.map((tag) => ({
		heading: opts.titles?.[tag] ?? tag.charAt(0).toUpperCase() + tag.slice(1),
		endpoints: byTag.get(tag)!,
	}));
}

export function llmsResponse(body: string): Response {
	return new Response(body, {
		headers: {
			'Content-Type': 'text/plain; charset=utf-8',
			'Cache-Control': 'public, max-age=3600',
		},
	});
}
