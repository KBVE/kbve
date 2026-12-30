export function idempotencyKey(): string {
	const c = globalThis.crypto;
	if (c?.randomUUID) return c.randomUUID();
	return `k-${Date.now()}-${Math.floor(Math.random() * 1e9)}`;
}

/** Names a request without holding its text, which can be an address. */
function digest(request: unknown): string {
	let a = 0xdeadbeef;
	let b = 0x41c6ce57;
	for (const ch of JSON.stringify(request)) {
		const n = ch.codePointAt(0)!;
		a = Math.imul(a ^ n, 2654435761);
		b = Math.imul(b ^ n, 1597334677);
	}
	a = Math.imul(a ^ (a >>> 16), 2246822507) ^ Math.imul(b ^ (b >>> 13), 3266489909);
	b = Math.imul(b ^ (b >>> 16), 2246822507) ^ Math.imul(a ^ (a >>> 13), 3266489909);
	return `${(b >>> 0).toString(36)}-${(a >>> 0).toString(36)}`;
}

export interface HeldKeys<B = unknown> {
	/** The key of this request, the same one until it is dropped. */
	of: (request: unknown) => string;
	drop: (request: unknown) => void;
	has: (request: unknown) => boolean;
	size: () => number;
	/** Call before a step goes out: it counts as unanswered, with `body` as sent, until `answered`. */
	sending: (step: string, body: B) => void;
	answered: (step: string) => void;
	/** What was sent for a step that no answer was seen for. */
	unsure: (step: string) => B | undefined;
	/** Another account starts with no key and no unanswered step. Signing out keeps both, for the same account to come back to. */
	owner: (account: string | null) => void;
}

/** One key per request body, held so that a repeat of the same request is the same request to the wallet. `saveAs` keeps them over a reload of the tab. */
export function heldKeys<B = unknown>(make: () => string = idempotencyKey, saveAs?: string): HeldKeys<B> {
	let account: string | null = null;
	let held = new Map<string, string>();
	const steps = new Map<string, B>();
	const save = () => {
		if (!saveAs) return;
		try {
			if (held.size) sessionStorage.setItem(saveAs, JSON.stringify({ account, held: [...held] }));
			else sessionStorage.removeItem(saveAs);
		} catch {
			/* kept in memory only */
		}
	};
	if (saveAs)
		try {
			const was = JSON.parse(sessionStorage.getItem(saveAs) ?? 'null') as { account: string; held: [string, string][] } | null;
			if (was) {
				held = new Map(was.held);
				account = was.account;
			}
		} catch {
			/* nothing readable was kept */
		}
	return {
		of: (request) => {
			const k = digest(request);
			const key = held.get(k) ?? make();
			held.set(k, key);
			save();
			return key;
		},
		drop: (request) => {
			held.delete(digest(request));
			save();
		},
		has: (request) => held.has(digest(request)),
		size: () => held.size,
		sending: (step, body) => void steps.set(step, body),
		answered: (step) => void steps.delete(step),
		unsure: (step) => steps.get(step),
		owner: (next) => {
			if (next === null || next === account) return;
			account = next;
			held.clear();
			steps.clear();
			save();
		},
	};
}

/** The code of a step that was stopped before anything went out. */
export const NOT_SENT = 'not_sent';

/** No answer from the service itself: the request may have been carried out. A client puts 0 on a lost connection. */
export function outcomeUnknown(e: unknown): boolean {
	const { status, code } = (e ?? {}) as { status?: unknown; code?: unknown };
	if (code === NOT_SENT) return false;
	return typeof status !== 'number' || status === 0 || status === 408 || status >= 500;
}
