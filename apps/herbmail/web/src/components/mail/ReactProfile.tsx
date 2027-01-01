import { useEffect, useState } from 'react';
import { useStore } from '@nanostores/react';
import { $auth } from '@kbve/droid';
import { authBridge, initSupa } from '../../lib/supa';
import { ApiError, claimUsername, getMailbox, type MailboxStats } from '../../lib/api';
import { useLeaveOnSignOut } from '../../lib/signedOut';
import { Bind, useActions, useScope, useScopeState } from '@kbve/astro/scope';
import { profileFields, readProfileCache, writeProfileCache } from './profileFields';

export default function ReactProfile() {
	const { anchor, root } = useScope();
	const auth = useStore($auth);
	useLeaveOnSignOut();
	const [stats, setStats] = useState<MailboxStats | null>(readProfileCache);
	const [error, setError] = useState<string | null>(null);
	const [copied, setCopied] = useState(false);
	const [claiming, setClaiming] = useState(false);
	const [tokenNote, setTokenNote] = useState<string | null>(null);
	const [claimError, setClaimError] = useState<string | null>(null);

	useEffect(() => {
		initSupa().catch(() => {});
	}, []);

	useEffect(() => {
		if (auth.tone === 'loading') return;
		if (auth.tone !== 'auth') {
			setStats(null);
			return;
		}
		let cancelled = false;
		getMailbox()
			.then((s) => {
				if (cancelled) return;
				setStats(s);
				writeProfileCache(s);
			})
			.catch((err) => {
				if (cancelled) return;
				setError(
					err instanceof ApiError && err.status === 401
						? 'Your session ended. Sign in again.'
						: 'Could not load your mailbox.',
				);
			});
		return () => {
			cancelled = true;
		};
	}, [auth.tone]);

	useActions(root, {
		claim: async (form) => {
			if (claiming) return;
			const input = form.querySelector<HTMLInputElement>('input[name="username"]');
			const name = input?.value.trim() ?? '';
			if (!/^[a-zA-Z][a-zA-Z0-9_]{2,23}$/.test(name)) {
				setClaimError('Usernames are 3 to 24 letters, numbers or underscores, starting with a letter.');
				input?.focus();
				return;
			}
			setClaimError(null);
			setClaiming(true);
			try {
				const username = await claimUsername(name);
				// The access token carries the username claim; refresh so the next request has it.
				await authBridge.refreshSession().catch(() => null);
				const s = await getMailbox();
				setStats(s);
				writeProfileCache(s);
				try {
					localStorage.setItem('hm-username', s.username ?? username);
				} catch {
					// storage blocked; the nav learns it from /mail/me
				}
				$auth.set({ ...$auth.get(), username: s.username ?? username });
			} catch (err) {
				setClaimError(err instanceof ApiError ? err.reason : 'Could not save that name. Try again.');
			} finally {
				setClaiming(false);
			}
		},
		token: async () => {
			try {
				const session = await authBridge.getSession();
				if (!session?.access_token) throw new Error('signed out');
				await navigator.clipboard.writeText(session.access_token);
				setTokenNote('Copied, valid for about an hour');
			} catch {
				setTokenNote('Could not copy. Sign in again and retry.');
			}
			setTimeout(() => setTokenNote(null), 4000);
		},
		copy: async () => {
			if (!stats?.address) return;
			try {
				await navigator.clipboard.writeText(stats.address);
				setCopied(true);
				setTimeout(() => setCopied(false), 1500);
			} catch {
				// clipboard blocked; the address is still visible
			}
		},
	});

	const shown = stats ? (stats.address ? 'ready' : 'nouser') : null;
	// Until the session settles, keep what the page painted from its cache or
	// its guess; switching to a spinner and back is the flicker.
	const state =
		auth.tone === 'loading'
			? (shown ?? root?.dataset.state ?? 'loading')
			: auth.tone !== 'auth'
				? 'anon'
				: error
					? 'error'
					: (shown ?? 'loading');
	const values = stats ? profileFields(stats) : null;
	useScopeState(root, { state, claim: claimError ? 'error' : claiming ? 'busy' : 'idle' });

	useEffect(() => {
		const btn = root?.querySelector<HTMLButtonElement>('[data-claim-submit]');
		if (btn) btn.disabled = claiming;
	}, [root, claiming]);

	return (
		<>
			{anchor}
			<Bind root={root} name="error">{error}</Bind>
			<Bind root={root} name="claim-error">{claimError}</Bind>
			<Bind root={root} name="claim-label">{claiming ? 'Claiming…' : 'Claim address'}</Bind>
			<Bind root={root} name="token">{tokenNote ?? 'Copy access token'}</Bind>
			<Bind root={root} name="copy">{copied ? 'Copied' : 'Copy'}</Bind>
			{(['address', 'inbound', 'outbound', 'retention'] as const).map((k) => (
				<Bind key={k} root={root} name={k}>{values?.[k]}</Bind>
			))}
			<Bind root={root} name="retention-rule">{values?.['retention-rule'] ?? '90'}</Bind>
		</>
	);
}
