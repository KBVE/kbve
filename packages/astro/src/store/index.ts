import { StoreProductSchema, type StoreProduct } from '@kbve/proto/wallet-schema';

/** A site's shelf of the KBVE store: products whose asset_ref names the site. Buying happens on kbve.com. */
export const STORE_ORIGIN = 'https://kbve.com';
export const STORE_PAGE = `${STORE_ORIGIN}/store/`;

export type { StoreProduct } from '@kbve/proto/wallet-schema';

export interface ShelfItem {
	slug: string;
	title: string;
	description: string;
	price: string;
	amount: number;
	currency: string;
	physical: boolean;
	image: string | null;
	href: string;
}

export function price(amount: number, currency: string): string {
	const n = Number.isFinite(amount) ? Math.max(0, Math.trunc(amount)) : 0;
	if (currency === 'credits') return `${n.toLocaleString('en-US')} ${n === 1 ? 'credit' : 'credits'}`;
	return `${n.toLocaleString('en-US')} ${currency}`;
}

function image(ref: StoreProduct['asset_ref']): string | null {
	const src = ref['image'];
	if (typeof src !== 'string') return null;
	try {
		return new URL(src).protocol === 'https:' ? src : null;
	} catch {
		return null;
	}
}

export function shelf(products: unknown, site: string): ShelfItem[] {
	if (!Array.isArray(products)) return [];
	return products
		.flatMap((row) => {
			const p = StoreProductSchema.safeParse(row);
			return p.success && p.data.asset_ref['site'] === site ? [p.data] : [];
		})
		.sort((a, b) => String(b.created_at).localeCompare(String(a.created_at)))
		.map((p) => ({
			slug: p.slug,
			title: p.title,
			description: p.description ?? '',
			price: price(p.price, p.currency),
			amount: Number.isFinite(p.price) ? Math.max(0, Math.trunc(p.price)) : 0,
			currency: p.currency,
			physical: p.fulfillment !== 'digital',
			image: image(p.asset_ref),
			href: STORE_PAGE,
		}));
}

/** Null when the store cannot be reached, so a page can tell that from an empty shelf. */
export async function loadShelf(site: string, get: typeof fetch = fetch): Promise<ShelfItem[] | null> {
	try {
		const res = await get(`${STORE_ORIGIN}/api/v1/store/products`, { headers: { accept: 'application/json' } });
		if (!res.ok) return null;
		return shelf(await res.json(), site);
	} catch {
		return null;
	}
}
