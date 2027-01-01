import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { test } from 'node:test';
import { ADULT_HEAD, ADULT_STYLE, adultCookie, confirmAdult } from './adult.ts';

function classes(
	cookie: string,
	storage: { getItem(key: string): string | null },
): string[] {
	const added: string[] = [];
	const document = {
		cookie,
		documentElement: {
			classList: { add: (name: string) => added.push(name) },
		},
	};
	new Function('document', 'localStorage', ADULT_HEAD)(document, storage);
	return added;
}
const empty = { getItem: () => null };

test('the site stays shut until the visitor has answered', () => {
	assert.deepEqual(classes('', empty), ['js']);
	assert.deepEqual(classes('sd_adult=0; other=1; not_sd_adult=1', empty), [
		'js',
	]);
});

test('the cookie or the stored answer opens it', () => {
	assert.deepEqual(classes('a=b; sd_adult=1', empty), ['js', 'adult']);
	assert.deepEqual(
		classes('', { getItem: (key) => (key === 'sd_adult' ? '1' : null) }),
		['js', 'adult'],
	);
});

test('blocked storage does not break the page', () => {
	const blocked = {
		getItem: () => {
			throw new Error('blocked');
		},
	};
	assert.deepEqual(classes('', blocked), ['js']);
	assert.deepEqual(classes('sd_adult=1', blocked), ['js', 'adult']);
});

test('the answer lasts a year, on every page', () => {
	assert.equal(
		adultCookie(true),
		'sd_adult=1; Max-Age=31536000; Path=/; SameSite=Lax; Secure',
	);
	assert.ok(!adultCookie(false).includes('Secure'));
});

const refuse = () => {
	throw new Error('blocked');
};

test('a sandboxed frame, where the cookie throws, still shows the question', () => {
	const added: string[] = [];
	const document = {
		get cookie() {
			return refuse();
		},
		documentElement: {
			classList: { add: (name: string) => added.push(name) },
		},
	};
	new Function('document', 'localStorage', ADULT_HEAD)(document, {
		getItem: refuse,
	});
	assert.deepEqual(added, ['js']);
});

test('a kept answer is told from a lost one', () => {
	const stub = (document: object, localStorage: object) => {
		for (const [name, value] of Object.entries({
			document,
			localStorage,
			location: { protocol: 'https:' },
		}))
			Object.defineProperty(globalThis, name, {
				value,
				configurable: true,
			});
		return confirmAdult();
	};
	const kept: Record<string, string> = {};
	const working = {
		setItem: (key: string, value: string) => {
			kept[key] = value;
		},
		getItem: (key: string) => kept[key] ?? null,
	};
	const throwing = {
		get cookie() {
			return refuse();
		},
		set cookie(_: string) {
			refuse();
		},
	};
	const ignored = {
		get cookie() {
			return '';
		},
		set cookie(_: string) {},
	};
	assert.equal(
		stub({ cookie: '' }, { setItem: refuse, getItem: refuse }),
		true,
	);
	assert.equal(stub(ignored, { setItem: refuse, getItem: refuse }), false);
	assert.equal(stub(throwing, { setItem: refuse, getItem: refuse }), false);
	assert.equal(stub(throwing, working), true);
	assert.equal(stub(ignored, working), true);
});

test('every page is behind the question, with or without the stylesheet', () => {
	const src = new URL('../', import.meta.url);
	const read = (path: string) => readFileSync(new URL(path, src), 'utf8');
	const layout = read('layouts/Layout.astro');
	const head = layout.slice(
		layout.indexOf('<head>'),
		layout.indexOf('</head>'),
	);
	assert.match(head, /<style\b[^>]*set:html=\{ADULT_STYLE\}/);
	assert.match(head, /<script\b[^>]*set:html=\{ADULT_HEAD\}/);
	assert.match(
		ADULT_STYLE,
		/html:not\(\.adult\) body > :not\(\.gate\).*display: none !important/,
	);
	assert.match(layout, /<body>\s*<AgeGate \/>/);
	assert.match(read('layouts/GameLayout.astro'), /<Layout\b/);
	const pages = readdirSync(new URL('pages/', src), {
		recursive: true,
		encoding: 'utf8',
	}).filter((path) => /\.\w+$/.test(path) && path !== 'sw.js.ts');
	assert.ok(pages.length >= 7);
	for (const page of pages)
		assert.match(read(`pages/${page}`), /<(Layout|GameLayout)\b/, page);
});
