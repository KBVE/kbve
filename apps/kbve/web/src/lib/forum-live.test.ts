// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ForumThread } from '@/data/forum-threads';
import {
	followList,
	hydrateForumCard,
	hydrateForumFeed,
	hydrateForumThread,
	reconcile,
} from './forum-live';
import { cacheSet } from './idb-cache';

const NOW = Date.parse('2026-12-10T12:00:00Z');
const FEED_KEY = 'forum:feed:all:bump';

const thread = (id: string, over: Partial<ForumThread> = {}): ForumThread => ({
	id,
	slug: null,
	title: `Thread ${id}`,
	comment_count: 0,
	created_at: '2026-12-01T00:00:00+00:00',
	last_activity_at: '2026-12-01T00:00:00+00:00',
	space: { slug: 'general', name: 'General' },
	tags: [{ slug: 'docker', name: 'Docker' }],
	...over,
});

const answer = (
	threads: ForumThread[],
	{ next = null as string | null, etag = '"v1"' } = {},
) => new Response(JSON.stringify({ threads, next }), { headers: { etag } });

const fetched = vi.fn<typeof fetch>();
const sentEtag = (call = 0) =>
	(fetched.mock.calls[call][1]!.headers as Record<string, string>)[
		'If-None-Match'
	];

/** Delivers at once to every other channel of its name, as tabs do. */
class Tabs {
	static open: Tabs[] = [];
	private heard: ((e: { data: unknown }) => void)[] = [];
	constructor(readonly name: string) {
		Tabs.open.push(this);
	}
	addEventListener(_: string, f: (e: { data: unknown }) => void) {
		this.heard.push(f);
	}
	close() {
		Tabs.open = Tabs.open.filter((tab) => tab !== this);
	}
	postMessage(data: unknown) {
		for (const tab of Tabs.open)
			if (tab !== this && tab.name === this.name)
				for (const f of tab.heard) f({ data });
	}
}

let visibility: DocumentVisibilityState;
let listeners: AbortController;

beforeEach(() => {
	vi.useFakeTimers({ toFake: ['Date'], now: NOW });
	vi.stubGlobal('fetch', fetched);
	vi.stubGlobal('BroadcastChannel', Tabs);
	fetched.mockReset();
	Tabs.open = [];
	localStorage.clear();
	document.body.innerHTML = '';
	visibility = 'visible';
	vi.spyOn(document, 'visibilityState', 'get').mockImplementation(
		() => visibility,
	);
	// A page's listeners last as long as it does; here, as long as the test.
	listeners = new AbortController();
	for (const target of [document, window]) {
		const add = target.addEventListener.bind(target);
		vi.spyOn(target, 'addEventListener').mockImplementation(
			(type: string, f: EventListenerOrEventListenerObject) =>
				add(type, f, { signal: listeners.signal }),
		);
	}
});

afterEach(() => {
	listeners.abort();
	vi.restoreAllMocks();
	vi.unstubAllGlobals();
	vi.useRealTimers();
});

