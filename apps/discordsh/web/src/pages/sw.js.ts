import type { APIRoute } from 'astro';
import { VERSION } from '../lib/version';

// Pages are network-first: online they are always fresh, and a public page that
// loaded is kept so it opens offline. Every cache is named by the release and
// dropped on the next one, so a kept page never points at build files a newer
// release removed.
const source = `const VERSION = ${JSON.stringify(VERSION)};
const STATIC = 'dsh-static-' + VERSION;
const SHELL = 'dsh-shell-' + VERSION;
const PAGES = 'dsh-pages-' + VERSION;
const ASSETS = 'dsh-assets-' + VERSION;
const CURRENT = [STATIC, SHELL, PAGES, ASSETS];
const OFFLINE = '/offline/';
const SHELL_FILES = [OFFLINE, '/images/mascot-face.webp', '/favicon.svg'];
const MAX_PAGES = 40;
const MAX_ASSETS = 60;
const PRIVATE = ['/api/', '/auth/', '/dashboard/', '/profile/', '/settings/', '/staff/', '/cdn-cgi/'];

self.addEventListener('install', (event) => {
	event.waitUntil(
		caches.open(SHELL).then((c) => c.addAll(SHELL_FILES)).then(() => self.skipWaiting()),
	);
});

self.addEventListener('activate', (event) => {
	event.waitUntil(
		(async () => {
			if (self.registration.navigationPreload) {
				await self.registration.navigationPreload.enable();
			}
			for (const key of await caches.keys()) {
				if (key.startsWith('dsh-') && !CURRENT.includes(key)) await caches.delete(key);
			}
			await self.clients.claim();
		})(),
	);
});

async function trim(cacheName, max) {
	const cache = await caches.open(cacheName);
	const keys = await cache.keys();
	for (let i = 0; i < keys.length - max; i++) await cache.delete(keys[i]);
}

function keepable(res) {
	return (
		res.ok &&
		res.type === 'basic' &&
		!res.redirected &&
		(res.headers.get('content-type') || '').includes('text/html')
	);
}

async function page(event) {
	const req = event.request;
	const path = new URL(req.url).pathname;
	const store = !PRIVATE.some((p) => path.startsWith(p)) && path !== OFFLINE;
	try {
		const res = (await event.preloadResponse) || (await fetch(req));
		if (store && keepable(res)) {
			const copy = res.clone();
			event.waitUntil(
				caches.open(PAGES).then((c) => c.put(req, copy)).then(() => trim(PAGES, MAX_PAGES)),
			);
		}
		return res;
	} catch {
		const kept = store ? await caches.match(req, { cacheName: PAGES }) : undefined;
		return kept || (await caches.match(OFFLINE, { cacheName: SHELL })) || Response.error();
	}
}

async function build(req) {
	const cache = await caches.open(STATIC);
	const hit = await cache.match(req);
	if (hit) return hit;
	const res = await fetch(req);
	if (res.ok) cache.put(req, res.clone());
	return res;
}

async function asset(event) {
	const req = event.request;
	const cache = await caches.open(ASSETS);
	const hit = await cache.match(req);
	const fresh = fetch(req)
		.then((res) => {
			if (res.ok && res.type === 'basic') {
				return cache.put(req, res.clone()).then(() => trim(ASSETS, MAX_ASSETS)).then(() => res);
			}
			return res;
		})
		.catch(() => undefined);
	if (hit) {
		event.waitUntil(fresh);
		return hit;
	}
	return (await fresh) || Response.error();
}

self.addEventListener('fetch', (event) => {
	const req = event.request;
	if (req.method !== 'GET') return;
	const url = new URL(req.url);
	if (url.origin !== self.location.origin) return;

	if (req.mode === 'navigate') {
		event.respondWith(page(event));
	} else if (url.pathname.startsWith('/_astro/')) {
		event.respondWith(build(req));
	} else if (req.destination === 'image' && !PRIVATE.some((p) => url.pathname.startsWith(p))) {
		event.respondWith(asset(event));
	}
});
`;

export const GET: APIRoute = () =>
	new Response(source, {
		headers: { 'Content-Type': 'text/javascript; charset=utf-8' },
	});
