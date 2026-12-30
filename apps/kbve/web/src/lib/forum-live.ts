import {
	relatedThreads,
	threadHref,
	threadMeta,
	type ForumThread,
} from '@/data/forum-threads';
import { cacheGet, cacheSet } from './idb-cache';

interface Held {
	etag: string | null;
	at: number;
}

export interface ListRecord extends Held {
	rows: ForumThread[];
	/** The feed's cursor, `<last activity>|<id>`; null when `rows` is all of it. */
	next: string | null;
}

export interface ListSource {
	key: string;
	url: string;
	/** Until this old nothing is asked. */
	freshMs: number;
}

const KEEP_MS = 30 * 24 * 60 * 60_000;

/** Brings `list`'s `data-key` children to `rows`, keeping the nodes it can. */
export function reconcile<T>(
	list: Element,
	rows: readonly T[],
	keyOf: (row: T) => string,
	render: (row: T, held: HTMLElement | null) => HTMLElement,
) {
	const wanted = new Map(rows.map((row) => [keyOf(row), row]));
	const held = new Map<string, HTMLElement>();
	for (const el of list.querySelectorAll<HTMLElement>(':scope > [data-key]')) {
		const key = el.dataset.key!;
		if (wanted.has(key) && !held.has(key)) held.set(key, el);
		else el.remove();
	}
	let at = list.firstElementChild;
	for (const [key, row] of wanted) {
		const was = held.get(key) ?? null;
		const el = render(row, was);
		el.dataset.key = key;
		if (was && was !== el) {
			if (was === at) at = at.nextElementSibling;
			was.remove();
		}
		if (el === at) at = at.nextElementSibling;
		else list.insertBefore(el, at);
	}
}

async function askFeed(
	url: string,
	held: ListRecord | null,
): Promise<ListRecord | null> {
	const res = await fetch(url, {
		headers: {
			accept: 'application/json',
			...(held?.etag ? { 'If-None-Match': held.etag } : {}),
		},
		signal: AbortSignal.timeout(10_000),
	});
	if (res.status === 304 && held) return { ...held, at: Date.now() };
	if (!res.ok) return null;
	const body = (await res.json()) as {
		threads?: ForumThread[];
		next?: string | null;
	};
	if (!Array.isArray(body.threads)) return null;
	return {
		rows: body.threads,
		next: body.next ?? null,
		etag: res.headers.get('etag'),
		at: Date.now(),
	};
}

/**
 * Hands `use` the list now, and again whenever the page is returned to or
 * another tab reads it. A failed read hands over nothing.
 */
export function followList(
	source: ListSource,
	use: (record: ListRecord) => void | Promise<void>,
	signal?: AbortSignal,
): Promise<void> {
	return follow(source, askFeed, use, signal);
}

async function follow<R extends Held>(
	{ key, url, freshMs }: ListSource,
	ask: (url: string, held: R | null) => Promise<R | null>,
	use: (record: R) => void | Promise<void>,
	signal?: AbortSignal,
): Promise<void> {
	const channel =
		typeof BroadcastChannel === 'undefined'
			? null
			: new BroadcastChannel(`kbve:${key}`);
	channel?.addEventListener('message', (e: MessageEvent<R>) => {
		if (!signal?.aborted) void use(e.data);
	});
	signal?.addEventListener('abort', () => channel?.close(), { once: true });

	let asking = false;
	const refresh = async () => {
		// A hidden tab takes what the visible one relays.
		if (asking || signal?.aborted || document.visibilityState === 'hidden')
			return;
		asking = true;
		try {
			const held = await cacheGet<R>(key, KEEP_MS);
			const age = held ? Date.now() - held.at : Infinity;
			if (held && age >= 0 && age < freshMs) {
				await use(held);
				return;
			}
			const read = await ask(url, held).catch(() => null);
			if (!read || signal?.aborted) return;
			await use(read);
			await cacheSet(key, read);
			channel?.postMessage(read);
		} finally {
			asking = false;
		}
	};
	document.addEventListener('visibilitychange', () => void refresh(), {
		signal,
	});
	window.addEventListener('online', () => void refresh(), { signal });
	await refresh();
}

