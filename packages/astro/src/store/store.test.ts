import assert from 'node:assert/strict';
import { test } from 'vitest';
import { STORE_PAGE, loadShelf, price, shelf } from './index';

const row = (over: Record<string, unknown>) => ({
	product_id: 'p',
	slug: 'tee',
	title: 'Tee',
	description: null,
	price: 1200,
	currency: 'credits',
	fulfillment: 'physical',
	asset_ref: { site: 'cityvote' },
	variant_count: 3,
	created_at: '2026-11-01T00:00:00Z',
	...over,
});

test('a shelf holds only its own site, newest first', () => {
	const items = shelf(
		[
			row({ slug: 'old', created_at: '2026-10-01T00:00:00Z' }),
			row({ slug: 'card', asset_ref: { kind: 'webgl_card' }, fulfillment: 'digital' }),
			row({ slug: 'other', asset_ref: { site: 'herbmail' } }),
			row({ slug: 'new', created_at: '2026-11-20T00:00:00Z' }),
			row({ slug: 'bare', asset_ref: null }),
		],
		'cityvote',
	);
	assert.deepEqual(
		items.map((i) => i.slug),
		['new', 'old'],
	);
	assert.equal(items[0]!.href, STORE_PAGE);
	assert.equal(items[0]!.physical, true);
	assert.equal(items[0]!.description, '');
});

test('anything but a list is an empty shelf', () => {
	for (const body of [null, {}, 'x', [null, 1, { slug: 2 }]]) assert.deepEqual(shelf(body, 'cityvote'), []);
});

test('only an https image is shown', () => {
	const of = (image: unknown) => shelf([row({ asset_ref: { site: 'cityvote', image } })], 'cityvote')[0]!.image;
	assert.equal(of('https://cdn.kbve.com/tee.png'), 'https://cdn.kbve.com/tee.png');
	for (const bad of ['http://x/y.png', 'javascript:alert(1)', 'data:image/png;base64,x', 'not a url', 7]) assert.equal(of(bad), null);
});

test('prices read as credits', () => {
	assert.equal(price(1, 'credits'), '1 credit');
	assert.equal(price(1200, 'credits'), '1,200 credits');
	assert.equal(price(-5, 'credits'), '0 credits');
	assert.equal(price(Number.NaN, 'credits'), '0 credits');
});

test('an unreachable store is null, not an empty shelf', async () => {
	assert.equal(await loadShelf('cityvote', (async () => new Response('', { status: 503 })) as typeof fetch), null);
	assert.equal(
		await loadShelf('cityvote', (async () => {
			throw new TypeError('offline');
		}) as typeof fetch),
		null,
	);
	assert.deepEqual(await loadShelf('cityvote', (async () => Response.json([row({})])) as typeof fetch), shelf([row({})], 'cityvote'));
});
