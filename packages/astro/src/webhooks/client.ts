/**
 * KBVE webhooks, managed through the events schema's session functions
 * (docs/plans/kbve-webhooks). Like the API keys client, a site calls them
 * through the droid SupabaseGateway it already runs.
 */

export type WebhookEvent =
	| 'mail.message.received'
	| 'mail.message.sent'
	| 'mail.message.failed'
	| 'mail.thread.created';

export const WEBHOOK_EVENTS: { type: WebhookEvent; label: string }[] = [
	{ type: 'mail.message.received', label: 'Mail received' },
	{ type: 'mail.message.sent', label: 'Reply sent' },
	{ type: 'mail.message.failed', label: 'Reply failed' },
	{ type: 'mail.thread.created', label: 'New conversation' },
];

export interface Webhook {
	id: string;
	url: string;
	types: (WebhookEvent | '*')[];
	active: boolean;
	failures: number;
	/** Null when the last attempt got no HTTP response, as well as before the first. */
	last_status: number | null;
	/** When an attempt last finished; null until one has. */
	last_at: string | null;
	created_at: string;
}

/** One event sent, or due to be sent, to an endpoint. `ping` is a test event. */
export interface WebhookDelivery {
	id: string;
	event_id: string;
	type: WebhookEvent | 'ping';
	created_at: string;
	status: 'pending' | 'sending' | 'delivered' | 'failed';
	attempt: number;
	next_at: string;
	response_status: number | null;
}

/** Returned once, at creation: the only time the signing secret is visible. */
export interface NewWebhook extends Webhook {
	secret: string;
}

export type Rpc = (fn: string, args?: Record<string, unknown>) => Promise<unknown>;

export class WebhooksUnavailable extends Error {
	constructor() {
		super('Webhooks are not available yet');
		this.name = 'WebhooksUnavailable';
	}
}

/** Nothing to manage: no events schema yet (PGRST202), or no session (28000). */
function missing(err: unknown): boolean {
	const e = err as { code?: string; message?: string } | null;
	return e?.code === 'PGRST202' || e?.code === '28000' || /could not find the function/i.test(e?.message ?? '');
}

export function createWebhooksClient(rpc: Rpc) {
	const call = async <T>(fn: string, args?: Record<string, unknown>): Promise<T> => {
		try {
			return (await rpc(fn, args)) as T;
		} catch (err) {
			if (missing(err)) throw new WebhooksUnavailable();
			throw err;
		}
	};
	return {
		list: () => call<Webhook[]>('kbve_webhook_list'),
		create: (url: string, types: Webhook['types']) =>
			call<NewWebhook>('kbve_webhook_create', { p_url: url, p_types: types }),
		update: (id: string, url: string, types: Webhook['types'], active: boolean) =>
			call<Webhook | null>('kbve_webhook_update', { p_id: id, p_url: url, p_types: types, p_active: active }),
		rotate: (id: string) => call<string | null>('kbve_webhook_rotate', { p_id: id }),
		remove: (id: string) => call<boolean>('kbve_webhook_delete', { p_id: id }),
		test: (id: string) => call<boolean>('kbve_webhook_test', { p_id: id }),
		deliveries: (id: string) => call<WebhookDelivery[]>('kbve_webhook_deliveries', { p_endpoint: id }),
	};
}

export type WebhooksClient = ReturnType<typeof createWebhooksClient>;
