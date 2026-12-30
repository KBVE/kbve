import { statusOf } from '../dashboard/ordersView';
import { esc } from '../dashboard/html';
import { wholeAmount } from '../market/format';
import {
	CREDIT_PACKS,
	type Fulfillment,
	type MyStoreOrder,
	type ShippingAddress,
	type StoreProduct,
	type StoreVariant,
} from './api';

export type { MyStoreOrder, ShippingAddress, StoreProduct, StoreVariant };

export const FEATURED_SLUG = 'i-am-an-idiot';

export const DIGITAL_STEPS = [
	'Charging credits and minting your item',
	'Syncing wallet and inventory',
	'Unlocked — it is yours',
];

export const ORDER_STEPS = [
	'Reserving stock and charging credits',
	'Refreshing your orders',
	'Order placed',
];

export type PurchaseStatus = 'running' | 'done' | 'error';

export interface Progress {
	activeIndex: number;
	status: PurchaseStatus;
	error?: string | null;
}

export const needsShipping = (f?: Fulfillment | string | null) => f === 'physical' || f === 'both';

export const priceOf = (p: Pick<StoreProduct, 'price' | 'currency'>) => amount(p.price, p.currency);

export function shelf(products: readonly StoreProduct[]) {
	return {
		featured: products.find((p) => p.slug === FEATURED_SLUG) ?? null,
		rest: products.filter((p) => p.slug !== FEATURED_SLUG),
	};
}

export type CatalogNote = 'loading' | 'empty' | 'only' | 'all';

export function catalogNote(loaded: boolean, products: readonly StoreProduct[]): CatalogNote {
	if (!loaded) return 'loading';
	if (!products.length) return 'empty';
	return shelf(products).rest.length ? 'all' : 'only';
}

export const BUY_UNKNOWN =
	'No answer came back, so it is not known whether your purchase went through. Buy it again to find out: you are only ever charged once.';
export const ORDER_UNKNOWN =
	'No answer came back, so it is not known whether your order went through: it may already be placed and paid for. Look in your orders first. Placing the same order again in this tab is safe, since it is only ever placed once. A changed order, or one from another tab, is a second order and is paid for as well.';
export const SECOND_ORDER =
	'An earlier order got no answer, so it may already be placed and paid for. This one is not the same, so it would be a second order that you also pay for. Look in your orders first. Place this one anyway?';

const amount = (n: number, currency: string) => `${n.toLocaleString()} ${currency}`;

export const priceChangedText = (now: { total: number; currency: string }) =>
	`The price has changed, so nothing was charged. It is ${amount(now.total, now.currency)} now. Buy again only if you agree to that.`;

/** For a 402 whose price is no longer the one on the page. */
export const tooDearText = (total: number, currency: string) =>
	`The price has changed: it is ${amount(total, currency)} now, and you do not have enough. Nothing was charged.`;

export function buyErrorText(status: number, message: string): string {
	if (status === 402) return 'Not enough credits. Top up above and try again.';
	if (status === 401) return 'Sign in to buy.';
	if (status === 409) return 'The store refused this purchase, so nothing was charged. Try again.';
	return message || 'purchase failed';
}

export function topupErrorText(status: number, message: string): string {
	if (status === 503) return 'Credit top-up is not available yet.';
	if (status === 401) return 'Sign in to buy credits.';
	return message || 'checkout failed';
}

export function orderErrorText(status: number, code: string | undefined, message: string): string {
	if (status === 402) return 'Not enough credits.';
	if (code === 'P1020' || status === 409) return 'Out of stock or duplicate. Try again.';
	if (status === 401) return 'Sign in to buy.';
	return message || 'purchase failed';
}

const GLYPH = { done: '✓', failed: '✕', active: '›', pending: '·' } as const;

export function progressHtml(steps: readonly string[], p: Progress): string {
	const total = Math.max(1, steps.length);
	const completed = p.status === 'done' ? total : Math.max(0, p.activeIndex);
	const headline =
		p.status === 'error'
			? (p.error ?? 'Purchase failed')
			: p.status === 'done'
				? 'Purchase complete'
				: (steps[p.activeIndex] ?? 'Working…');
	const step = Math.min(completed + (p.status === 'done' ? 0 : 1), total);
	const rows = steps
		.map((label, i) => {
			const state =
				p.status === 'error' && i === p.activeIndex
					? 'failed'
					: i < completed
						? 'done'
						: i === p.activeIndex && p.status === 'running'
							? 'active'
							: 'pending';
			return `<li data-state="${state}"><span aria-hidden="true">${GLYPH[state]}</span>${esc(label)}</li>`;
		})
		.join('');
	return `<div class="sf-progress" data-status="${p.status}" role="status" aria-live="polite"><p class="sf-progress__head">${esc(headline)}</p><div class="sf-meter" role="progressbar" aria-valuemin="0" aria-valuemax="${total}" aria-valuenow="${completed}" aria-label="${esc(`Step ${step} of ${total}`)}"><span style="width:${Math.round((completed / total) * 100)}%"></span></div><ol class="sf-progress__steps">${rows}</ol></div>`;
}

