import { useLayoutEffect, useState } from 'react';
import type { OAuthProvider } from '@kbve/astro/auth/AuthBridge';
import { authBridge } from '@/lib/supa';
import { useActions, useScope, useScopeState } from '@/lib/scope';

export default function ReactAuthLogin() {
	const { anchor, root } = useScope();
	const [pending, setPending] = useState<OAuthProvider | null>(null);

	useActions(root, {
		oauth: async (button) => {
			if (pending) return;
			const provider = button.dataset.value as OAuthProvider;
			try {
				setPending(provider);
				await authBridge.signInWithOAuth(provider);
			} catch (error) {
				// The redirect never happened, so the buttons have to come back.
				setPending(null);
				console.error(`${provider} sign-in error:`, error);
			}
		},
	});

	useScopeState(root, {
		state: pending ? 'busy' : 'idle',
		pending: pending ?? 'none',
	});

	useLayoutEffect(() => {
		root?.querySelectorAll<HTMLButtonElement>('[data-action="oauth"]').forEach((b) => {
			b.disabled = pending !== null;
			b.setAttribute('aria-busy', String(b.dataset.value === pending));
		});
	}, [root, pending]);

	return anchor;
}