/** The page of the feed every card reads, so one request serves them all. */
const CARD_FEED: ListSource = {
	key: 'forum:feed:all:bump',
	url: '/api/v1/forum/feed?sort=bump',
	freshMs: 5 * 60_000,
};

/** A baked thread is gone only if the feed's page reaches back past it. */
function withBaked(
	baked: readonly ForumThread[],
	{ rows, next }: ListRecord,
): ForumThread[] {
	const reach = next ? Date.parse(next.split('|')[0]) : -Infinity;
	const was = new Map(baked.map((t) => [t.id, t]));
	const live = rows.map((t) => {
		const known = was.get(t.id);
		if (!known) return t;
		// What the service could not read: tags come empty, a space as its id.
		return {
			...t,
			tags: t.tags.length ? t.tags : known.tags,
			space: t.space.slug === t.space.id ? known.space : t.space,
		};
	});
	for (const t of live) was.delete(t.id);
	const older = [...was.values()].filter(
		(t) => !(Date.parse(t.last_activity_at) >= reach),
	);
	return [...live, ...older];
}

/** What the reader saw of a card: how old a list, and each thread's reply count. */
interface Seen {
	at: number;
	counts: Record<string, number>;
}

const setText = (el: Element, text: string) => {
	if (el.textContent !== text) el.textContent = text;
};

/** Keeps a baked "Discuss on the forum" card at the live list. */
export async function hydrateForumCard(card: HTMLElement): Promise<void> {
	const list = card.querySelector<HTMLElement>('[data-forum-list]')!;
	const blank = card.querySelector('template')!;
	const { tags, threads: baked } = JSON.parse(card.dataset.forumCard!) as {
		tags: string[];
		threads: ForumThread[];
	};
	const seenKey = `forum:card:${tags[0] ?? ''}`;
	const saved = cacheGet<Seen>(seenKey, KEEP_MS);
	let seen: Seen | null = null;

	await followList(CARD_FEED, async (record) => {
		const last = await saved;
		const { at, counts } = (seen ??= last ?? { at: record.at, counts: {} });
		const threads = relatedThreads(withBaked(baked, record), tags);
		reconcile(
			list,
			threads,
			(t) => t.id,
			(t, held) => {
				const row =
					held ??
					(blank.content.firstElementChild!.cloneNode(true) as HTMLElement);
				row.querySelector('a')!.setAttribute('href', threadHref(t));
				setText(row.querySelector('[data-forum-title]')!, t.title);
				setText(row.querySelector('[data-forum-meta]')!, threadMeta(t));
				const fresh = Date.parse(t.created_at) > at;
				const more = t.comment_count - (counts[t.id] ??= t.comment_count);
				const bumped = !fresh && more > 0;
				row.toggleAttribute('data-fresh', fresh);
				row.toggleAttribute('data-bumped', bumped);
				setText(
					row.querySelector('[data-forum-mark]')!,
					fresh ? 'new' : bumped ? `+${more}` : '',
				);
				return row;
			},
		);
		list.hidden = threads.length === 0;
		if (document.visibilityState === 'hidden') return;
		await cacheSet<Seen>(seenKey, {
			at: record.at,
			counts: Object.fromEntries(threads.map((t) => [t.id, t.comment_count])),
		});
	});
}

/** A forum page's list as the service last sent it, row by row. */
export interface PageRecord extends Held {
	rows: { key: string; html: string }[];
	/** What follows the rows: a note that there are none, a "newer replies" link. */
	tail: string[];
	/** The reply count a thread page shows. */
	count: string | null;
}

/** The markup a node was made from, so a row the service did not change keeps its node. */
const madeFrom = new WeakMap<Element, string>();

function readPage(
	root: ParentNode,
	selector: string,
): Omit<PageRecord, keyof Held> | null {
	const list = root.querySelector(selector);
	if (!list) return null;
	const rows: PageRecord['rows'] = [];
	const tail: string[] = [];
	for (const el of list.children) {
		const html = madeFrom.get(el) ?? el.outerHTML;
		const key = el.getAttribute('data-key');
		if (key) rows.push({ key, html });
		else tail.push(html);
	}
	const count = root.querySelector('.replies__count')?.textContent?.trim();
	return { rows, tail, count: count ?? null };
}