describe('reconcile', () => {
	const list = () => document.querySelector('ul')!;
	const shown = () => [...list().children].map((li) => li.textContent);
	const node = (key: string) => list().querySelector(`[data-key="${key}"]`);
	const show = (...rows: [string, string][]) =>
		reconcile(
			list(),
			rows,
			([key]) => key,
			([, text], held) => {
				const li = held ?? document.createElement('li');
				li.textContent = text;
				return li;
			},
		);

	beforeEach(() => {
		document.body.innerHTML =
			'<ul><li data-key="a">a</li><li data-key="b">b</li><li data-key="c">c</li></ul>';
	});

	it('inserts at the top, in the middle and at the end', () => {
		show(['x', 'x'], ['a', 'a'], ['y', 'y'], ['b', 'b'], ['c', 'c'], ['z', 'z']);
		expect(shown()).toEqual(['x', 'a', 'y', 'b', 'c', 'z']);
	});

	it('moves a row as the same node, and leaves the rest where they are', () => {
		const held = node('c');
		const moved = vi.spyOn(list(), 'insertBefore');
		show(['c', 'c'], ['a', 'a'], ['b', 'b']);
		expect(shown()).toEqual(['c', 'a', 'b']);
		expect(node('c')).toBe(held);
		expect(moved).toHaveBeenCalledTimes(1);
	});

	it('updates a row in place', () => {
		const held = node('b');
		const moved = vi.spyOn(list(), 'insertBefore');
		show(['a', 'a'], ['b', 'B!'], ['c', 'c']);
		expect(shown()).toEqual(['a', 'B!', 'c']);
		expect(node('b')).toBe(held);
		expect(moved).not.toHaveBeenCalled();
	});

	it('puts a new node in for one that is replaced', () => {
		const old = node('b');
		reconcile(
			list(),
			['a', 'b', 'c'],
			(key) => key,
			(key, held) => {
				if (key !== 'b') return held!;
				const li = document.createElement('li');
				li.textContent = 'B!';
				return li;
			},
		);
		expect(shown()).toEqual(['a', 'B!', 'c']);
		expect(old!.isConnected).toBe(false);
	});

	it('removes what is gone, and a key held twice', () => {
		list().insertAdjacentHTML('beforeend', '<li data-key="a">again</li>');
		show(['a', 'a'], ['c', 'c']);
		expect(shown()).toEqual(['a', 'c']);
		show();
		expect(shown()).toEqual([]);
	});

	it('fills an empty list', () => {
		list().innerHTML = '';
		show(['a', 'a'], ['b', 'b']);
		expect(shown()).toEqual(['a', 'b']);
	});
});

describe('followList', () => {
	const SOURCE = { key: 'k', url: '/feed', freshMs: 1000 };
	const follow = async () => {
		const seen: string[][] = [];
		await followList(SOURCE, ({ rows }) => {
			seen.push(rows.map((t) => t.id));
		});
		return seen;
	};

	it('asks nothing while what is held is fresh', async () => {
		fetched.mockResolvedValue(answer([thread('a')]));
		await follow();
		vi.setSystemTime(NOW + 900);
		expect(await follow()).toEqual([['a']]);
		expect(fetched).toHaveBeenCalledTimes(1);
	});

	it('asks with the ETag it holds, and a 304 confirms the held rows', async () => {
		fetched.mockResolvedValueOnce(answer([thread('a')], { etag: 'W/"v1"' }));
		await follow();
		expect(sentEtag(0)).toBeUndefined();

		vi.setSystemTime(NOW + 5000);
		fetched.mockResolvedValueOnce(new Response(null, { status: 304 }));
		expect(await follow()).toEqual([['a']]);
		expect(sentEtag(1)).toBe('W/"v1"');

		vi.setSystemTime(NOW + 5900);
		expect(await follow()).toEqual([['a']]);
		expect(fetched).toHaveBeenCalledTimes(2);
	});

	it('hands what one tab read to the others, which ask nothing', async () => {
		fetched.mockResolvedValueOnce(answer([thread('a')]));
		const first = await follow();
		visibility = 'hidden';
		const second = await follow();
		visibility = 'visible';
		vi.setSystemTime(NOW + 5000);
		fetched.mockResolvedValueOnce(answer([thread('b')], { etag: '"v2"' }));
		await follow();
		expect(first).toEqual([['a'], ['b']]);
		expect(second).toEqual([['b']]);
		expect(fetched).toHaveBeenCalledTimes(2);
	});

	it.each([
		['the page is shown again', () => document.dispatchEvent(new Event('visibilitychange'))],
		['the network is back', () => window.dispatchEvent(new Event('online'))],
	])('asks again when %s, if what is held is stale', async (_, happen) => {
		fetched.mockResolvedValueOnce(answer([thread('a')]));
		const seen = await follow();
		vi.setSystemTime(NOW + 5000);
		fetched.mockResolvedValueOnce(answer([thread('b')], { etag: '"v2"' }));
		happen();
		await vi.waitFor(() => expect(seen).toEqual([['a'], ['b']]));
	});

	it('does not ask from a hidden tab', async () => {
		visibility = 'hidden';
		expect(await follow()).toEqual([]);
		window.dispatchEvent(new Event('online'));
		expect(fetched).not.toHaveBeenCalled();
	});
});

