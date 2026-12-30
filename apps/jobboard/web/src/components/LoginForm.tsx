import { useRef, useState } from 'react';
import HCaptcha from '@hcaptcha/react-hcaptcha';
import {
	UNCONFIRMED,
	forgotHref,
	isUnconfirmed,
	newLinkHref,
} from '@kbve/astro/auth/confirmLink';
import { ALL_PROVIDERS, PROVIDERS as AUTH_PROVIDERS, type OAuthProvider } from '@kbve/astro/auth/providers';
import { PROVIDER_ICONS } from '@kbve/astro/icons';
import { PeekMascot } from '@kbve/astro/ui';
import {
	HCAPTCHA_SITE_KEY,
	adoptSession,
	authBridge,
	signInWithOAuth,
} from '../lib/session';

const EMAIL_RE = /^[^\s@]+@[^\s@.]+(?:\.[^\s@.]+)+$/;

interface Provider {
	id: OAuthProvider;
	label: string;
	color: string;
	Icon: React.ComponentType<React.SVGProps<SVGSVGElement>>;
}

// GitHub's own black would vanish on this dark card.
const PROVIDERS: Provider[] = ALL_PROVIDERS.map((id) => ({
	id,
	label: AUTH_PROVIDERS[id].label,
	color: id === 'github' ? '#e6edf3' : AUTH_PROVIDERS[id].background,
	Icon: PROVIDER_ICONS[id],
}));

const inputCls =
	'w-full rounded-lg border border-zinc-700 bg-zinc-900/60 px-3.5 py-2.5 text-sm text-zinc-100 placeholder-zinc-500 transition focus:border-quest-500 focus:outline-none';

const linkCls =
	'font-semibold text-quest-300 transition hover:text-quest-200';

