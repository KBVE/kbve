import type { APIRoute } from 'astro';
import { version } from '../lib/version';

// Pages are network-first and kept once read, so a story opens offline; build
// files are cache-first. Every cache carries the release and is dropped on the
// next, so a kept page never points at bundles a newer build removed.
const source = `const VERSION = ${JSON.stringify(version)};
const SHELL = 'cv-shell-' + VERSION;
const PAGES = 'cv-pages-' + VERSION;
const BUILD = 'cv-build-' + VERSION;
const IMAGES = 'cv-images-' + VERSION;
const CURRENT = [SHELL, PAGES, BUILD, IMAGES];
const OFFLINE = '/offline/';
const SHELL_FILES = [OFFLINE, '/favicon.svg'];
const MAX_PAGES = 40;
const MAX_IMAGES = 60;

self.addEventListener('install', (event) => {
	event.waitUntil(caches.open(SHELL).then((c) => c.addAll(SHELL_FILES)).then(() => self.skipWaiting()));
});

self.addEventListener('activate', (event) => {
	event.waitUntil(
		(async () => {
			if (self.registration.navigationPreload) await self.registration.navigationPreload.enable();
			for (const key of await caches.keys()) {
				if (key.startsWith('cv-') && !CURRENT.includes(key)) await caches.delete(key);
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

const isPage = (res) =>
	res.ok && res.type === 'basic' && !res.redirected && (res.headers.get('content-type') || '').includes('text/html');

async function page(event) {
	const req = event.request;
	const keep = new URL(req.url).pathname !== OFFLINE;
	try {
		const res = (await event.preloadResponse) || (await fetch(req));
		if (keep && isPage(res)) {
			const copy = res.clone();
			event.waitUntil(caches.open(PAGES).then((c) => c.put(req, copy)).then(() => trim(PAGES, MAX_PAGES)));
		}
		return res;
	} catch {
		return (await caches.match(req, { cacheName: PAGES })) || (await caches.match(OFFLINE, { cacheName: SHELL })) || Response.error();
	}
}

async function build(req) {
	const cache = await caches.open(BUILD);
	const hit = await cache.match(req);
	if (hit) return hit;
	const res = await fetch(req);
	if (res.ok) cache.put(req, res.clone());
	return res;
}

async function image(event) {
	const req = event.request;
	const cache = await caches.open(IMAGES);
	const hit = await cache.match(req);
	const fresh = fetch(req)
		.then((res) => (res.ok && res.type === 'basic' ? cache.put(req, res.clone()).then(() => trim(IMAGES, MAX_IMAGES)).then(() => res) : res))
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
	if (req.mode === 'navigate') event.respondWith(page(event));
	else if (url.pathname.startsWith('/_astro/')) event.respondWith(build(req));
	else if (req.destination === 'image') event.respondWith(image(event));
});
`;

export const GET: APIRoute = () => new Response(source, { headers: { 'Content-Type': 'text/javascript; charset=utf-8' } });
