import { esc } from './html';

import type {
	OrderStatusValue,
	StoreOrder,
	StorePurchase,
	Tracking,
} from '@kbve/proto/wallet-schema';

export type OrderStatus = OrderStatusValue;

export type Purchase = Pick<
	StorePurchase,
	'purchase_id' | 'slug' | 'title' | 'price' | 'currency' | 'result_kind' | 'created_at'
>;

export type Order = Pick<
	StoreOrder,
	| 'order_id'
	| 'qty'
	| 'product_title'
	| 'variant_sku'
	| 'currency'
	| 'fulfillment'
	| 'credits_amount'
	| 'status'
	| 'tracking'
	| 'created_at'
	| 'updated_at'
>;

export type Entry =
	| { kind: 'digital'; at: number; row: Purchase }
	| { kind: 'shipped'; at: number; row: Order };

export type Filter = 'all' | 'digital' | 'shipped';

const time = (iso: string) => {
	const t = Date.parse(iso);
	return Number.isFinite(t) ? t : 0;
};

export function entries(
	purchases: readonly Purchase[],
	orders: readonly Order[],
): Entry[] {
	return [
		...purchases.map((row) => ({ kind: 'digital' as const, at: time(row.created_at), row })),
		...orders.map((row) => ({ kind: 'shipped' as const, at: time(row.created_at), row })),
	].sort((a, b) => b.at - a.at);
}

const voided = (s: OrderStatus) => s === 'refunded' || s === 'cancelled';

// A re-buy of something already owned charges nothing, and a refunded or
// cancelled order gave its credits back, so neither counts as spent.
export function summary(purchases: readonly Purchase[], orders: readonly Order[]) {
	const spent =
		purchases
			.filter((p) => p.result_kind !== 'already_owned')
			.reduce((n, p) => n + p.price, 0) +
		orders.filter((o) => !voided(o.status)).reduce((n, o) => n + o.credits_amount, 0);
	const moving = orders.filter((o) => ['paid', 'processing', 'shipped'].includes(o.status)).length;
	return { spent, receipts: purchases.length, shipments: orders.length, moving };
}

export const STEPS: OrderStatus[] = ['paid', 'processing', 'shipped', 'delivered'];

const STATUS: Record<string, [string, 'ok' | 'warn' | 'crit' | 'info']> = {
	minted: ['In inventory', 'ok'],
	already_owned: ['Already owned', 'info'],
	paid: ['Paid', 'info'],
	processing: ['Being made', 'warn'],
	shipped: ['On the way', 'warn'],
	delivered: ['Delivered', 'ok'],
	cancelled: ['Cancelled', 'crit'],
	refunded: ['Refunded', 'crit'],
};

export const statusOf = (key: string): [string, string] =>
	STATUS[key] ?? [key.replace(/_/g, ' '), 'info'];

export function trackingOf(t: Tracking | null | undefined): { text: string; url: string } | null {
	if (!t) return null;
	const str = (v: string | null | undefined) => v?.trim() ?? '';
	const text = [str(t.carrier), str(t.number)].filter(Boolean).join(' ');
	const url = /^https:\/\//.test(str(t.url)) ? str(t.url) : '';
	return text || url ? { text: text || 'Track parcel', url } : null;
}

export const monthOf = (at: number) =>
	new Date(at).toLocaleDateString(undefined, { month: 'long', year: 'numeric' });

const dayOf = (at: number) =>
	new Date(at).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });

const amount = (n: number, cur: string) =>
	`${n.toLocaleString()} <span class="or-row__cur">${esc(cur)}</span>`;

function trackHtml(status: OrderStatus): string {
	if (voided(status)) return '';
	const at = STEPS.indexOf(status);
	return `<ol class="or-track" aria-label="Progress">${STEPS.map(
		(s, i) =>
			`<li data-done="${i <= at}"${i === at ? ' aria-current="step"' : ''}><span>${esc(statusOf(s)[0])}</span></li>`,
	).join('')}</ol>`;
}

export type Icons = Partial<Record<Entry['kind'], string>>;

export function entryHtml(e: Entry, icons: Icons = {}): string {
	if (e.kind === 'digital') {
		const p = e.row;
		const owned = p.result_kind === 'already_owned';
		const [label, tone] = statusOf(p.result_kind);
		return `<li class="or-row" data-kind="digital"><span class="or-row__icon" aria-hidden="true">${icons.digital ?? ''}</span><div class="or-row__main"><span class="or-row__title">${esc(p.title)}</span><span class="or-row__meta">Digital item, receipt ${esc(String(p.purchase_id))}</span></div><span class="bd-pill" data-tone="${tone}">${esc(label)}</span><span class="or-row__price"${owned ? ' data-free' : ''}>${owned ? 'No charge' : amount(p.price, p.currency)}</span><time class="or-row__when" datetime="${esc(p.created_at)}">${esc(dayOf(e.at))}</time></li>`;
	}
	const o = e.row;
	const [label, tone] = statusOf(o.status);
	const tr = trackingOf(o.tracking);
	const trHtml = tr
		? `<span class="or-row__tracking">${tr.url ? `<a href="${esc(tr.url)}" target="_blank" rel="noopener noreferrer">${esc(tr.text)}</a>` : esc(tr.text)}</span>`
		: '';
	const both = o.fulfillment === 'both' ? '<span class="or-row__note">The digital copy is already in your inventory.</span>' : '';
	return `<li class="or-row" data-kind="shipped"><span class="or-row__icon" aria-hidden="true">${icons.shipped ?? ''}</span><div class="or-row__main"><span class="or-row__title">${esc(o.product_title)}</span><span class="or-row__meta">${esc(`${o.qty} × ${o.variant_sku}, order ${o.order_id}`)}</span>${trackHtml(o.status)}${trHtml}${both}</div><span class="bd-pill" data-tone="${tone}">${esc(label)}</span><span class="or-row__price"${voided(o.status) ? ' data-void' : ''}>${amount(o.credits_amount, o.currency)}</span><time class="or-row__when" datetime="${esc(o.created_at)}">${esc(dayOf(e.at))}</time></li>`;
}

export function timelineHtml(
	list: readonly Entry[],
	filter: Filter,
	icons: Icons = {},
): string {
	const shown = list.filter((e) => filter === 'all' || e.kind === filter);
	let out = '';
	let month = '';
	for (const e of shown) {
		const m = monthOf(e.at);
		if (m !== month) {
			if (month) out += '</ol></li>';
			out += `<li class="or-month"><h3 class="or-month__title">${esc(m)}</h3><ol class="or-rows">`;
			month = m;
		}
		out += entryHtml(e, icons);
	}
	return month ? `${out}</ol></li>` : '';
}
