import assert from 'node:assert/strict';
import { readdirSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';
import { KEPT, serviceWorker } from './sw.ts';

const ORIGIN = 'https://supportdate.com';
const SHELL_HTML =
	'<link href="/_astro/a.css"><script src="/_astro/b.js"></script><a href="/arcade/">x</a>';

function worker(
	version: string,
	stores = new Map<string, Map<string, Response>>(),
) {
	const on = new Map<string, (event: unknown) => void>();
	const net = { up: true, asked: [] as string[] };
	const disk = { full: false, shut: false };
	const url = (req: string | { url: string }) =>
		new URL(typeof req === 'string' ? req : req.url, ORIGIN).href;
	const fetch = async (req: string | { url: string }) => {
		if (!net.up) throw new TypeError('Failed to fetch');
		net.asked.push(url(req));
		const res = new Response(SHELL_HTML, {
			headers: { 'content-type': 'text/html' },
		});
		return Object.defineProperty(res, 'type', { value: 'basic' });
	};
	const open = async (name: string) => {
		if (disk.shut) throw new DOMException('shut', 'SecurityError');
		const store = stores.get(name) ?? new Map<string, Response>();
		stores.set(name, store);
		const put = async (req: string | { url: string }, res: Response) => {
			if (disk.full) throw new DOMException('full', 'QuotaExceededError');
			store.set(url(req), res);
		};
		const add = async (req: string) => put(req, await fetch(req));
		return {
			put,
			add,
			addAll: (all: string[]) => Promise.all(all.map(add)),
			match: async (req: string | { url: string }) =>
				store.get(url(req))?.clone(),
			keys: async () => [...store.keys()].map((u) => ({ url: u })),
			delete: async (req: { url: string }) => store.delete(url(req)),
		};
	};
	const caches = {
		open,
		keys: async () => [...stores.keys()],
		delete: async (name: string) => stores.delete(name),
	};
	const self = {
		location: { origin: ORIGIN },
		registration: {},
		clients: { claim: async () => {} },
		skipWaiting: async () => {},
		addEventListener: (type: string, fn: (event: unknown) => void) =>
			on.set(type, fn),
	};
	runInNewContext(serviceWorker(version), {
		self,
		caches,
		fetch,
		URL,
		Response,
	});
	const send = async (type: string, event: object = {}) => {
		const waits: Promise<unknown>[] = [];
		let answer: Promise<Response> | undefined;
		on.get(type)!({
			...event,
			waitUntil: (p: Promise<unknown>) => waits.push(p),
			respondWith: (p: Promise<Response>) => (answer = p),
		});
		const res = await answer;
		await Promise.all(waits);
		return res;
	};
	const visit = (path: string) =>
		send('fetch', {
			request: {
				method: 'GET',
				mode: 'navigate',
				destination: 'document',
				url: ORIGIN + path,
			},
		});
	const get = (path: string, destination: string) =>
		send('fetch', {
			request: {
				method: 'GET',
				mode: 'no-cors',
				destination,
				url: ORIGIN + path,
			},
		});
	const kept = () =>
		[...stores]
			.filter(([name]) => name.startsWith('sd-pages-'))
			.flatMap(([, store]) => [...store.keys()]);
	return { net, disk, stores, send, visit, get, kept };
}

test('a page seen before opens offline, another one shows the offline page', async () => {
	const w = worker('1.0.0');
	await w.send('install');
	await w.visit('/arcade/');
	w.net.up = false;
	assert.equal((await w.visit('/arcade/'))!.status, 200);
	assert.deepEqual(w.kept(), [`${ORIGIN}/arcade/`]);
	assert.equal(await (await w.visit('/arcade/tactics/'))!.text(), SHELL_HTML);
});

test('the sign-in pages and any address with a query are never kept', async () => {
	const w = worker('1.0.0');
	for (const path of [
		'/login/',
		'/account/',
		'/auth/callback/',
		'/auth/callback/?access_token=x',
		'/?access_token=x',
	])
		await w.visit(path);
	assert.deepEqual(w.kept(), []);
});

test('what stands after the # is not kept with the page', async () => {
	const w = worker('1.0.0');
	await w.visit('/#access_token=x');
	assert.deepEqual(w.kept(), [`${ORIGIN}/`]);
});

test('the offline page brings its own files, and nothing else', async () => {
	const w = worker('1.0.0');
	await w.send('install');
	assert.deepEqual(
		[...w.stores.get('sd-build-1.0.0')!.keys()],
		[`${ORIGIN}/_astro/a.css`, `${ORIGIN}/_astro/b.js`],
	);
});

test('a release drops what the last one kept, and leaves other stores alone', async () => {
	const old = worker('1.0.0');
	await old.send('install');
	await old.visit('/arcade/');
	old.stores.set('not-ours', new Map());
	const next = worker('1.0.1', old.stores);
	await next.send('install');
	await next.send('activate');
	assert.deepEqual(
		[...next.stores.keys()].filter((name) => name.includes('1.0.0')),
		[],
	);
	assert.ok(next.stores.has('not-ours'));
});

test('only the listed pages are kept, however an address is written', async () => {
	const w = worker('1.0.0');
	for (const path of [
		'/%61ccount/',
		'//account/',
		'/%2Faccount/',
		'/profile/',
		'/arcade/new/',
		'/offline/',
		'/%E0%A4%A/',
	])
		await w.visit(path);
	assert.deepEqual(w.kept(), []);
	for (const path of KEPT) await w.visit(path);
	await w.visit('/%61rcade/');
	assert.deepEqual(
		w.kept(),
		KEPT.map((path) => ORIGIN + path),
	);
});

test('the list is the public hubs and every page of the arcade', () => {
	const arcade = readdirSync(
		new URL('../pages/arcade/', import.meta.url),
	).map((file) =>
		`/arcade/${file.replace('.astro', '/')}`.replace('index/', ''),
	);
	assert.deepEqual(
		[...KEPT].sort(),
		['/', '/blog/', '/horoscope/', ...arcade].sort(),
	);
});

test('a store that is full or shut never costs the answer', async () => {
	for (const broken of ['full', 'shut'] as const) {
		const w = worker('1.0.0');
		w.disk[broken] = true;
		assert.equal((await w.get('/icon.png', 'image'))!.status, 200, broken);
		assert.equal(
			(await w.get('/_astro/b.js', 'script'))!.status,
			200,
			broken,
		);
		assert.equal((await w.visit('/arcade/'))!.status, 200, broken);
	}
});

test('a file with a query is left to the browser', async () => {
	const w = worker('1.0.0');
	assert.equal(await w.get('/icon.png?x=1', 'image'), undefined);
	assert.equal(await w.get('/_astro/b.js?x=1', 'script'), undefined);
	assert.deepEqual([...w.stores.keys()], []);
});

test('other sites and posts pass by', async () => {
	const w = worker('1.0.0');
	const request = {
		method: 'GET',
		mode: 'cors',
		destination: '',
		url: 'https://supabase.kbve.com/auth/v1/user',
	};
	assert.equal(await w.send('fetch', { request }), undefined);
	assert.equal(
		await w.send('fetch', {
			request: { ...request, method: 'POST', url: `${ORIGIN}/x` },
		}),
		undefined,
	);
});
