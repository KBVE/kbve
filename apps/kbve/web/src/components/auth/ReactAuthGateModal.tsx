import { useEffect, useState } from 'react';
import { authBridge } from '@/components/auth';
import ReactAuthLogin from './ReactAuthLogin';
import ReactEmailSignIn from './ReactEmailSignIn';

export default function ReactAuthGateModal() {
	const [open, setOpen] = useState(false);
	useEffect(() => {
		let cancelled = false;
		(async () => {
			try {
				const session = await authBridge.getSession();
				if (!cancelled && !session) setOpen(true);
			} catch {
				if (!cancelled) setOpen(true);
			}
		})();
		return () => {
			cancelled = true;
		};
	}, []);

	useEffect(() => {
		if (!open) return;
		const root = document.documentElement;
		const prev = root.style.overflow;
		root.style.overflow = 'hidden';
		return () => {
			root.style.overflow = prev;
		};
	}, [open]);

	if (!open) return null;

	return (
		<div className="auth-gate-overlay">
			<div
				className="auth-gate"
				role="dialog"
				aria-modal="true"
				aria-labelledby="auth-gate-title">
				<p className="auth-gate__eyebrow">Members only</p>
				<h2 className="auth-gate__title" id="auth-gate-title">
					Sign in to KBVE
				</h2>
				<p className="auth-gate__lede">
					This page is for registered users. Sign in to view your
					wallet, credits, and referrals.
				</p>

				<ReactEmailSignIn />

				<div className="bento-divider">
					<span>or sign in with</span>
				</div>

				<ReactAuthLogin />

				<p className="auth-gate__foot">
					New to KBVE? <a href="/register/">Create an account</a>
				</p>
			</div>

			<style>{`
				.auth-gate-overlay {
					position: fixed;
					inset: 0;
					z-index: 8000;
					display: grid;
					place-items: center;
					padding: 1rem;
					background: rgba(0, 0, 0, 0.55);
					-webkit-backdrop-filter: blur(6px);
					backdrop-filter: blur(6px);
				}
				.auth-gate {
					width: min(24rem, 100%);
					max-height: calc(100dvh - 2rem);
					overflow-y: auto;
					overscroll-behavior: contain;
					scrollbar-width: none;
					padding: 1.75rem 1.5rem 1.5rem;
					color: var(--sl-color-gray-2);
					background: color-mix(in srgb, var(--sl-color-black) 88%, transparent);
					border: 1px solid var(--bento-hairline-strong, rgba(255,255,255,0.1));
					border-radius: 1rem;
					box-shadow:
						0 0 0 1px color-mix(in srgb, var(--sl-color-accent-high) 25%, transparent),
						0 24px 60px rgba(0, 0, 0, 0.6);
					-webkit-backdrop-filter: blur(14px);
					backdrop-filter: blur(14px);
				}
				.auth-gate::-webkit-scrollbar { display: none; }
				@media (max-width: 480px) {
					.auth-gate {
						padding: 1.5rem 1.125rem 1.25rem;
					}
				}
				.auth-gate__eyebrow {
					margin: 0 0 0.4rem;
					font-size: 0.6875rem; font-weight: 600;
					letter-spacing: 0.1em; text-transform: uppercase;
					color: var(--sl-color-accent-high);
				}
				.auth-gate__title {
					margin: 0 0 0.35rem;
					font-size: 1.35rem; font-weight: 700; letter-spacing: -0.02em;
					color: var(--sl-color-white);
				}
				.auth-gate__lede {
					margin: 0 0 1.25rem;
					font-size: 0.85rem; line-height: 1.5;
					color: var(--sl-color-gray-3);
				}
				.auth-gate .bento-divider { margin: 1.1rem 0 0.85rem; }
				.auth-gate .auth-buttons { display: flex; flex-direction: column; gap: 0.5rem; }
				.auth-gate .auth-button {
					display: flex; align-items: center; justify-content: center; gap: 0.5rem;
					padding: 0.6rem 1rem; font-size: 0.85rem; font-weight: 600;
					color: white; border: none; border-radius: 9px; cursor: pointer;
					transition: background-color 140ms ease, opacity 140ms ease;
				}
				.auth-gate .auth-button:disabled { opacity: 0.6; cursor: wait; }
				.auth-gate .auth-button.google { background-color: #ffffff; color: #1f1f1f; box-shadow: inset 0 0 0 1px #747775; }
				.auth-gate .auth-button.google:hover:not(:disabled) { background-color: #f2f2f2; }
				.auth-gate .auth-button.github { background-color: #24292e; }
				.auth-gate .auth-button.github:hover:not(:disabled) { background-color: #2f363d; }
				.auth-gate .auth-button.twitch { background-color: #9146ff; }
				.auth-gate .auth-button.twitch:hover:not(:disabled) { background-color: #7d2ff2; }
				.auth-gate .auth-button.discord { background-color: #5865f2; }
				.auth-gate .auth-button.discord:hover:not(:disabled) { background-color: #4752c4; }
				.auth-gate .auth-icon { width: 16px; height: 16px; }
				.auth-gate__foot {
					margin: 1.1rem 0 0; text-align: center;
					font-size: 0.8rem; color: var(--sl-color-gray-3);
				}
				.auth-gate__foot a { color: var(--sl-color-accent-high); }
			`}</style>
		</div>
	);
}
