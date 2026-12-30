/**
 * /llms-full.txt — full doc corpus per https://llmstxt.org/.
 *
 * Every long-form entry in the docs collection, separated by `---` with a
 * title + URL header so models can cite individual pages. Bodies are the raw
 * MDX (imports and JSX left in); models tolerate the noise better than a
 * regex cleanup layer would earn.
 *
 * The format lives in @kbve/astro/llms, shared with herbmail.com.
 * The shorter index lives at /llms.txt.
 */
import { getCollection } from 'astro:content';
import { llmsResponse, renderLlmsFull, truncateBody, type LlmsFullEntry } from '@kbve/astro/llms';

const SITE = 'https://kbve.com';

/** itemdb / npcdb / mapdb / questdb are data tables, not narrative docs, and
 * would balloon the file without helping comprehension. */
const INCLUDED_CATEGORY_PREFIXES = [
	'project/',
	'application/',
	'gdd/',
	'journal/',
	'company/',
	'arcade/',
	'crypto/',
	'forum/',
	'help/',
];

const MAX_BODY_CHARS = 60_000;

async function collectEntries(): Promise<(LlmsFullEntry & { slug: string })[]> {
	const out: (LlmsFullEntry & { slug: string })[] = [];
	for (const entry of await getCollection('docs')) {
		const slug = entry.id;
		if (!INCLUDED_CATEGORY_PREFIXES.some((p) => slug.startsWith(p))) continue;
		if (slug.endsWith('index.mdx')) continue;
		const data = entry.data as Record<string, unknown>;
		const raw = (entry as { body?: unknown }).body;
		out.push({
			slug,
			title: typeof data.title === 'string' ? data.title : slug,
			description: typeof data.description === 'string' ? data.description.trim() : '',
			url: `${SITE}/${slug}/`,
			body: typeof raw === 'string' ? truncateBody(raw.trim(), MAX_BODY_CHARS) : '',
		});
	}
	return out.sort((a, b) => a.slug.localeCompare(b.slug));
}

export const GET = async () => {
	const entries = await collectEntries();
	return llmsResponse(
		renderLlmsFull({
			title: 'KBVE — full doc corpus',
			summary:
				'Concatenated body text of every long-form doc on kbve.com. Page metadata + index live at /llms.txt.',
			note: `Generated at build time from the Astro \`docs\` content collection. ${entries.length} entries included; itemdb / npcdb / mapdb / questdb data tables are excluded (see /api/itemdb.json etc. for those).`,
			entries,
		}),
	);
};