export interface ProductCtx {
	owned: boolean;
	authenticated: boolean;
	busy: boolean;
	progress: Progress | null;
}

export function productHtml(p: StoreProduct, ctx: ProductCtx): string {
	const price = priceOf(p);
	const act = ctx.owned
		? '<span class="bd-pill" data-tone="ok">Owned</span>'
		: !ctx.authenticated
			? `<span class="sf-product__guest">${esc(`Sign in to buy · ${price}`)}</span>`
			: `<button type="button" class="bento-btn bento-btn--primary sf-buy" data-sf-buy="${esc(p.slug)}" data-sf-kind="${needsShipping(p.fulfillment) ? 'physical' : 'digital'}"${ctx.busy ? ' disabled' : ''}>${esc(ctx.busy ? 'Purchasing…' : `Buy · ${price}`)}</button>`;
	return `<div class="sf-product" data-sf-product="${esc(p.slug)}"${ctx.owned ? ' data-owned' : ''}><div class="sf-product__head"><h3 class="sf-product__title">${esc(p.title)}</h3><span class="bd-pill" data-tone="info">${esc(p.fulfillment ?? 'digital')}</span></div><p class="sf-product__desc">${esc(ctx.owned ? 'Unlocked. You own this.' : (p.description ?? ''))}</p><div class="sf-product__foot"><span class="sf-product__price">${esc(price)}</span>${act}</div>${ctx.progress ? progressHtml(DIGITAL_STEPS, ctx.progress) : ''}</div>`;
}

export const productCellHtml = (p: StoreProduct, ctx: ProductCtx) =>
	`<li class="bento-cell bento-card sf-cell">${productHtml(p, ctx)}</li>`;

export function packsHtml(authenticated: boolean, busy: string | null): string {
	return CREDIT_PACKS.map(
		(p) =>
			`<button type="button" class="bd-btn" data-sf-pack="${esc(p.pack_id)}"${!authenticated || busy !== null ? ' disabled' : ''}>${esc(busy === p.pack_id ? 'Redirecting…' : p.label)}</button>`,
	).join('');
}

const dayOf = (iso: string) => {
	const t = Date.parse(iso);
	return Number.isFinite(t) ? new Date(t).toLocaleDateString() : '';
};

export function orderRowHtml(o: MyStoreOrder): string {
	const [label, tone] = statusOf(o.status);
	return `<li class="sf-order"><span class="sf-order__main">${esc(`#${o.order_id} · ${o.product_title} · ${o.qty}× · ${o.credits_amount.toLocaleString()} ${o.currency}`)}</span><span class="bd-pill" data-tone="${tone}">${esc(label)}</span><time class="sf-order__when" datetime="${esc(o.created_at)}">${esc(dayOf(o.created_at))}</time></li>`;
}

export const ADDR_FIELDS: [keyof ShippingAddress, string, boolean][] = [
	['name', 'Full name', true],
	['line1', 'Address line 1', true],
	['line2', 'Address line 2', false],
	['city', 'City', true],
	['region', 'State / region', false],
	['postal_code', 'Postal code', true],
	['country', 'Country', true],
];

export const REQUIRED = ADDR_FIELDS.filter(([, , req]) => req).map(([k]) => k);

export const EMPTY_ADDR: ShippingAddress = {
	name: '',
	line1: '',
	line2: '',
	city: '',
	region: '',
	postal_code: '',
	country: '',
};

export const missingFields = (a: ShippingAddress) => REQUIRED.filter((k) => !a[k]?.trim());

export const labelOf = (k: keyof ShippingAddress) => ADDR_FIELDS.find(([key]) => key === k)?.[1] ?? k;

export interface Checkout {
	slug: string;
	title: string;
	currency: StoreProduct['currency'];
	variants: StoreVariant[] | null;
	loadError: string | null;
	variantId: string;
	qty: string;
	addr: ShippingAddress;
	touched: Partial<Record<keyof ShippingAddress, boolean>>;
	busy: boolean;
	error: string | null;
	done: number | null;
	phase: Progress | null;
}

export const newCheckout = (slug: string, title: string, currency: StoreProduct['currency'] = 'credits'): Checkout => ({
	slug,
	title,
	currency,
	variants: null,
	loadError: null,
	variantId: '',
	qty: '1',
	addr: { ...EMPTY_ADDR },
	touched: {},
	busy: false,
	error: null,
	done: null,
	phase: null,
});

const MAX_QTY = 1000;

export function orderQty(c: Pick<Checkout, 'qty'>): number | null {
	const n = wholeAmount(c.qty);
	return n && n <= MAX_QTY ? n : null;
}

export const qtyError = (c: Pick<Checkout, 'qty'>) => (orderQty(c) === null ? 'Qty is a whole number from 1 to 1,000' : '');

export const checkoutReady = (c: Checkout) => c.variantId !== '' && orderQty(c) !== null && missingFields(c.addr).length === 0;

