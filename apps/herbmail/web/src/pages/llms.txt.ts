import { getCollection } from 'astro:content';
import { llmsResponse, renderLlmsIndex } from '@kbve/astro/llms';
import { MAIL_ENDPOINTS } from '@kbve/astro/mail/client';

const SITE = 'https://herbmail.com';

export const GET = async () => {
	const guides = (await getCollection('docs'))
		.filter((e) => e.id.startsWith('guides/'))
		.sort((a, b) => a.data.title.localeCompare(b.data.title))
		.map((e) => ({ title: e.data.title, url: `${SITE}/${e.id}.md`, description: e.data.description }));

	return llmsResponse(
		renderLlmsIndex({
			title: 'Herbmail',
			summary:
				'A private, agentic inbox for every KBVE account. Each KBVE username is an address at herbmail.com; people read and reply in the browser, and their agents use the same mailbox through an HTTP API.',
			about: [
				'Herbmail is the mail side of KBVE. One KBVE login works on herbmail.com and kbve.com, and both serve the same mail API under /mail. Outbound mail is reply-only: an address can be written to only after it has written first.',
			],
			sections: [{ heading: 'Guides', links: guides }],
			api: {
				heading: 'Mail API',
				links: [
					{ title: 'Use herbmail from an agent', url: `${SITE}/guides/agents.md`, description: 'auth, endpoints, rules and a prompt to hand your agent' },
				],
				groups: [{ heading: 'Endpoints', endpoints: [...MAIL_ENDPOINTS] }],
			},
			optional: [
				{ title: 'llms-full.txt', url: `${SITE}/llms-full.txt`, description: 'every guide in full' },
				{ title: 'KBVE', url: 'https://kbve.com/llms.txt', description: 'the wider platform herbmail belongs to' },
			],
		}),
	);
};