/** The page as served, read before any script has touched it. */
function takePage(selector: string): Omit<PageRecord, keyof Held> | null {
	const list = document.querySelector(selector);
	if (!list) return null;
	for (const el of list.children)
		if (!madeFrom.has(el)) madeFrom.set(el, el.outerHTML);
	return readPage(document, selector);
}

const askPage =
	(selector: string) =>
	async (url: string, held: PageRecord | null): Promise<PageRecord | null> => {
		const res = await fetch(url, {
			headers: {
				accept: 'text/html',
				...(held?.etag ? { 'If-None-Match': held.etag } : {}),
			},
			cache: 'no-cache',
			signal: AbortSignal.timeout(10_000),
		});
		if (res.status === 304 && held) return { ...held, at: Date.now() };
		if (!res.ok) return null;
		const doc = new DOMParser().parseFromString(await res.text(), 'text/html');
		const page = readPage(doc, selector);
		return page && { ...page, etag: res.headers.get('etag'), at: Date.now() };
	};

function build(html: string): HTMLElement | null {
	const t = document.createElement('template');
	t.innerHTML = html;
	const el = t.content.firstElementChild as HTMLElement | null;
	if (el) madeFrom.set(el, html);
	return el;
}

/** Readies a row the service sent: its times, faces and menus. */
export type Dress = (row: HTMLElement) => void;

function keyed(list: HTMLElement): Map<string, HTMLElement> {
	const rows = list.querySelectorAll<HTMLElement>(':scope > [data-key]');
	return new Map([...rows].map((row) => [row.dataset.key!, row]));
}

function showRows(
	list: HTMLElement,
	rows: PageRecord['rows'],
	tail: string[],
	dress: Dress,
	keep: (row: HTMLElement) => boolean = () => false,
) {
	const shown = keyed(list);
	const made = rows
		.map((row) => ({ ...row, el: null as HTMLElement | null }))
		.filter((row) => {
			const held = shown.get(row.key);
			if (held && (madeFrom.get(held) === row.html || keep(held))) return true;
			row.el = build(row.html);
			return row.el !== null;
		});
	reconcile(
		list,
		made,
		(row) => row.key,
		(row, held) => {
			if (!row.el || row.el === held) return held!;
			dress(row.el);
			return row.el;
		},
	);
	const now = [...list.children].filter((el) => !el.hasAttribute('data-key'));
	if (now.map((el) => madeFrom.get(el) ?? el.outerHTML).join('') === tail.join(''))
		return;
	for (const el of now) el.remove();
	for (const html of tail) {
		const el = build(html);
		if (el) list.append(el);
	}
}

function markRow(
	row: HTMLElement,
	fresh: boolean,
	more: number,
	place: (mark: HTMLElement) => void,
) {
	const bumped = !fresh && more > 0;
	row.toggleAttribute('data-fresh', fresh);
	row.toggleAttribute('data-bumped', bumped);
	const text = fresh ? 'new' : bumped ? `+${more}` : '';
	let mark = row.querySelector<HTMLElement>('[data-forum-mark]');
	if (!mark && text) {
		mark = document.createElement('span');
		mark.className = 'fo-mark';
		mark.dataset.forumMark = '';
		place(mark);
	}
	if (mark) setText(mark, text);
}

/** A page's list, taken as it was served and followed from then on. */
async function followPage(
	selector: string,
	use: (list: HTMLElement, record: PageRecord, seen: Seen) => void,
	signal?: AbortSignal,
): Promise<void> {
	const baked = takePage(selector);
	const list = document.querySelector<HTMLElement>(selector);
	if (!baked || !list) return;
	const path = location.pathname + location.search;
	const source: ListSource = {
		key: `forum:page:${path}`,
		url: path,
		freshMs: 30_000,
	};
	await cacheSet<PageRecord>(source.key, { ...baked, etag: null, at: Date.now() });
	const seenKey = `forum:seen:${path}`;
	const saved = cacheGet<Seen>(seenKey, KEEP_MS);
	let seen: Seen | null = null;
	await follow(
		source,
		askPage(selector),
		async (record) => {
			const last = await saved;
			seen ??= last ?? { at: record.at, counts: {} };
			use(list, record, seen);
			if (document.visibilityState === 'hidden') return;
			const counts: Record<string, number> = { ...seen.counts };
			for (const row of list.querySelectorAll<HTMLElement>(':scope > [data-key]'))
				if (row.dataset.replies) counts[row.dataset.key!] = Number(row.dataset.replies);
			await cacheSet<Seen>(seenKey, { at: record.at, counts });
		},
		signal,
	);
}

