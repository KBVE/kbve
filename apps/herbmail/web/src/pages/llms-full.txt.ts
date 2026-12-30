import { getCollection } from 'astro:content';
import { llmsResponse, renderLlmsFull } from '@kbve/astro/llms';

const SITE = 'https://herbmail.com';

export const GET = async () => {
	const entries = (await getCollection('docs'))
		.filter((e) => e.id.startsWith('guides/'))
		.sort((a, b) => a.id.localeCompare(b.id))
		.map((e) => ({
			title: e.data.title,
			description: e.data.description,
			url: `${SITE}/${e.id}/`,
			body: e.body?.trim() ?? '',
		}));

	return llmsResponse(
		renderLlmsFull({
			title: 'Herbmail — every guide in full',
			summary: 'The full text of each herbmail guide. The index lives at /llms.txt.',
			entries,
		}),
	);
};
