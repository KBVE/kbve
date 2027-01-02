export function idempotencyKey(): string {
	const c = globalThis.crypto;
	if (c?.randomUUID) return c.randomUUID();
	return `k-${Date.now()}-${Math.floor(Math.random() * 1e9)}`;
}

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
	of: (request: unknown) => string;
	drop: (request: unknown) => void;
	has: (request: unknown) => boolean;
	size: () => number;
	sending: (step: string, body: B) => void;
	answered: (step: string) => void;
	unsure: (step: string) => B | undefined;
	owner: (account: string | null) => void;
}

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

export const NOT_SENT = 'not_sent';

export function outcomeUnknown(e: unknown): boolean {
	const { status, code } = (e ?? {}) as { status?: unknown; code?: unknown };
	if (code === NOT_SENT) return false;
	return typeof status !== 'number' || status === 0 || status === 408 || status >= 500;
}
