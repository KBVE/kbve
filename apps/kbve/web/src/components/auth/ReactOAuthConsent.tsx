import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { setAuthStatus } from './authPage';
import {
	authorizationUrl,
	clientRedirect,
	readAuthorizationId,
} from './consentChecks';

type Phase = 'loading' | 'consent' | 'working' | 'error';

const SCOPE_LABELS: Record<string, string> = {
	openid: 'Confirm your identity',
	email: 'Your email address',
	profile: 'Your basic profile',
	phone: 'Your phone number',
};

export default function ReactOAuthConsent() {
	const [phase, setPhase] = useState<Phase>('loading');
	const [message, setMessage] = useState('Loading authorization request...');
	const [subMessage, setSubMessage] = useState('Please wait');
	const [clientName, setClientName] = useState('an application');
	const [scopes, setScopes] = useState<string[]>([]);
	const [authId, setAuthId] = useState('');
	const [token, setToken] = useState('');
	const [oauthBase, setOauthBase] = useState('');
	const [slot, setSlot] = useState<Element | null>(null);

	// Status markup and the consent slot are rendered by AstroConsent.astro;
	// only the scope list and the decision are React, portalled into the slot.
	useEffect(() => {
		setSlot(document.querySelector('[data-consent-slot]'));
	}, []);

	useEffect(() => {
		const status = document.querySelector('[data-consent-status]');
		const consent = phase === 'consent';
		status?.toggleAttribute('hidden', consent);
		slot?.toggleAttribute('hidden', !consent);
		if (!consent) {
			setAuthStatus({ message, sub: subMessage });
			document
				.querySelector('[data-auth-spinner]')
				?.toggleAttribute(
					'hidden',
					phase !== 'loading' && phase !== 'working',
				);
		}
	}, [phase, message, subMessage, slot]);

	useEffect(() => {
		const run = async () => {
			const [{ authBridge }, { SUPABASE_URL }] = await Promise.all([
				import('@/components/auth'),
				import('@/lib/supa'),
			]);
			const OAUTH_BASE = `${SUPABASE_URL}/auth/v1/oauth/authorizations`;
			setOauthBase(OAUTH_BASE);

			const id = readAuthorizationId(window.location.search);
			if (!id) {
				setPhase('error');
				setMessage('Invalid authorization request');
				setSubMessage('Missing or malformed authorization_id.');
				return;
			}
			setAuthId(id);

			let session = null;
			try {
				session = await authBridge.getSession();
			} catch {
				session = null;
			}
			if (!session?.access_token) {
				const here = window.location.pathname + window.location.search;
				window.location.href = `/login?next=${encodeURIComponent(here)}`;
				return;
			}
			setToken(session.access_token);

			const res = await fetch(authorizationUrl(OAUTH_BASE, id), {
				headers: { Authorization: `Bearer ${session.access_token}` },
			});
			if (!res.ok) {
				setPhase('error');
				setMessage('Authorization request not found');
				setSubMessage('It may have expired — try signing in again.');
				return;
			}
			const data = await res.json();
			if (data.redirect_url) {
				const to = clientRedirect(data.redirect_url);
				if (!to) {
					setPhase('error');
					setMessage('This application cannot be opened safely');
					setSubMessage('Its return address was refused.');
					return;
				}
				setPhase('working');
				setMessage('Redirecting...');
				window.location.href = to;
				return;
			}
			setClientName(data.client?.name || 'an application');
			setScopes(
				Array.from(
					new Set(
						String(data.scope || '')
							.split(/\s+/)
							.filter(Boolean),
					),
				),
			);
			setPhase('consent');
		};
		run().catch(() => {
			setPhase('error');
			setMessage('Something went wrong');
			setSubMessage('Please try signing in again.');
		});
	}, []);

	const decide = async (action: 'approve' | 'deny') => {
		setPhase('working');
		setMessage(action === 'approve' ? 'Authorizing...' : 'Cancelling...');
		setSubMessage('Please wait');
		try {
			const res = await fetch(
				`${authorizationUrl(oauthBase, authId)}/consent`,
				{
					method: 'POST',
					headers: {
						Authorization: `Bearer ${token}`,
						'Content-Type': 'application/json',
					},
					body: JSON.stringify({ action }),
				},
			);
			const data = await res.json();
			if (data.redirect_url) {
				const to = clientRedirect(data.redirect_url);
				if (!to) {
					setPhase('error');
					setMessage('This application cannot be opened safely');
					setSubMessage('Its return address was refused.');
					return;
				}
				window.location.href = to;
				return;
			}
			setPhase('error');
			setMessage('No redirect from the authorization server');
			setSubMessage('Please try again.');
		} catch {
			setPhase('error');
			setMessage('Failed to submit your decision');
			setSubMessage('Please try again.');
		}
	};

	if (phase !== 'consent' || !slot) return null;

	return createPortal(
		<>
			<div className="message">Authorize {clientName}</div>
			<div className="sub-message">
				{clientName} wants to sign you in with your KBVE account.
			</div>
			{scopes.length > 0 && (
				<ul className="consent-scopes">
					{scopes.map((s) => (
						<li key={s}>{SCOPE_LABELS[s] || s}</li>
					))}
				</ul>
			)}
			<div className="consent-actions">
				<button
					type="button"
					className="consent-btn consent-approve"
					onClick={() => decide('approve')}>
					Authorize
				</button>
				<button
					type="button"
					className="consent-btn consent-deny"
					onClick={() => decide('deny')}>
					Cancel
				</button>
			</div>
		</>,
		slot,
	);
}