export function LoginForm() {
	const captchaRef = useRef<HCaptcha>(null);
	const [isSignUp, setIsSignUp] = useState(false);
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | null>(null);
	const [unconfirmed, setUnconfirmed] = useState(false);
	const [notice, setNotice] = useState<string | null>(null);
	const [email, setEmailRaw] = useState('');
	const [password, setPasswordRaw] = useState('');
	const [confirm, setConfirm] = useState('');
	const [agreed, setAgreed] = useState(false);
	const [peeking, setPeeking] = useState(false);
	const [captchaToken, setCaptchaToken] = useState<string | null>(null);

	const emailValid = EMAIL_RE.test(email.trim());
	const mismatch = isSignUp && confirm.length > 0 && password !== confirm;
	const passwordsOk =
		!isSignUp || (confirm.length > 0 && password === confirm);
	const canSubmit =
		captchaToken !== null &&
		emailValid &&
		password.length > 0 &&
		passwordsOk &&
		(!isSignUp || agreed) &&
		!busy;
	const submitLabel = isSignUp ? 'Create account' : 'Sign in';

	const setEmail = (v: string) => {
		setError(null);
		setEmailRaw(v);
	};
	const setPassword = (v: string) => {
		setError(null);
		setPasswordRaw(v);
	};
	const switchMode = () => {
		setIsSignUp(!isSignUp);
		setConfirm('');
		setError(null);
		setNotice(null);
	};

	// The user solves the inline widget; submit stays gated until it has a token.
	const clearToken = () => setCaptchaToken(null);

	const submit = async (e: React.FormEvent) => {
		e.preventDefault();
		if (!canSubmit || !captchaToken) return;
		const token = captchaToken;
		setBusy(true);
		setError(null);
		setUnconfirmed(false);
		setNotice(null);
		try {
			if (isSignUp) {
				const { session } = await authBridge.signUpWithPassword({
					email: email.trim(),
					password,
					captchaToken: token,
				});
				if (session) adoptSession(session);
				else setNotice('Check your email to confirm your account.');
			} else {
				adoptSession(
					await authBridge.signInWithPassword({
						email: email.trim(),
						password,
						captchaToken: token,
					}),
				);
			}
		} catch (err) {
			const waiting = isUnconfirmed(err);
			setUnconfirmed(waiting);
			setError(
				waiting
					? UNCONFIRMED.text
					: (err as { message?: string })?.message || 'Sign-in failed',
			);
		} finally {
			// A token is single-use: reset the widget so the user re-checks.
			setCaptchaToken(null);
			captchaRef.current?.resetCaptcha();
			setBusy(false);
		}
	};

	const oauth = async (provider: OAuthProvider) => {
		setBusy(true);
		setError(null);
		setUnconfirmed(false);
		try {
			await signInWithOAuth(provider);
		} catch (err) {
			setError((err as { message?: string })?.message || 'Sign-in failed');
			setBusy(false);
		}
	};

	const peekProps = {
		onFocus: () => setPeeking(true),
		onBlur: () => setPeeking(false),
	};

	return (
		<div className="w-full">
			<div className="mb-6 flex flex-col items-center text-center">
				<PeekMascot peeking={peeking} />
				<h1 className="mt-2 font-display text-2xl font-bold">
					{isSignUp ? 'Create your account' : 'Welcome back'}
				</h1>
				<p className="mt-1 text-sm text-zinc-400">
					{isSignUp
						? 'Join the curated game-dev board.'
						: 'Sign in to apply, post, and message.'}
				</p>
			</div>

			<form onSubmit={(e) => void submit(e)} className="space-y-3">
				<input
					type="email"
					className={`${inputCls} ${email.length > 0 && !emailValid ? 'border-red-500' : ''}`}
					placeholder="Email"
					autoComplete="email"
					value={email}
					onChange={(e) => setEmail(e.target.value)}
				/>
				<input
					type="password"
					className={inputCls}
					placeholder="Password"
					autoComplete={
						isSignUp ? 'new-password' : 'current-password'
					}
					value={password}
					onChange={(e) => setPassword(e.target.value)}
					{...peekProps}
				/>
				{isSignUp && (
					<input
						type="password"
						className={`${inputCls} ${mismatch ? 'border-red-500' : ''}`}
						placeholder="Confirm password"
						autoComplete="new-password"
						value={confirm}
						onChange={(e) => setConfirm(e.target.value)}
						{...peekProps}
					/>
				)}

				{isSignUp && (
					<label className="flex items-start gap-2 text-xs text-zinc-400">
						<input
							type="checkbox"
							checked={agreed}
							onChange={(e) => setAgreed(e.target.checked)}
							className="mt-0.5 accent-quest-500"
						/>
						<span>
							I agree to the Terms of Service and Privacy Policy.
						</span>
					</label>
				)}

				{/* Human check — solve before sign in. The inline widget manages
				    its own challenge popup; canSubmit stays false until solved. */}
				<div className="flex min-h-[78px] justify-center">
					<HCaptcha
						ref={captchaRef}
						sitekey={HCAPTCHA_SITE_KEY}
						theme="dark"
						onVerify={(token) => setCaptchaToken(token)}
						onExpire={clearToken}
						onError={clearToken}
					/>
				</div>

				{error && (
					<p role="alert" className="text-sm text-red-400">
						{error}
						{unconfirmed && (
							<>
								{' '}
								<a href={forgotHref('jobs')} className={linkCls}>
									{UNCONFIRMED.reset}
								</a>
								.
								<br />
								{UNCONFIRMED.keepLead}{' '}
								<a href={newLinkHref('jobs')} className={linkCls}>
									{UNCONFIRMED.keep}
								</a>
								.
							</>
						)}
					</p>
				)}
				{notice && <p className="text-sm text-quest-300">{notice}</p>}

				<button
					type="submit"
					disabled={!canSubmit}
					className="w-full rounded-lg bg-quest-500 px-4 py-2.5 text-sm font-semibold text-white shadow-lg shadow-quest-900/40 transition hover:bg-quest-400 disabled:cursor-not-allowed disabled:opacity-60">
					{busy ? 'Please wait…' : submitLabel}
				</button>
				{!isSignUp && (
					<p className="text-center text-sm">
						<a href={forgotHref('jobs')} className={linkCls}>
							Forgot your password?
						</a>
					</p>
				)}
			</form>

			<div className="my-5 flex items-center gap-3 text-xs text-zinc-500">
				<span className="h-px flex-1 bg-zinc-800" />
				or continue with
				<span className="h-px flex-1 bg-zinc-800" />
			</div>

			<div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
				{PROVIDERS.map((p) => (
					<button
						key={p.id}
						type="button"
						disabled={busy}
						onClick={() => void oauth(p.id)}
						className="flex items-center justify-center gap-2 rounded-lg border border-zinc-700 py-2 text-xs font-medium text-zinc-200 transition hover:border-zinc-500 disabled:opacity-50">
						<span className="flex">
							<p.Icon width={16} height={16} fill={p.color} />
						</span>
						{p.label}
					</button>
				))}
			</div>

			<p className="mt-6 text-center text-sm text-zinc-400">
				{isSignUp
					? 'Already have an account?'
					: 'Don’t have an account?'}{' '}
				<button
					type="button"
					onClick={switchMode}
					className="font-semibold text-quest-300 transition hover:text-quest-200">
					{isSignUp ? 'Sign in' : 'Create one'}
				</button>
			</p>
		</div>
	);
}