const FEED_LIST = '[data-forum-feed]';

/** Keeps the first page of a forum feed at the live one. */
export async function hydrateForumFeed(
	dress: Dress,
	signal?: AbortSignal,
): Promise<void> {
	// A later page is read as it was asked for.
	if (new URLSearchParams(location.search).has('cursor')) return;
	await followPage(
		FEED_LIST,
		(list, record, { at, counts }) => {
			showRows(list, record.rows, record.tail, dress);
			for (const row of list.querySelectorAll<HTMLElement>(':scope > [data-key]')) {
				const replies = Number(row.dataset.replies) || 0;
				const fresh = Date.parse(row.dataset.created ?? '') > at;
				const more = replies - (counts[row.dataset.key!] ??= replies);
				markRow(row, fresh, more, (mark) =>
					row.querySelector('.forum-feed__item-title')?.append(mark),
				);
			}
		},
		signal,
	);
}

const REPLIES_LIST = '[data-forum-replies]';

/** How near the end of the replies a reader is taken to be reading it. */
const AT_END_PX = 160;

/**
 * Keeps a thread's replies at the live ones. New replies go in at once only
 * for a reader at the end; one further up gets a chip that puts them in.
 */
export async function hydrateForumThread(
	dress: Dress,
	signal?: AbortSignal,
): Promise<void> {
	const chip = document.createElement('button');
	chip.type = 'button';
	chip.className = 'replies__chip';
	chip.hidden = true;
	let latest: { list: HTMLElement; record: PageRecord; seen: Seen } | null = null;

	// A reply being written or edited is not taken from under its writer.
	const busy = (row: HTMLElement) => row.querySelector('form') !== null;

	const show = (all: boolean) => {
		if (!latest) return;
		const { list, record, seen } = latest;
		const present = keyed(list);
		const coming = record.rows.filter((row) => !present.has(row.key));
		const reading = list.getBoundingClientRect().bottom > innerHeight + AT_END_PX;
		const wait = !all && coming.length > 0 && reading && present.size > 0;
		const rows = wait
			? record.rows.filter((row) => present.has(row.key))
			: [...record.rows];
		// One removed under its writer stays until they are done with it.
		let after = 0;
		for (const [key, el] of present) {
			const at = rows.findIndex((row) => row.key === key);
			if (at >= 0) after = at + 1;
			else if (busy(el))
				rows.splice(after++, 0, { key, html: madeFrom.get(el) ?? el.outerHTML });
		}
		showRows(list, rows, record.tail, dress, busy);
		const count = document.querySelector('.replies__count');
		if (count && record.count !== null) setText(count, record.count);
		chip.hidden = !wait;
		setText(
			chip,
			`${coming.length} new ${coming.length === 1 ? 'reply' : 'replies'}`,
		);
		for (const row of list.querySelectorAll<HTMLElement>(':scope > [data-key]')) {
			const made = Date.parse(row.querySelector('time')?.dateTime ?? '');
			markRow(row, made > seen.at, 0, (mark) =>
				row.querySelector('.forum-comment__author')?.after(mark),
			);
		}
		if (all && coming.length)
			keyed(list).get(coming[0].key)?.scrollIntoView({ block: 'start' });
	};
	chip.addEventListener('click', () => show(true), { signal });
	signal?.addEventListener('abort', () => chip.remove(), { once: true });

	await followPage(
		REPLIES_LIST,
		(list, record, seen) => {
			// After the "no replies yet" note, which follows the list in CSS.
			const note = list.nextElementSibling;
			if (!chip.isConnected)
				(note?.matches('.replies__empty') ? note : list).after(chip);
			latest = { list, record, seen };
			show(false);
		},
		signal,
	);
}
