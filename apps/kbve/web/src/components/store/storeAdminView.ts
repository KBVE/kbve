import { statusOf, trackingOf, type OrderStatus } from '../dashboard/ordersView';
import { formatRelative } from '../market/format';
import type { StoreProduct, StoreProductDetail, StoreVariant } from './api';
import type {
	CatalogStatusValue,
	ShippingAddress,
	StoreStaffOrder,
} from '@kbve/proto/wallet-schema';
import { esc } from '../dashboard/html';

export type { OrderStatus, StoreProduct, StoreProductDetail, StoreVariant };

/** The staff order row: buy-time ids only, no product title or sku. */
export type StaffOrder = StoreStaffOrder;
export type CatalogStatus = CatalogStatusValue;
export type QueueFilter = 'todo' | 'shipped' | 'all';

/** What staff took off sale here, kept because the catalog lists only live rows. */
export interface Parked {
	products: Record<string, { status: CatalogStatus; product: StoreProduct }>;
	variants: Record<string, { status: CatalogStatus; product_id: string; variant: StoreVariant }>;
}

export const NEXT: Partial<Record<OrderStatus, OrderStatus>> = {
	paid: 'processing',
	processing: 'shipped',
	shipped: 'delivered',
};

const ADVANCE: Partial<Record<OrderStatus, string>> = {
	processing: 'Mark being made',
	shipped: 'Mark shipped',
	delivered: 'Mark delivered',
};

const time = (iso: string | null | undefined) => {
	const t = iso ? Date.parse(iso) : NaN;
	return Number.isFinite(t) ? t : 0;
};

const WEEK_MS = 7 * 86_400_000;

export const todo = (o: StaffOrder) => o.status === 'paid' || o.status === 'processing';
export const refundable = (o: StaffOrder) => o.status !== 'refunded' && o.status !== 'cancelled';

export function queue(orders: readonly StaffOrder[], f: QueueFilter): StaffOrder[] {
	if (f === 'todo') return orders.filter(todo).sort((a, b) => time(a.created_at) - time(b.created_at));
	if (f === 'shipped')
		return orders.filter((o) => o.status === 'shipped').sort((a, b) => time(b.updated_at) - time(a.updated_at));
	return [...orders].sort((a, b) => time(b.created_at) - time(a.created_at));
}

export function summary(orders: readonly StaffOrder[], products: readonly StoreProduct[], now: number) {
	const waiting = queue(orders, 'todo');
	const week = orders.filter(
		(o) => (o.status === 'shipped' || o.status === 'delivered') && now - time(o.updated_at) <= WEEK_MS,
	);
	return {
		live: products.length,
		physical: products.filter((p) => p.fulfillment !== 'digital').length,
		todo: waiting.length,
		oldest: waiting[0]?.created_at ?? null,
		shippedWeek: week.length,
		deliveredWeek: week.filter((o) => o.status === 'delivered').length,
		refunds: orders.filter((o) => o.status === 'refunded').length,
	};
}

export function shipTo(a: ShippingAddress | null | undefined): string {
	if (!a) return '';
	const s = (k: keyof ShippingAddress) => a[k]?.trim() ?? '';
	return [s('name'), s('line1'), s('line2'), [s('city'), s('region'), s('postal_code')].filter(Boolean).join(' '), s('country')]
		.filter(Boolean)
		.join(', ');
}

export const titleOf = (titles: ReadonlyMap<string, string>, id: string) =>
	titles.get(id) ?? `Product ${id.slice(0, 8)}`;

export function errorText(status: number, message: string): string {
	if (status === 401) return 'Your session was refused. Sign in again.';
	if (status === 403) return 'This account is not staff.';
	if (status === 404) return 'That row no longer exists. The list has been reloaded.';
	if (status === 503) return 'The store service is not configured right now.';
	return message || `The store answered ${status}.`;
}

