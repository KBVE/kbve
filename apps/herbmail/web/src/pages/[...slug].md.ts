import type { GetStaticPaths } from 'astro';
import { getCollection, type CollectionEntry } from 'astro:content';
import { markdownResponse, renderMarkdownPage } from '@kbve/astro/llms';
import { MAIL_ENDPOINTS } from '@kbve/astro/mail/client';
import { AGENT_PROMPT } from '../lib/agentPrompt';

// MDX components have no Markdown form; these stand in for the ones the guides use.
const COMPONENTS: Record<string, string> = {
	'<AgentPrompt />': '```text\n' + AGENT_PROMPT + '\n```',
	'<MailEndpoints />': [
		'| Method | Path | What it does |',
		'| --- | --- | --- |',
		...MAIL_ENDPOINTS.map((e) => `| \`${e.method}\` | \`${e.path}\` | ${e.summary.replace(/\|/g, '\\|')} |`),
	].join('\n'),
};

function plain(body: string): string {
	let out = body.replace(/^import .*$\n?/gm, '');
	for (const [tag, text] of Object.entries(COMPONENTS)) out = out.split(tag).join(text);
	return out;
}

export const getStaticPaths = (async () =>
	(await getCollection('docs'))
		.filter((e) => e.id.startsWith('guides/'))
		.map((entry) => ({ params: { slug: entry.id }, props: { entry } }))) satisfies GetStaticPaths;

export const GET = ({ props }: { props: { entry: CollectionEntry<'docs'> } }) =>
	markdownResponse(
		renderMarkdownPage({
			title: props.entry.data.title,
			description: props.entry.data.description,
			url: `https://herbmail.com/${props.entry.id}/`,
			body: plain(props.entry.body ?? ''),
		}),
	);