describe('hydrateForumCard', () => {
	const rowHtml = (t?: ForumThread) =>
		`<li${t ? ` data-key="${t.id}"` : ''}><a><span data-forum-title>${t?.title ?? ''}</span><span data-forum-mark></span><span data-forum-meta></span></a></li>`;
	const list = () => document.querySelector<HTMLElement>('[data-forum-list]')!;
	const rows = () =>
		[...list().children].map((li) => {
			const at = (name: string) =>
				li.querySelector(`[data-forum-${name}]`)!.textContent;
			return [at('title'), at('mark')];
		});

	/** One visit: the baked page opens and its card is hydrated. */
	const visit = async (baked: ForumThread[], ...live: Response[]) => {
		document.body.innerHTML = `<section data-forum-card><ul data-forum-list ${baked.length ? '' : 'hidden'}>${baked.map(rowHtml).join('')}</ul><template>${rowHtml()}</template></section>`;
		const card = document.querySelector('section')!;
		card.dataset.forumCard = JSON.stringify({
			tags: ['docker', 'application'],
			threads: baked,
		});
		for (const r of live) fetched.mockResolvedValueOnce(r);
		await hydrateForumCard(card);
	};

	it('brings the baked list to the live one, with no marks on a first visit', async () => {
		await visit(
			[thread('a'), thread('gone')],
			answer([
				thread('b', { last_activity_at: '2026-12-09T00:00:00+00:00', slug: 'hi' }),
				thread('a', { title: 'Renamed', comment_count: 2 }),
				thread('other', { tags: [{ slug: 'osrs', name: 'OSRS' }] }),
			]),
		);
		expect(rows()).toEqual([
			['Thread b', ''],
			['Renamed', ''],
		]);
		expect(list().querySelector('a')!.getAttribute('href')).toBe('/forum/t/hi');
		expect(list().textContent).toContain('General · 2 replies · Dec 1, 2026');
	});

	it('shows a list that was baked empty, and hides one that empties', async () => {
		await visit([], answer([thread('a')]));
		expect(list().hidden).toBe(false);
		vi.setSystemTime(NOW + 6 * 60_000);
		fetched.mockResolvedValueOnce(answer([], { etag: '"v2"' }));
		window.dispatchEvent(new Event('online'));
		await vi.waitFor(() => expect(list().hidden).toBe(true));
		expect(rows()).toEqual([]);
	});

	it('marks a thread begun since the last visit as fresh', async () => {
		await visit([thread('a')], answer([thread('a')]));
		vi.setSystemTime(NOW + 60 * 60_000);
		await visit(
			[thread('a')],
			answer(
				[
					thread('new', {
						created_at: '2026-12-10T12:30:00+00:00',
						last_activity_at: '2026-12-10T12:30:00+00:00',
					}),
					thread('a'),
				],
				{ etag: '"v2"' },
			),
		);
		expect(rows()).toEqual([
			['Thread new', 'new'],
			['Thread a', ''],
		]);
		expect(list().querySelectorAll('[data-fresh]')).toHaveLength(1);
		expect(list().querySelector('[data-bumped]')).toBeNull();

		vi.setSystemTime(NOW + 61 * 60_000);
		await visit([thread('a')]);
		expect(list().querySelector('[data-fresh]')).toBeNull();
	});

	it('marks a thread begun while a cached copy was on screen', async () => {
		await visit([thread('a')], answer([thread('a')]));
		vi.setSystemTime(NOW + 4 * 60_000);
		await visit([thread('a')]);
		expect(fetched).toHaveBeenCalledTimes(1);

		vi.setSystemTime(NOW + 60 * 60_000);
		const begun = new Date(NOW + 2 * 60_000).toISOString();
		await visit(
			[thread('a')],
			answer(
				[
					thread('new', { created_at: begun, last_activity_at: begun }),
					thread('a'),
				],
				{ etag: '"v2"' },
			),
		);
		expect(rows()).toEqual([
			['Thread new', 'new'],
			['Thread a', ''],
		]);
	});

	it('marks a thread the cached copy of a first visit was without', async () => {
		await cacheSet(FEED_KEY, {
			rows: [thread('a')],
			next: null,
			etag: '"v1"',
			at: NOW - 4 * 60_000,
		});
		await visit([thread('a')]);
		expect(fetched).not.toHaveBeenCalled();

		vi.setSystemTime(NOW + 10 * 60_000);
		const begun = new Date(NOW - 2 * 60_000).toISOString();
		fetched.mockResolvedValueOnce(
			answer(
				[
					thread('new', { created_at: begun, last_activity_at: begun }),
					thread('a'),
				],
				{ etag: '"v2"' },
			),
		);
		window.dispatchEvent(new Event('online'));
		await vi.waitFor(() => expect(rows()[0]).toEqual(['Thread new', 'new']));
	});

	it('marks a thread with replies since the last visit as bumped, by how many', async () => {
		await visit([thread('a')], answer([thread('a', { comment_count: 3 })]));
		vi.setSystemTime(NOW + 60 * 60_000);
		await visit(
			[thread('a')],
			answer([thread('a', { comment_count: 5 })], { etag: '"v2"' }),
		);
		expect(rows()).toEqual([['Thread a', '+2']]);
		expect(list().querySelector('[data-bumped]')).not.toBeNull();

		vi.setSystemTime(NOW + 120 * 60_000);
		await visit(
			[thread('a')],
			answer([thread('a', { comment_count: 4 })], { etag: '"v3"' }),
		);
		expect(rows()).toEqual([['Thread a', '']]);
		expect(list().querySelector('[data-bumped]')).toBeNull();
	});

	it('keeps a baked thread older than the feed page reaches', async () => {
		await visit(
			[thread('old', { last_activity_at: '2026-06-01T00:00:00+00:00' }), thread('gone')],
			answer([thread('a', { last_activity_at: '2026-12-09T00:00:00+00:00' })], {
				next: '2026-11-15T00:00:00+00:00|z',
			}),
		);
		expect(rows()).toEqual([
			['Thread a', ''],
			['Thread old', ''],
		]);
	});

	it('keeps a thread whose tags the service could not read', async () => {
		await visit([thread('a')], answer([thread('a', { tags: [] })]));
		expect(rows()).toEqual([['Thread a', '']]);
	});

	it('keeps the name of a space the service could not read', async () => {
		const id = '00000000-0000-4000-8000-000000000051';
		await visit(
			[thread('a')],
			answer([thread('a', { space: { id, slug: id, name: id } })]),
		);
		expect(list().textContent).toContain('General · 0 replies');
	});

	it('follows a thread to the space it moved to', async () => {
		const id = '00000000-0000-4000-8000-000000000052';
		await visit(
			[thread('a')],
			answer([thread('a', { space: { id, slug: 'help', name: 'Help' } })]),
		);
		expect(list().textContent).toContain('Help · 0 replies');
	});

	it.each<[string, () => Promise<Response>]>([
		['the network is down', () => Promise.reject(new TypeError('down'))],
		['the service errs', async () => new Response('{}', { status: 502 })],
		['the body is not a feed', async () => new Response('{"error":"x"}')],
		['the body is not JSON', async () => new Response('<html>')],
	])('leaves the rendered list alone when %s', async (_, fail) => {
		// A copy from before the page was built must not stand in for it.
		await cacheSet(FEED_KEY, {
			rows: [thread('stale')],
			next: null,
			etag: '"old"',
			at: NOW - 60 * 60_000,
		});
		fetched.mockImplementationOnce(fail);
		await visit([thread('a')]);
		expect(fetched).toHaveBeenCalledTimes(1);
		expect(rows()).toEqual([['Thread a', '']]);
		expect(list().hidden).toBe(false);
	});
});

