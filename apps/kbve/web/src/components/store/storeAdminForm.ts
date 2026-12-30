import { wholeAmount } from '../market/format';
import {
	StoreUpsertProductRequestSchema,
	StoreUpsertVariantRequestSchema,
	type CatalogStatusValue,
	type FulfillmentValue,
} from '@kbve/proto/wallet-schema';
import type { StaffProductBody, StaffVariantBody, StoreProduct, StoreVariant } from './api';

type CatalogStatus = CatalogStatusValue;

export const EDIT_EVENT = 'sa:edit';
export const SAVED_EVENT = 'sa:saved';

export type EditTarget =
	| { kind: 'product'; product: StoreProduct | null; status: CatalogStatus; taken?: string[] }
	| { kind: 'variant'; product: StoreProduct; variant: StoreVariant | null; status: CatalogStatus; taken?: string[] };

export type Saved =
	| { kind: 'product'; id: string; body: StaffProductBody }
	| { kind: 'variant'; id: string; product_id: string; body: StaffVariantBody };

export interface ProductDraft {
	slug: string;
	title: string;
	description: string;
	price: string;
	fulfillment: FulfillmentValue;
	status: CatalogStatus;
	asset_ref: string;
}

export interface VariantDraft {
	sku: string;
	price: string;
	stock: string;
	attributes: string;
	status: CatalogStatus;
}

export type Parsed<T, K extends string> = { ok: true; body: T } | { ok: false; errors: Partial<Record<K, string>> };

// The table CHECKs in schemas/sql/schema/store/store_core.sql.
const SLUG = /^[a-z0-9][a-z0-9-]{0,62}$/;
const SKU = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;
const TITLE_MAX = 128;

const objectText = (o: Record<string, unknown>) => (Object.keys(o).length ? JSON.stringify(o) : '');

export const productDraft = (p: StoreProduct | null, status: CatalogStatus = 'active'): ProductDraft => ({
	slug: p?.slug ?? '',
	title: p?.title ?? '',
	description: p?.description ?? '',
	price: p ? String(p.price) : '',
	fulfillment: p?.fulfillment ?? 'digital',
	status,
	asset_ref: p ? objectText(p.asset_ref) : '',
});

export const variantDraft = (
	product: StoreProduct,
	v: StoreVariant | null,
	status: CatalogStatus = 'active',
): VariantDraft => ({
	sku: v?.sku ?? '',
	price: String(v?.price ?? product.price),
	stock: v?.stock == null ? '' : String(v.stock),
	attributes: v ? objectText(v.attributes) : '',
	status,
});

function jsonObject(s: string): Record<string, unknown> | null {
	if (!s.trim()) return {};
	try {
		const v: unknown = JSON.parse(s);
		return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null;
	} catch {
		return null;
	}
}

function schemaErrors<K extends string>(issues: readonly { path: readonly PropertyKey[]; message: string }[]) {
	const errors: Partial<Record<K, string>> = {};
	for (const i of issues) errors[String(i.path[0] ?? 'form') as K] ??= i.message;
	return errors;
}

// The upserts are keyed by slug and sku, so a new row on a taken one would overwrite it.
export function parseProduct(
	d: ProductDraft,
	taken: readonly string[] = [],
): Parsed<StaffProductBody, keyof ProductDraft | 'form'> {
	const errors: Partial<Record<keyof ProductDraft, string>> = {};
	const slug = d.slug.trim();
	const title = d.title.trim();
	const price = wholeAmount(d.price);
	const asset_ref = jsonObject(d.asset_ref);
	if (!SLUG.test(slug)) errors.slug = 'Lowercase letters, digits and dashes, up to 63, not starting with a dash.';
	else if (taken.includes(slug)) errors.slug = 'Another product has this slug. Edit that one instead.';
	if (!title || [...title].length > TITLE_MAX) errors.title = `Between 1 and ${TITLE_MAX} characters.`;
	if (price === null) errors.price = 'A whole number of credits, 0 or more.';
	if (!asset_ref) errors.asset_ref = 'A JSON object, or blank for none.';
	if (Object.keys(errors).length) return { ok: false, errors };
	const r = StoreUpsertProductRequestSchema.safeParse({
		slug,
		title,
		description: d.description.trim() || null,
		price,
		fulfillment: d.fulfillment,
		asset_ref,
		status: d.status,
	});
	return r.success ? { ok: true, body: r.data } : { ok: false, errors: schemaErrors(r.error.issues) };
}

export function parseVariant(
	d: VariantDraft,
	prior: StoreVariant | null,
	taken: readonly string[] = [],
): Parsed<StaffVariantBody, keyof VariantDraft | 'form'> {
	const errors: Partial<Record<keyof VariantDraft, string>> = {};
	const sku = d.sku.trim();
	const price = wholeAmount(d.price);
	const stock = d.stock.trim() ? wholeAmount(d.stock) : null;
	const attributes = jsonObject(d.attributes);
	if (!SKU.test(sku)) errors.sku = 'Letters, digits, dots, dashes and underscores, up to 64, starting with a letter or digit.';
	else if (!prior && taken.includes(sku)) errors.sku = 'This product already has this SKU. Edit that one instead.';
	if (price === null) errors.price = 'A whole number of credits, 0 or more.';
	if (d.stock.trim() && stock === null) errors.stock = 'A whole number, 0 or more, or blank for unlimited.';
	// store.service_upsert_variant refuses to swap a SKU between counted and unlimited.
	else if (prior && (prior.stock === null) !== (stock === null))
		errors.stock =
			prior.stock === null
				? 'This SKU has unlimited stock and must keep it. Add a new SKU for counted stock.'
				: 'This SKU has counted stock and must keep a count. Add a new SKU for unlimited stock.';
	if (!attributes) errors.attributes = 'A JSON object such as {"size":"L"}, or blank for none.';
	if (Object.keys(errors).length) return { ok: false, errors };
	const r = StoreUpsertVariantRequestSchema.safeParse({ sku, attributes, price, stock, status: d.status });
	return r.success ? { ok: true, body: r.data } : { ok: false, errors: schemaErrors(r.error.issues) };
}