export interface RowCtx {
	/** The action key waiting on its second click, e.g. "refund:12". */
	armed: string | null;
	/** The row whose request is in flight. */
	busy: string | null;
	/** The order whose ship form is open. */
	shipping: number | null;
}

const btn = (act: string, id: string | number, label: string, ctx: RowCtx, extra = '') => {
	const key = `${act}:${id}`;
	const armed = ctx.armed === key;
	return `<button type="button" class="bd-btn" data-sa-act="${act}" data-sa-id="${esc(String(id))}"${extra}${armed ? ' data-armed data-tone="crit"' : ''}>${esc(armed ? `Confirm ${label.toLowerCase()}` : label)}</button>`;
};

const pill = ([label, tone]: [string, string]) => `<span class="bd-pill" data-tone="${tone}">${esc(label)}</span>`;

const dayOf = (iso: string) =>
	new Date(time(iso)).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });

export function orderRowHtml(o: StaffOrder, titles: ReadonlyMap<string, string>, ctx: RowCtx): string {
	const busy = ctx.busy === `order:${o.order_id}`;
	const next = NEXT[o.status];
	const addr = shipTo(o.shipping_address);
	const tr = trackingOf(o.tracking);
	const acts: string[] = [];
	if (o.status === 'paid') acts.push(btn('pod', o.order_id, 'Send to printer', ctx));
	if (next && next !== 'shipped') acts.push(btn('advance', o.order_id, ADVANCE[next]!, ctx, ` data-sa-to="${next}"`));
	if (next === 'shipped' && ctx.shipping !== o.order_id) acts.push(btn('ship', o.order_id, ADVANCE.shipped!, ctx));
	if (refundable(o)) acts.push(btn('refund', o.order_id, 'Refund', ctx));
	const form =
		ctx.shipping === o.order_id
			? `<form class="sa-ship" data-sa-ship="${o.order_id}"><label class="sa-field"><span>Carrier</span><input name="carrier" autocomplete="off" placeholder="UPS"></label><label class="sa-field"><span>Tracking number</span><input name="number" autocomplete="off"></label><div class="sa-ship__acts"><button type="submit" class="bd-btn">Confirm shipped</button><button type="button" class="bd-btn" data-sa-act="unship" data-sa-id="${o.order_id}">Cancel</button></div></form>`
			: '';
	return `<li class="sa-row" data-sa-order="${o.order_id}"${busy ? ' aria-busy="true"' : ''}><div class="sa-row__main"><span class="sa-row__title">${esc(titleOf(titles, o.product_id))}</span><span class="sa-row__meta">${esc(`Order ${o.order_id}, ${o.qty} × for ${o.credits_amount.toLocaleString()} credits, placed ${dayOf(o.created_at)}`)}</span>${addr ? `<span class="sa-row__meta">${esc(`Ship to ${addr}`)}</span>` : ''}${tr ? `<span class="sa-row__meta">${tr.url ? `<a href="${esc(tr.url)}" target="_blank" rel="noopener noreferrer">${esc(tr.text)}</a>` : esc(tr.text)}</span>` : ''}${form}</div>${pill(statusOf(o.status))}<div class="sa-row__acts"${busy ? ' data-busy' : ''}>${acts.join('')}</div></li>`;
}

const CATALOG: Record<CatalogStatus, [string, string]> = {
	active: ['Live', 'ok'],
	hidden: ['Hidden', 'warn'],
	retired: ['Retired', 'crit'],
};

const statusActs = (kind: 'product' | 'variant', id: string, status: CatalogStatus, ctx: RowCtx) =>
	status === 'active'
		? btn(`hide-${kind}`, id, 'Hide', ctx) + btn(`retire-${kind}`, id, 'Retire', ctx)
		: btn(`live-${kind}`, id, 'Make live', ctx);