const settle = () => new Promise((r) => setTimeout(r, 0));
const showAgain = async (at: number) => {
	vi.setSystemTime(at);
	document.dispatchEvent(new Event('visibilitychange'));
	await vi.waitFor(() => expect(fetched).toHaveBeenCalled());
	await settle();
	await settle();
};
const page = (body: string, etag = '"p1"') =>
	new Response(`<!doctype html><body>${body}</body>`, { headers: { etag } });

describe('hydrateForumFeed', () => {
	type Item = { id: string; replies?: number; created?: number; title?: string };
	const item = ({ id, replies = 0, created = NOW - 864e5, title = `Thread ${id}` }: Item) =>
		`<article class="forum-feed__item" data-key="${id}" data-replies="${replies}" data-created="${new Date(created).toISOString()}"><a class="forum-feed__item-title" href="/forum/t/${id}"><span>${title}</span></a></article>`;
	const feed = (items: Item[]) =>
		`<main><div data-forum-feed>${items.length ? items.map(item).join('') : '<p class="forum-feed__empty">No threads here yet.</p>'}</div></main>`;
	const list = () => document.querySelector('[data-forum-feed]')!;
	const node = (id: string) => list().querySelector<HTMLElement>(`[data-key="${id}"]`);
	const shown = () =>
		[...list().children].map((el) =>
			[el.getAttribute('data-key') ?? el.className, el.querySelector('[data-forum-mark]')?.textContent ?? ''].join(':'),
		);
	const dressed: string[] = [];
	let page_: AbortController | null = null;
	const visit = async (items: Item[]) => {
		page_?.abort();
		page_ = new AbortController();
		document.body.innerHTML = feed(items);
		dressed.length = 0;
		await hydrateForumFeed((row) => dressed.push(row.dataset.key!), page_.signal);
	};
	afterEach(() => page_?.abort());

	it('takes the page as served, and asks nothing while it is fresh', async () => {
		await visit([{ id: 'a' }]);
		document.dispatchEvent(new Event('visibilitychange'));
		await settle();
		expect(fetched).not.toHaveBeenCalled();
		expect(shown()).toEqual(['a:']);
	});

	it('brings the list to the served one, keeping each row the service left alone', async () => {
		await visit([{ id: 'a' }, { id: 'b' }, { id: 'c' }]);
		const b = node('b');
		fetched.mockResolvedValueOnce(
			page(feed([{ id: 'x', created: NOW + 10_000 }, { id: 'a', title: 'Renamed' }, { id: 'b' }])),
		);
		await showAgain(NOW + 31_000);
		expect(shown()).toEqual(['x:new', 'a:', 'b:']);
		expect(node('b')).toBe(b);
		expect(node('a')!.textContent).toContain('Renamed');
		expect(dressed).toEqual(['x', 'a']);
		expect(node('x')!.hasAttribute('data-fresh')).toBe(true);
	});

	it('asks with the ETag of its last read, and a 304 changes nothing', async () => {
		await visit([{ id: 'a' }]);
		fetched.mockResolvedValueOnce(page(feed([{ id: 'a' }, { id: 'b' }]), '"p2"'));
		await showAgain(NOW + 31_000);
		expect(sentEtag(0)).toBeUndefined();
		fetched.mockResolvedValueOnce(new Response(null, { status: 304 }));
		await showAgain(NOW + 62_000);
		expect(sentEtag(1)).toBe('"p2"');
		expect(shown()).toEqual(['a:', 'b:']);
	});

	it('marks what arrived since the last visit: new threads and new replies', async () => {
		await visit([{ id: 'a', replies: 1 }]);
		vi.setSystemTime(NOW + 60 * 60_000);
		await visit([{ id: 'n', created: NOW + 30 * 60_000 }, { id: 'a', replies: 3 }]);
		expect(shown()).toEqual(['n:new', 'a:+2']);
		expect(node('a')!.hasAttribute('data-bumped')).toBe(true);
	});

	it('swaps the empty note for the first thread, and back', async () => {
		await visit([]);
		fetched.mockResolvedValueOnce(page(feed([{ id: 'a' }])));
		await showAgain(NOW + 31_000);
		expect(shown()).toEqual(['a:']);
		fetched.mockResolvedValueOnce(page(feed([]), '"p2"'));
		await showAgain(NOW + 62_000);
		expect(shown()).toEqual(['forum-feed__empty:']);
	});

	it('leaves the page alone when the read fails', async () => {
		await visit([{ id: 'a' }]);
		fetched.mockResolvedValueOnce(new Response('', { status: 502 }));
		await showAgain(NOW + 31_000);
		fetched.mockResolvedValueOnce(page('<p>no list here</p>'));
		await showAgain(NOW + 62_000);
		expect(shown()).toEqual(['a:']);
	});
});

