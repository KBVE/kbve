import { GAMES } from './games.ts';

/** They hold a session or lead to one: no worker of ours starts on them by itself. */
export const PRIVATE = ['/login/', '/account/', '/auth/'];

/** The only pages the browser may keep; a new page is not kept until it is listed. */
export const KEPT = [
	'/',
	'/arcade/',
	'/blog/',
	'/horoscope/',
	...GAMES.map((game) => game.href),
];

/**
 * Pages are network-first and kept once read, build files cache-first. Every cache carries the
 * release and is dropped on the next, so a kept page never points at files a newer build removed.
 */
export const serviceWorker = (
	version: string,
): string => `const VERSION = ${JSON.stringify(version)};
const SHELL = 'sd-shell-' + VERSION;
const PAGES = 'sd-pages-' + VERSION;
const BUILD = 'sd-build-' + VERSION;
const IMAGES = 'sd-images-' + VERSION;
const CURRENT = [SHELL, PAGES, BUILD, IMAGES];
const OFFLINE = '/offline/';
const KEPT = ${JSON.stringify(KEPT)};
const MAX_IMAGES = 60;

// The offline page needs its own files too: the 18+ question is a script.
async function install() {
	const res = await fetch(OFFLINE, { cache: 'reload' });
	if (!res.ok) throw new Error('no offline page');
	const html = await res.clone().text();
	const files = new Set([...html.matchAll(/(?:src|href)="(\\/_astro\\/[^"]+)"/g)].map((m) => m[1]));
	await (await caches.open(BUILD)).addAll([...files]);
	const shell = await caches.open(SHELL);
	await shell.put(OFFLINE, res);
	await shell.add('/favicon.svg');
	await self.skipWaiting();
}

self.addEventListener('install', (event) => event.waitUntil(install()));

self.addEventListener('activate', (event) => {
	event.waitUntil(
		(async () => {
			if (self.registration.navigationPreload) await self.registration.navigationPreload.enable();
			for (const key of await caches.keys()) {
				if (key.startsWith('sd-') && !CURRENT.includes(key)) await caches.delete(key);
			}
			await self.clients.claim();
		})(),
	);
});

async function trim(name, max) {
	const cache = await caches.open(name);
	const keys = await cache.keys();
	for (let i = 0; i < keys.length - max; i++) await cache.delete(keys[i]);
}

// Decoded as the server does; the listed path also names the copy.
const listed = (pathname) => {
	try {
		const path = decodeURIComponent(pathname);
		return KEPT.find((kept) => kept === path);
	} catch {
		return undefined;
	}
};

const isPage = (res) =>
	res.ok && res.type === 'basic' && !res.redirected && (res.headers.get('content-type') || '').includes('text/html');

async function page(event) {
	const req = event.request;
	const { pathname, search } = new URL(req.url);
	const path = search ? undefined : listed(pathname);
	try {
		const res = (await event.preloadResponse) || (await fetch(req));
		if (path && isPage(res)) event.waitUntil(store(PAGES, path, res.clone()));
		return res;
	} catch {
		return (path && (await look(PAGES, path))) || (await look(SHELL, OFFLINE)) || Response.error();
	}
}

// A store that is full or shut costs the copy, never the answer.
const look = (name, req) => caches.open(name).then((c) => c.match(req)).catch(() => undefined);
const store = (name, key, res) => caches.open(name).then((c) => c.put(key, res)).catch(() => {});

async function build(event) {
	const req = event.request;
	const hit = await look(BUILD, req);
	if (hit) return hit;
	const res = await fetch(req);
	if (res.ok) event.waitUntil(store(BUILD, req, res.clone()));
	return res;
}

async function image(event) {
	const req = event.request;
	const fresh = fetch(req).then((res) => {
		if (res.ok && res.type === 'basic') event.waitUntil(store(IMAGES, req, res.clone()).then(() => trim(IMAGES, MAX_IMAGES)).catch(() => {}));
		return res;
	});
	event.waitUntil(fresh.catch(() => {}));
	return (await look(IMAGES, req)) || fresh;
}

self.addEventListener('fetch', (event) => {
	const req = event.request;
	if (req.method !== 'GET') return;
	const url = new URL(req.url);
	if (url.origin !== self.location.origin) return;
	if (req.mode === 'navigate') event.respondWith(page(event));
	else if (url.search) return;
	else if (url.pathname.startsWith('/_astro/')) event.respondWith(build(event));
	else if (req.destination === 'image') event.respondWith(image(event));
});
`;
