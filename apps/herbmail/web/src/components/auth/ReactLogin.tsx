import { useCallback, useEffect, useRef, useState } from 'react';
import { useStore } from '@nanostores/react';
import { $auth } from '@kbve/droid';
import type { OAuthProvider } from '@kbve/astro/auth/AuthBridge';
import { UNCONFIRMED, isUnconfirmed } from '@kbve/astro/auth/confirmLink';
import { authBridge, getSupa, initSupa } from '../../lib/supa';
import { holdNext, safeNext } from '../../lib/next';
import { takeNotice } from '../../lib/signedOut';
import { Bind, useActions, usePick, useScope, useScopeState } from '@kbve/astro/scope';

const HCAPTCHA_SITE_KEY = 'e19cf4a6-2168-49a2-88fe-716e97569e88';
const EMAIL_RE = /^[^\s@]+@[^\s@.]+(?:\.[^\s@.]+)+$/;
const USERNAME_RE = /^[a-zA-Z][a-zA-Z0-9_]{2,23}$/;

type Mode = 'signin' | 'register';
type State = 'idle' | 'busy' | 'error' | 'sent';

interface HCaptcha {
	render(el: HTMLElement, opts: Record<string, unknown>): string;
	reset(id?: string): void;
}
declare global {
	interface Window {
		hcaptcha?: HCaptcha;
		hmCaptchaReady?: () => void;
	}
}

let captchaScript: Promise<HCaptcha> | null = null;
function loadCaptcha(): Promise<HCaptcha> {
	if (window.hcaptcha) return Promise.resolve(window.hcaptcha);
	captchaScript ??= new Promise((resolve, reject) => {
		window.hmCaptchaReady = () => resolve(window.hcaptcha!);
		const s = document.createElement('script');
		s.src = 'https://js.hcaptcha.com/1/api.js?render=explicit&onload=hmCaptchaReady';
		s.async = true;
		s.onerror = () => {
			captchaScript = null;
			reject(new Error('captcha'));
		};
		document.head.append(s);
	});
	return captchaScript;
}

function nextPath(): string {
	return safeNext(new URLSearchParams(location.search).get('next')) ?? '/inbox/';
}

function describe(err: unknown): string {
	const msg = (err as { message?: string })?.message ?? '';
	if (/invalid login credentials/i.test(msg)) return 'That email and password do not match.';
	if (isUnconfirmed(err)) return UNCONFIRMED.text;
	if (/already registered/i.test(msg)) return 'That email already has an account. Sign in instead.';
	if (/captcha/i.test(msg)) return 'The captcha expired. Solve it again.';
	return msg || 'Something went wrong. Try again.';
}

export default function ReactLogin() {
	const { anchor, root } = useScope();
	const auth = useStore($auth);
	const [mode, setMode] = useState<Mode>(() =>
		new URLSearchParams(location.search).get('mode') === 'register' ? 'register' : 'signin',
	);
	const [state, setState] = useState<State>('idle');
	const [error, setError] = useState('');
	const [unconfirmed, setUnconfirmed] = useState(false);
	const [sentTo, setSentTo] = useState('');
	const [token, setToken] = useState<string | null>(null);
	const [notice] = useState(takeNotice);
	const widget = useRef<string | null>(null);

	useEffect(() => {
		initSupa().catch(() => {});
		// Back from a provider's page restores this one from bfcache, still busy.
		const back = (e: PageTransitionEvent) => e.persisted && setState('idle');
		addEventListener('pageshow', back);
		return () => removeEventListener('pageshow', back);
	}, []);

	// Someone already signed in has nothing to do here.
	useEffect(() => {
		if (auth.tone === 'auth' && state !== 'busy') location.replace(nextPath());
	}, [auth.tone, state]);

	useEffect(() => {
		const el = root?.querySelector<HTMLElement>('[data-captcha]');
		if (!el) return;
		let live = true;
		loadCaptcha()
			.then((h) => {
				if (!live || widget.current !== null) return;
				widget.current = h.render(el, {
					sitekey: HCAPTCHA_SITE_KEY,
					theme: document.documentElement.dataset.theme === 'dark' ? 'dark' : 'light',
					callback: (t: string) => setToken(t),
					'expired-callback': () => setToken(null),
					'error-callback': () => setToken(null),
				});
			})
			.catch(() => {
				if (!live) return;
				setError('The captcha could not load. Check your connection, or use Google, Discord, GitHub or Twitch.');
				setState('error');
			});
		return () => {
			live = false;
		};
	}, [root]);

	const resetCaptcha = useCallback(() => {
		setToken(null);
		if (widget.current !== null) window.hcaptcha?.reset(widget.current);
	}, []);

	const fail = useCallback(
		(text: string, offerLink = false) => {
			setError(text);
			setUnconfirmed(offerLink);
			setState('error');
		},
		[],
	);

	useActions(root, {
		mode: (b) => {
			setMode(b.dataset.value as Mode);
			setError('');
			setUnconfirmed(false);
			setState('idle');
		},
		oauth: async (b) => {
			if (state === 'busy') return;
			setState('busy');
			holdNext(nextPath());
			try {
				await authBridge.signInWithOAuth(b.dataset.value as OAuthProvider);
			} catch (err) {
				fail(describe(err));
			}
		},
		password: async (form) => {
			if (state === 'busy') return;
			const data = new FormData(form as HTMLFormElement);
			const email = String(data.get('email') ?? '').trim();
			const password = String(data.get('password') ?? '');
			const username = String(data.get('username') ?? '').trim();
			const confirm = String(data.get('confirm') ?? '');
			if (!EMAIL_RE.test(email)) return fail('Enter a valid email address.');
			if (password.length < 8) return fail('Passwords are at least 8 characters.');
			if (mode === 'register') {
				if (!USERNAME_RE.test(username))
					return fail('Usernames are 3 to 24 letters, numbers or underscores, starting with a letter.');
				if (password !== confirm) return fail('The two passwords do not match.');
			}
			if (!token) return fail('Solve the captcha first.');
			setError('');
			setState('busy');
			try {
				if (mode === 'register') {
					holdNext(nextPath());
					await authBridge.signUpWithPassword({ email, password, captchaToken: token, username });
					setSentTo(email);
					setState('sent');
					return;
				}
				await authBridge.signInWithPassword({ email, password, captchaToken: token });
				await initSupa();
				await getSupa().getSession();
				location.replace(nextPath());
			} catch (err) {
				resetCaptcha();
				fail(describe(err), isUnconfirmed(err));
			}
		},
	});

	usePick(root, 'mode', mode);
	useScopeState(root, { state, mode, link: unconfirmed ? 'offer' : 'none', notice: notice ? 'yes' : 'no' });

	useEffect(() => {
		const pw = root?.querySelector<HTMLInputElement>('input[name="password"]');
		pw?.setAttribute('autocomplete', mode === 'register' ? 'new-password' : 'current-password');
		root?.querySelectorAll<HTMLButtonElement>('button').forEach((b) => {
			b.disabled = state === 'busy';
		});
	}, [root, mode, state]);

	const label =
		state === 'busy'
			? mode === 'register'
				? 'Creating…'
				: 'Signing in…'
			: mode === 'register'
				? 'Create account'
				: 'Sign in';

	return (
		<>
			{anchor}
			<Bind root={root} name="notice">{notice}</Bind>
			<Bind root={root} name="error">{error}</Bind>
			<Bind root={root} name="sent-to">{sentTo}</Bind>
			<Bind root={root} name="submit">{label}</Bind>
		</>
	);
}