export function fieldError(c: Checkout, k: keyof ShippingAddress): string {
	const req = REQUIRED.includes(k);
	return req && c.touched[k] && !c.addr[k]?.trim() ? `${labelOf(k)} is required` : '';
}

export function meterHtml(c: Checkout): string {
	const filled = REQUIRED.length - missingFields(c.addr).length;
	const ready = filled === REQUIRED.length;
	const label = ready
		? 'Shipping details complete'
		: `Shipping details — ${filled} of ${REQUIRED.length} required fields`;
	return `<p class="sf-meter__label">${esc(label)}</p><div class="sf-meter" data-ready="${ready}" role="progressbar" aria-valuemin="0" aria-valuemax="${REQUIRED.length}" aria-valuenow="${filled}" aria-label="${esc(label)}"><span style="width:${Math.round((filled / REQUIRED.length) * 100)}%"></span></div>`;
}

export function stillNeeded(c: Checkout): string {
	const m = missingFields(c.addr);
	return m.length && !c.busy ? `Still needed: ${m.map(labelOf).join(', ')}` : '';
}

/** What the order costs, as the page shows it and sends it. */
export function orderTotal(c: Checkout): number | null {
	const v = c.variants?.find((x) => x.variant_id === c.variantId);
	const qty = orderQty(c);
	return v && qty !== null ? v.price * qty : null;
}

export function submitText(c: Checkout): string {
	if (c.busy) return 'Placing your order…';
	const total = orderTotal(c);
	return total === null ? 'Buy' : `Buy · ${amount(total, c.currency)}`;
}

const variantLabel = (v: StoreVariant, currency: string) =>
	`${v.sku} · ${amount(v.price, currency)} · ${v.stock === null ? 'in stock' : `${v.stock} left`}`;

/** `pending`: an order sent from this tab still has no answer. */
export function checkoutHtml(c: Checkout, pending = false): string {
	const head = `<div class="sf-co__head"><h2 class="bd-head__title" id="sf-co-title">${esc(c.done ? `Order #${c.done} placed` : `Checkout · ${c.title}`)}</h2><button type="button" class="bd-btn" data-sf-co-close aria-label="Close"${c.busy ? ' disabled' : ''}>Close</button></div>`;
	if (c.done)
		return `${head}${c.phase ? progressHtml(ORDER_STEPS, c.phase) : ''}<p class="sf-co__note">Paid in ${esc(c.currency)}. Track it in your order history.</p>`;
	if (c.variants && c.variants.length === 0)
		return `${head}<p class="sf-co__note">No shippable variant is listed for this product yet — nothing to check out.</p>`;
	const lock = c.busy ? ' disabled' : '';
	const loading = c.variants === null && !c.loadError ? '<p class="sf-co__note" role="status">Loading variants…</p>' : '';
	const said = c.loadError ?? c.error;
	const err =
		(said && !c.busy ? `<p class="sf-co__err" role="alert">${esc(said)}</p>` : '') +
		(pending && !c.busy ? `<p class="sf-co__err" role="alert">${esc(ORDER_UNKNOWN)} <a href="/dashboard/orders/">See your orders</a></p>` : '');
	const options = (c.variants ?? [])
		.map((v) => `<option value="${esc(v.variant_id)}"${v.variant_id === c.variantId ? ' selected' : ''}>${esc(variantLabel(v, c.currency))}</option>`)
		.join('');
	const fields = ADDR_FIELDS.map(([k, label, req]) => {
		const e = fieldError(c, k);
		return `<label class="sf-field"><span>${esc(req ? `${label} *` : label)}</span><input name="${k}" value="${esc(c.addr[k] ?? '')}" autocomplete="${AUTOCOMPLETE[k]}"${req ? ' required' : ''}${lock}${e ? ' aria-invalid="true"' : ''}><span class="sf-field__err" data-sf-err="${k}">${esc(e)}</span></label>`;
	}).join('');
	return `${head}${loading}${err}<form class="sf-co__form" data-sf-co-form novalidate><div data-sf-co-meter>${meterHtml(c)}</div><label class="sf-field"><span>Variant</span><select name="variant"${lock}>${options}</select></label><label class="sf-field sf-field--qty"><span>Qty</span><input name="qty" inputmode="numeric" pattern="[0-9]*" value="${esc(c.qty)}"${lock}><span class="sf-field__err" data-sf-qty-err>${esc(qtyError(c))}</span></label><div class="sf-co__addr">${fields}</div>${c.phase ? progressHtml(ORDER_STEPS, c.phase) : ''}<button type="submit" class="bento-btn bento-btn--primary"${c.busy || !checkoutReady(c) ? ' disabled' : ''}>${esc(submitText(c))}</button><p class="sf-co__needed" data-sf-co-needed>${esc(stillNeeded(c))}</p></form>`;
}

const AUTOCOMPLETE: Record<keyof ShippingAddress, string> = {
	name: 'name',
	line1: 'address-line1',
	line2: 'address-line2',
	city: 'address-level2',
	region: 'address-level1',
	postal_code: 'postal-code',
	country: 'country-name',
};
