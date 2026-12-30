import { describe, expect, it } from 'vitest';
import { parseProduct, parseVariant, productDraft, variantDraft } from './storeAdminForm';
import type { StoreProduct, StoreVariant } from './api';

const PRODUCT: StoreProduct = {
	product_id: 'p1',
	slug: 'hoodie',
	title: 'Hoodie',
	description: null,
	price: 900,
	currency: 'credits',
	fulfillment: 'physical',
	asset_ref: { sprite: 'hoodie' },
	variant_count: 1,
	created_at: '2026-10-01T00:00:00Z',
};
const VARIANT: StoreVariant = { variant_id: 'v1', sku: 'HOOD-L', attributes: { size: 'L' }, price: 950, stock: 4 };

describe('productDraft and parseProduct', () => {
	it('round-trips an existing product, keeping its asset reference', () => {
		const r = parseProduct(productDraft(PRODUCT, 'hidden'));
		expect(r).toEqual({
			ok: true,
			body: {
				slug: 'hoodie',
				title: 'Hoodie',
				description: null,
				price: 900,
				fulfillment: 'physical',
				asset_ref: { sprite: 'hoodie' },
				status: 'hidden',
			},
		});
	});

	it('starts a new product blank, digital and live', () => {
		expect(productDraft(null)).toEqual({
			slug: '',
			title: '',
			description: '',
			price: '',
			fulfillment: 'digital',
			status: 'active',
			asset_ref: '',
		});
	});

	it('trims and accepts a free product with no asset reference', () => {
		const r = parseProduct({ ...productDraft(null), slug: ' free-hat ', title: ' Hat ', price: '0', description: '  ' });
		expect(r.ok && r.body).toMatchObject({ slug: 'free-hat', title: 'Hat', price: 0, description: null, asset_ref: {} });
	});

	it('names every field the database would refuse', () => {
		const r = parseProduct({
			...productDraft(null),
			slug: '-Bad Slug',
			title: 'x'.repeat(129),
			price: '1.5',
			asset_ref: '[1]',
		});
		expect(r.ok).toBe(false);
		if (!r.ok) expect(Object.keys(r.errors).sort()).toEqual(['asset_ref', 'price', 'slug', 'title']);
	});

	it('refuses a new product on a slug already in use', () => {
		const r = parseProduct({ ...productDraft(null), slug: 'hoodie', title: 'Other', price: '1' }, ['hoodie']);
		expect(!r.ok && r.errors.slug).toContain('Another product');
	});

	it('refuses a negative price and broken JSON', () => {
		const r = parseProduct({ ...productDraft(PRODUCT), price: '-1', asset_ref: '{' });
		expect(!r.ok && r.errors).toMatchObject({ price: expect.any(String), asset_ref: expect.any(String) });
	});
});

describe('variantDraft and parseVariant', () => {
	it('prices a new variant at its product and leaves stock unlimited', () => {
		expect(variantDraft(PRODUCT, null)).toEqual({ sku: '', price: '900', stock: '', attributes: '', status: 'active' });
	});

	it('round-trips an existing variant', () => {
		expect(parseVariant(variantDraft(PRODUCT, VARIANT), VARIANT)).toEqual({
			ok: true,
			body: { sku: 'HOOD-L', attributes: { size: 'L' }, price: 950, stock: 4, status: 'active' },
		});
	});

	it('reads blank stock as unlimited', () => {
		const r = parseVariant({ ...variantDraft(PRODUCT, null), sku: 'HAT.1', attributes: '{"colour":"red"}' }, null);
		expect(r.ok && r.body).toMatchObject({ sku: 'HAT.1', stock: null, attributes: { colour: 'red' } });
	});

	it('keeps an existing SKU on its stock mode', () => {
		const counted = parseVariant({ ...variantDraft(PRODUCT, VARIANT), stock: '' }, VARIANT);
		expect(!counted.ok && counted.errors.stock).toContain('counted');
		const unlimited = { ...VARIANT, stock: null };
		const r = parseVariant({ ...variantDraft(PRODUCT, unlimited), stock: '5' }, unlimited);
		expect(!r.ok && r.errors.stock).toContain('unlimited');
	});

	it('refuses a new variant on a SKU the product already has', () => {
		const r = parseVariant({ ...variantDraft(PRODUCT, null), sku: 'HOOD-L' }, null, ['HOOD-L']);
		expect(!r.ok && r.errors.sku).toContain('already has');
	});

	it('refuses a bad SKU, stock and attributes', () => {
		const r = parseVariant({ sku: '_x y', price: 'ten', stock: '-2', attributes: '"L"', status: 'active' }, null);
		expect(r.ok).toBe(false);
		if (!r.ok) expect(Object.keys(r.errors).sort()).toEqual(['attributes', 'price', 'sku', 'stock']);
	});
});
