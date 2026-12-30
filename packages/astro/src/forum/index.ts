// A site lists its articles' threads and the forum makes the missing ones
// (services/forum/src/publish.rs). An article has its thread's id from the start.

const HOST = 'https://kbve.com';

export const threadUrl = (id: string) => `${HOST}/forum/t/${id}`;

/** Answers 404 while the thread is not there to read. */
export const threadApi = (id: string) => `${HOST}/api/v1/forum/t/${id}`;

const LINK = /!?\[([^[\]]*)\](?:\([^()]*(?:\([^()]*\)[^()]*)*\)|\[[^[\]]*\])/g;

// Reversing and invisible characters; the joiners emoji and some scripts need stay.
const UNSEEN = /[\u0000-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b\u200e\u200f\u2028-\u202e\u2060-\u206f\ufeff]/g;

// The forum takes a story's words only: a # before a word would become a tag, and
// it refuses a thread with HTML or any link but the article's own.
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

/** At most MAX_OPENING bytes, ended at a space where there is one. */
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

/** An article's first paragraph of prose, as one line. */
export function opening(body: string): string {
	const block = body
		.split(/\n\s*\n/)
		.map((b) => b.trim())
		.find((b) => b && !/^(import\b|export\b|[<#:>!|{}-])/.test(b));
	return shorten(plain(block ?? ''));
}

/** How many of its newest articles a site lists; the forum refuses a long list. */
export const MAX_LISTED = 100;

/** One entry of a site's list. */
export interface ThreadPost {
	/** The KBVE username it is posted as. */
	poster: string;
	/** 32 lowercase hex digits, the same for the article's whole life. */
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
	/** The article's Markdown; its first paragraph is quoted when there is no summary. */
	markdown?: string;
	/** What the article says, standing alone; stands in for the description and first paragraph. */
	summary?: string;
	url: string;
	linkText: string;
	/** Shown above the rest, in italics. */
	label?: string;
}

export function threadPost({ description, markdown = '', summary, url, linkText, label, also_in = [], ...rest }: ThreadSource): ThreadPost {
	const words = summary ? [shorten(plain(summary))] : [`**${shorten(plain(description))}**`, opening(markdown)];
	const body = [label && `*${plain(label)}*`, ...words, `[${plain(linkText)}](${url})`];
	return { ...rest, also_in, body: body.filter(Boolean).join('\n\n') };
}
