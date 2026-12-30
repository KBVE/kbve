import { useCallback, useRef, useState } from 'react';
import {
	UNCONFIRMED,
	forgotHref,
	isUnconfirmed,
	newLinkHref,
} from '@kbve/astro/auth/confirmLink';
import { authBridge } from '@/components/auth';
import { KbveCaptcha, type KbveCaptchaHandle } from './KbveCaptcha';
import { bounceToGate, readGateRedirect, readNext } from './gateBounce';
import { cn } from '@/lib/utils';

const EMAIL_RE = /^[^\s@]+@[^\s@.]+(?:\.[^\s@.]+)+$/;

interface Props {
	/** `reload` stays on the page; `continue` follows the gate or `next`, else home. */
	after?: 'reload' | 'continue';
}

function explain(err: unknown): string {
	const code = (err as { code?: string })?.code;
	if (isUnconfirmed(err)) return UNCONFIRMED.text;
	if (code === 'invalid_credentials')
		return 'That email and password do not match an account.';
	return (err as Error)?.message || 'Sign-in failed. Try again.';
}

export default function ReactEmailSignIn({ after = 'reload' }: Props) {
	const [email, setEmail] = useState('');
	const [password, setPassword] = useState('');
	const [peek, setPeek] = useState(false);
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | null>(null);
	const [unconfirmed, setUnconfirmed] = useState(false);
	const [captchaToken, setCaptchaToken] = useState<string | null>(null);
	const captchaRef = useRef<KbveCaptchaHandle>(null);

	const canSubmit =
		EMAIL_RE.test(email.trim()) &&
		password.length >= 8 &&
		captchaToken !== null &&
		!busy;

	const onSubmit = useCallback(
		async (e: React.FormEvent) => {
			e.preventDefault();
			if (!canSubmit || !captchaToken) return;
			setError(null);
			setUnconfirmed(false);
			setBusy(true);
			try {
				const data = await authBridge.signInWithPassword({
					email: email.trim(),
					password,
					captchaToken,
				});
				if (after === 'reload') {
					window.location.reload();
					return;
				}
				const gate = readGateRedirect();
				const token = data?.session?.access_token;
				if (gate && token && bounceToGate(gate, token)) return;
				window.location.href = readNext() ?? '/';
			} catch (err) {
				setError(explain(err));
				setUnconfirmed(isUnconfirmed(err));
				setBusy(false);
				setCaptchaToken(null);
				captchaRef.current?.reset();
			}
		},
		[after, canSubmit, captchaToken, email, password],
	);

	return (
		<form className="bento-form auth-email" onSubmit={onSubmit} noValidate>
			<label className="bento-field">
				<span className="bento-field__label">Email</span>
				<input
					className="bento-input"
					type="email"
					autoComplete="email"
					placeholder="you@example.com"
					value={email}
					onChange={(e) => setEmail(e.target.value)}
				/>
			</label>

			<label className="bento-field">
				<span className="bento-field__label">Password</span>
				<div className="bento-input-wrap">
					<input
						className="bento-input"
						type={peek ? 'text' : 'password'}
						autoComplete="current-password"
						placeholder="8+ characters"
						value={password}
						onChange={(e) => setPassword(e.target.value)}
					/>
					<button
						type="button"
						className="bento-input__peek"
						onClick={() => setPeek((p) => !p)}
						aria-label={peek ? 'Hide password' : 'Show password'}>
						{peek ? 'Hide' : 'Show'}
					</button>
				</div>
			</label>

			<div className="auth-email__captcha">
				<KbveCaptcha
					ref={captchaRef}
					onVerify={(token) => setCaptchaToken(token)}
					onExpire={() => setCaptchaToken(null)}
					onError={() => {
						setCaptchaToken(null);
						setError('Captcha failed — try again.');
					}}
				/>
			</div>

			{error && (
				<div className="bento-form__error" role="alert">
					{error}
					{unconfirmed && (
						<>
							{' '}
							<a href={forgotHref('kbve')}>{UNCONFIRMED.reset}</a>.
							<br />
							{UNCONFIRMED.keepLead}{' '}
							<a href={newLinkHref('kbve')}>{UNCONFIRMED.keep}</a>.
						</>
					)}
				</div>
			)}

			<button
				type="submit"
				className={cn('bento-form__submit', !canSubmit && 'is-disabled')}
				disabled={!canSubmit}>
				{busy ? 'Signing in…' : 'Sign in'}
			</button>

			<a className="auth-email__forgot" href={forgotHref('kbve')}>
				Forgot your password?
			</a>

			<style>{`
				.auth-email { text-align: left; }
				.auth-email .bento-form__error a { color: inherit; font-weight: 600; text-decoration: underline; }
				.auth-email__forgot { font-size: 0.8rem; text-align: center; color: var(--sl-color-text-accent, var(--sl-color-accent)); }
				.auth-email__captcha { display: flex; justify-content: center; min-height: 78px; }
			`}</style>
		</form>
	);
}