describe('hydrateForumThread', () => {
	type Reply = { id: string; at?: number; body?: string };
	const reply = ({ id, at = NOW - 864e5, body = `reply ${id}` }: Reply) =>
		`<article class="forum-comment" data-key="${id}"><a class="forum-comment__author">@who</a><time datetime="${new Date(at).toISOString()}"></time><div class="forum-comment__body">${body}</div></article>`;
	const thread_ = (replies: Reply[]) =>
		`<section><span class="replies__count">${replies.length}</span><div data-forum-replies>${replies.map(reply).join('')}</div><p class="replies__empty">No replies yet.</p></section>`;
	const list = () => document.querySelector<HTMLElement>('[data-forum-replies]')!;
	const keys = () => [...list().children].map((el) => el.getAttribute('data-key'));
	const chip = () => document.querySelector<HTMLButtonElement>('.replies__chip')!;
	let page_: AbortController | null = null;
	const visit = async (replies: Reply[]) => {
		page_?.abort();
		page_ = new AbortController();
		document.body.innerHTML = thread_(replies);
		await hydrateForumThread(() => {}, page_.signal);
	};
	const readingAbove = () =>
		vi.spyOn(list(), 'getBoundingClientRect').mockReturnValue({ bottom: 5000 } as DOMRect);
	afterEach(() => page_?.abort());

	it('puts a new reply in at once for a reader at the end, marked new', async () => {
		await visit([{ id: 'c1' }]);
		fetched.mockResolvedValueOnce(page(thread_([{ id: 'c1' }, { id: 'c2', at: NOW + 5000 }])));
		await showAgain(NOW + 31_000);
		expect(keys()).toEqual(['c1', 'c2']);
		expect(list().querySelector('[data-key="c2"]')!.hasAttribute('data-fresh')).toBe(true);
		expect(document.querySelector('.replies__count')!.textContent).toBe('2');
		expect(chip().hidden).toBe(true);
		expect(chip().previousElementSibling!.className).toBe('replies__empty');
	});

	it('holds new replies behind a chip for a reader further up', async () => {
		await visit([{ id: 'c1' }]);
		readingAbove();
		fetched.mockResolvedValueOnce(
			page(thread_([{ id: 'c1', body: 'edited' }, { id: 'c2' }, { id: 'c3' }])),
		);
		await showAgain(NOW + 31_000);
		expect(keys()).toEqual(['c1']);
		expect(list().textContent).toContain('edited');
		expect(chip().hidden).toBe(false);
		expect(chip().textContent).toBe('2 new replies');

		const scrolled = vi.fn();
		Element.prototype.scrollIntoView = scrolled;
		chip().click();
		expect(keys()).toEqual(['c1', 'c2', 'c3']);
		expect(chip().hidden).toBe(true);
		expect(scrolled.mock.contexts[0]).toBe(list().querySelector('[data-key="c2"]'));
	});

	it('does not take a reply from under its editor', async () => {
		await visit([{ id: 'c1' }]);
		const held = list().querySelector('[data-key="c1"]')!;
		held.append(document.createElement('form'));
		fetched.mockResolvedValueOnce(page(thread_([{ id: 'c1', body: 'edited elsewhere' }])));
		await showAgain(NOW + 31_000);
		expect(list().querySelector('[data-key="c1"]')).toBe(held);
	});

	it('leaves a removed reply in place while one is being written under it', async () => {
		await visit([{ id: 'c1' }, { id: 'c2' }, { id: 'c3' }]);
		const held = list().querySelector('[data-key="c2"]')!;
		held.append(document.createElement('form'));
		fetched.mockResolvedValueOnce(page(thread_([{ id: 'c1' }])));
		await showAgain(NOW + 31_000);
		expect(keys()).toEqual(['c1', 'c2']);
		expect(list().querySelector('[data-key="c2"]')).toBe(held);
	});

	it('asks nothing once the page is left, and takes its chip with it', async () => {
		await visit([{ id: 'c1' }]);
		page_!.abort();
		vi.setSystemTime(NOW + 31_000);
		document.dispatchEvent(new Event('visibilitychange'));
		await settle();
		expect(fetched).not.toHaveBeenCalled();
		expect(document.querySelector('.replies__chip')).toBeNull();
	});

	it('marks replies made since the last visit', async () => {
		await visit([{ id: 'c1' }]);
		vi.setSystemTime(NOW + 60 * 60_000);
		await visit([{ id: 'c1' }, { id: 'c2', at: NOW + 30 * 60_000 }]);
		const fresh = [...list().querySelectorAll('[data-fresh]')].map((el) => el.getAttribute('data-key'));
		expect(fresh).toEqual(['c2']);
		expect(list().querySelector('[data-key="c2"] [data-forum-mark]')!.textContent).toBe('new');
	});
});