export function variantRowHtml(v: StoreVariant, status: CatalogStatus, ctx: RowCtx): string {
	const attrs = Object.entries(v.attributes ?? {})
		.map(([k, val]) => `${k} ${String(val)}`)
		.join(', ');
	const meta = [attrs, `${v.price.toLocaleString()} credits`, v.stock === null ? 'unlimited stock' : `${v.stock} in stock`]
		.filter(Boolean)
		.join(', ');
	return `<li class="sa-variant"${ctx.busy === `variant:${v.variant_id}` ? ' aria-busy="true"' : ''}><div class="sa-row__main"><span class="sa-variant__sku">${esc(v.sku)}</span><span class="sa-row__meta">${esc(meta)}</span></div>${pill(CATALOG[status])}<div class="sa-row__acts">${btn('edit-variant', v.variant_id, 'Edit', ctx)}${statusActs('variant', v.variant_id, status, ctx)}</div></li>`;
}

export type VariantState = StoreVariant[] | 'loading' | { error: string };

export function productRowHtml(
	p: StoreProduct,
	status: CatalogStatus,
	ctx: RowCtx,
	variants: { open: boolean; state?: VariantState; parked: { status: CatalogStatus; variant: StoreVariant }[] },
): string {
	const meta = [
		`${p.price.toLocaleString()} ${p.currency}`,
		p.fulfillment === 'digital' ? 'digital' : p.fulfillment === 'both' ? 'shipped, with a digital copy' : 'shipped',
		`/${p.slug}`,
	].join(', ');
	const count = p.variant_count + variants.parked.length;
	const toggle =
		count > 0 || variants.open
			? `<button type="button" class="bd-btn" data-sa-act="variants" data-sa-id="${esc(p.product_id)}" aria-expanded="${variants.open}">${variants.open ? 'Hide variants' : `Variants (${count})`}</button>`
			: '';
	let sub = '';
	if (variants.open) {
		const st = variants.state;
		const live = Array.isArray(st) ? st.map((v) => variantRowHtml(v, 'active', ctx)) : [];
		const parked = variants.parked.map((x) => variantRowHtml(x.variant, x.status, ctx));
		sub =
			st === 'loading' || st === undefined
				? '<p class="sa-variants__note">Loading variants…</p>'
				: !Array.isArray(st)
					? `<p class="sa-variants__note">${esc(st.error)}</p>`
					: live.length + parked.length
						? `<ul class="sa-variants">${live.join('')}${parked.join('')}</ul>`
						: '<p class="sa-variants__note">No live variants.</p>';
	}
	return `<li class="sa-row" data-sa-product="${esc(p.product_id)}"${ctx.busy === `product:${p.product_id}` ? ' aria-busy="true"' : ''}><div class="sa-row__main"><span class="sa-row__title">${esc(p.title)}</span><span class="sa-row__meta">${esc(meta)}</span>${sub}</div>${pill(CATALOG[status])}<div class="sa-row__acts">${toggle}${btn('add-variant', p.product_id, 'Add variant', ctx)}${btn('edit-product', p.product_id, 'Edit', ctx)}${statusActs('product', p.product_id, status, ctx)}</div></li>`;
}

export interface NextUp {
	title: string;
	line: string;
	status: OrderStatus;
}

export function nextUp(orders: readonly StaffOrder[], titles: ReadonlyMap<string, string>): NextUp | null {
	const o = queue(orders, 'todo')[0];
	if (!o) return null;
	return {
		title: titleOf(titles, o.product_id),
		line: `Order ${o.order_id}, ${o.qty} ×, paid ${formatRelative(o.created_at)}`,
		status: o.status,
	};
}

export const nextUpHtml = (n: NextUp | null) =>
	n
		? `<p class="sa-next__title">${esc(n.title)}</p><p class="sa-next__line">${esc(n.line)}</p>${pill(statusOf(n.status))}`
		: '<p class="sa-next__line">The queue is clear. Paid orders land here first, oldest at the top.</p>';
