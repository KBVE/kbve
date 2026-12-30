import {
	$authState,
	$authToken,
	$bootError,
	refreshAuth,
	setUsername,
	type OAuthProvider,
} from '../auth';
import { withDeadline } from '../../../auth/deadline';
import { onReturn } from '../../../auth/onReturn';
import { whenChatHost } from '../registry';
import { h, q, show, text, watch } from '../lib/dom';

const HOST_DEADLINE_MS = 10_000;
const USERNAME_REGEX = /^[a-z][a-z0-9_]*$/;

function validateUsername(raw: string): string | null {
	const v = raw.trim().toLowerCase();
	if (v.length < 3) return 'Must be at least 3 characters';
	if (v.length > 24) return 'Must be 24 characters or fewer';
	if (!USERNAME_REGEX.test(v))
		return 'Letters, numbers, underscores; must start with a letter';
	return null;
}

function mountSignIn(root: HTMLElement): void {
	const note = q(root, 'signin-text');
	const buttons = Array.from(
		q(root, 'signin').querySelectorAll<HTMLButtonElement>('[data-provider]'),
	);
	let pending: string | null = null;
	let failed = false;

	const paint = () => {
		text(
			note,
			failed
				? 'Sign-in did not start. Check your connection and try again.'
				: $bootError.get()
					? 'Chat had trouble starting. You can still sign in.'
					: 'Pick a provider to join the IRC chat.',
		);
		for (const btn of buttons) {
			btn.disabled = pending !== null;
			const label = btn.dataset.label ?? '';
			if (pending === btn.dataset.provider) btn.replaceChildren('Redirecting…');
			else if (
				btn.textContent?.replace(/\s+/g, '') !==
				`Continuewith${label.replace(/\s+/g, '')}`
			)
				btn.replaceChildren(
					h(
						'span',
						{ className: 'kbve-chat__overlay-btn-lead' },
						'Continue with',
					),
					label,
				);
		}
	};
	watch([$bootError], paint);
	onReturn(() => {
		pending = null;
		paint();
	});

	for (const btn of buttons) {
		btn.addEventListener('click', async () => {
			if (pending) return;
			pending = btn.dataset.provider ?? null;
			failed = false;
			paint();
			try {
				const host = await withDeadline(whenChatHost(), HOST_DEADLINE_MS);
				await host.authBridge.signInWithOAuth(
					btn.dataset.provider as OAuthProvider,
				);
			} catch (err) {
				console.error('[chat] sign-in failed:', err);
				pending = null;
				failed = true;
				paint();
			}
		});
	}
}

function mountUsername(root: HTMLElement): void {
	const overlay = q(root, 'username');
	const form = q<HTMLFormElement>(root, 'username-form');
	const input = q<HTMLInputElement>(root, 'username-input');
	const hint = q(root, 'username-hint');
	const error = q(root, 'username-error');
	const submit = q<HTMLButtonElement>(root, 'username-submit');
	let submitting = false;

	const paint = () => {
		const clientError =
			input.value.length > 0 ? validateUsername(input.value) : null;
		text(hint, clientError ?? '3–24 chars · letters, numbers, underscores');
		hint.classList.toggle('kbve-chat__handle-hint--error', !!clientError);
		const normalized = input.value.trim().toLowerCase();
		input.disabled = submitting || !$authToken.get();
		submit.disabled =
			submitting ||
			!$authToken.get() ||
			normalized.length < 3 ||
			clientError !== null;
		text(submit, submitting ? 'Claiming…' : 'Claim username');
	};

	const fail = (message: string) => {
		text(error, message);
		show(error, true);
		submitting = false;
		paint();
	};

	watch([$authState, $authToken], () => {
		const open = $authState.get() === 'no-username';
		show(overlay, open);
		if (open) {
			paint();
			input.focus();
		}
	});
	input.addEventListener('input', paint);

	form.addEventListener('submit', async (e) => {
		e.preventDefault();
		if (submit.disabled) return;
		show(error, false);
		submitting = true;
		paint();
		// The token read at boot may have run out since.
		const session = await whenChatHost()
			.then((host) => host.authBridge.getSession())
			.catch(() => null);
		const result = await setUsername(
			input.value.trim().toLowerCase(),
			session?.access_token ?? $authToken.get(),
		);
		if (!result.ok) return fail(result.error);
		if ((await refreshAuth()) !== 'auth') {
			fail('Username saved but session did not refresh. Try reloading.');
		}
	});
}

export function mountAuth(root: HTMLElement): void {
	mountSignIn(root);
	mountUsername(root);
}
