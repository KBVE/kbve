import type { OAuthProvider } from '@kbve/astro/auth/providers';
import { onReturn } from '@kbve/astro/auth/onReturn';
import { bounceToGate, readGateRedirect, readNext } from './gateBounce';

export type { OAuthProvider };

// Narrowed so the binder can be tested without loading supabase, and so the
// real bridge is only imported in the browser (it pulls in workers that the
// server render cannot evaluate).
export interface LoginBridge {
	getSession(): Promise<{ access_token?: string } | null>;
	signInWithOAuth(
		provider: OAuthProvider,
		gateRedirect?: string | null,
		next?: string | null,
	): Promise<unknown>;
}

export interface AuthStatus {
	message?: string;
	sub?: string;
	loading?: boolean;
}

/** Writes into the status markup the .astro file already rendered. */
export function setAuthStatus(
	status: AuthStatus,
	root: ParentNode = document,
): void {
	const set = (selector: string, text: string | undefined) => {
		const el = root.querySelector(selector);
		if (el && text !== undefined) el.textContent = text;
	};
	set('[data-auth-message]', status.message);
	set('[data-auth-sub]', status.sub);
	if (status.loading === false) {
		root.querySelector('[data-auth-spinner]')?.setAttribute('hidden', '');
	}
}

/**
 * Binds the server-rendered provider buttons. Arrived here from a gated
 * subdomain with a session already? Skip the OAuth dance and bounce straight
 * back with a token. Returns an unbind function.
 */
export function bindLogin(
	root: ParentNode,
	loadBridge: () => Promise<LoginBridge>,
	search?: string,
): () => void {
	const buttons = Array.from(
		root.querySelectorAll<HTMLButtonElement>('[data-provider]'),
	);
	let cancelled = false;

	const redirectTo = readGateRedirect(search);
	const next = readNext(search);
	if (redirectTo || next) {
		(async () => {
			try {
				const session = await (await loadBridge()).getSession();
				if (cancelled || !session?.access_token) return;
				if (redirectTo) {
					bounceToGate(redirectTo, session.access_token);
				} else if (next) {
					window.location.replace(next);
				}
			} catch (error) {
				console.error('Gate session check error:', error);
			}
		})();
	}

	const unbinders = buttons.map((button) => {
		const provider = button.dataset.provider as OAuthProvider;
		const label = button.querySelector('[data-auth-label]');
		const idle = label?.textContent ?? '';

		const unlock = () => {
			buttons.forEach((b) => (b.disabled = false));
			if (label) label.textContent = idle;
		};
		const offReturn = onReturn(unlock);

		const onClick = async () => {
			if (buttons.some((b) => b.disabled)) return;
			const errorEl = root.querySelector('[data-auth-error]');
			errorEl?.setAttribute('hidden', '');
			try {
				// Handlers are bound before the bridge chunk arrives, so a
				// click gives feedback at once and waits for the load here.
				buttons.forEach((b) => (b.disabled = true));
				if (label) label.textContent = 'Signing in...';
				const bridge = await loadBridge();
				await bridge.signInWithOAuth(
					provider,
					readGateRedirect(search),
					readNext(search),
				);
			} catch (error) {
				console.error(provider + ' sign-in error:', error);
				unlock();
				errorEl?.removeAttribute('hidden');
			}
		};
		button.addEventListener('click', onClick);
		return () => {
			offReturn();
			button.removeEventListener('click', onClick);
		};
	});

	return () => {
		cancelled = true;
		unbinders.forEach((off) => off());
	};
}
