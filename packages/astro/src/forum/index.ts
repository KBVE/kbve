const HOST = 'https://kbve.com';

export const threadUrl = (id: string) => `${HOST}/forum/t/${id}`;

export const threadApi = (id: string) => `${HOST}/api/v1/forum/t/${id}`;

const LINK = /!?\[([^[\]]*)\](?:\([^()]*(?:\([^()]*\)[^()]*)*\)|\[[^[\]]*\])/g;

const UNSEEN = /[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b\u200e\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g;

export function plain(text: string): string {
	text = text.replace(/\s+/g, ' ').replace(UNSEEN, '').replace(/\\/g, '');
	for (let was = ''; was !== text; ) {
		was = text;
		text = text
			.replace(LINK, '$1')
			.replace(/<\/?[a-z][^<>]*>/gi, '')
			.replace(/(?:[a-z][a-z0-9+.-]{0,20})?:\/\/\S*/gi, '');
	}
	return text
		.replace(/!(?=\[)/g, '! ')
		.replace(/\](?=[:([])/g, '] ')
		.replace(/</g, '&lt;')
		.replace(/#(?=\d)/g, 'No. ')
		.replace(/#(?=\w)/g, '');
}

const MAX_OPENING = 2000;

export function shorten(line: string): string {
	let bytes = 0;
	let cut = 0;
	for (const c of line) {
		bytes += new TextEncoder().encode(c).length;
		if (bytes > MAX_OPENING) {
			const space = line.lastIndexOf(' ', cut);
			return `${line.slice(0, space > 0 ? space : cut)} …`;
		}
		cut += c.length;
	}
	return line;
}

export function opening(body: string): string {
	const block = body
		.split(/\n\s*\n/)
		.map((b) => b.trim())
		.find((b) => b && !/^(import\b|export\b|[<#:>!|{}-])/.test(b));
	return shorten(plain(block ?? ''));
}

export const MAX_LISTED = 100;

export interface ThreadPost {
	poster: string;
	id: string;
	space: string;
	also_in: string[];
	title: string;
	body: string;
	tags: string[];
}

export interface ThreadSource extends Omit<ThreadPost, 'body' | 'also_in'> {
	also_in?: string[];
	description: string;
	markdown?: string;
	summary?: string;
	url: string;
	linkText: string;
	label?: string;
}

export function threadPost({ description, markdown = '', summary, url, linkText, label, also_in = [], ...rest }: ThreadSource): ThreadPost {
	const words = summary ? [shorten(plain(summary))] : [`**${shorten(plain(description))}**`, opening(markdown)];
	const body = [label && `*${plain(label)}*`, ...words, `[${plain(linkText)}](${url})`];
	return { ...rest, also_in, body: body.filter(Boolean).join('\n\n') };
}
