import { useEffect } from 'react';
import { createPortal } from 'react-dom';

export interface AccountSheetProps {
	visible: boolean;
	onClose: () => void;
	isAuth: boolean;
	/** Null for an account that is not staff. */
	viewAs: 'staff' | 'member' | null;
	onViewAs: (as: 'staff' | 'member') => void;
	displayName: string;
	avatarUrl?: string;
	onLogin: () => void;
	onLogout: () => void;
	onNavigate: (href: string) => void;
}

// The DOM twin of @kbve/rn's AccountSheet, same props and same actions, so the
// nav does not load react-native-web to open a menu. Profile points at the
// dashboard while the account page is an RN surface this site does not ship.
export function AccountSheet({
	visible,
	onClose,
	isAuth,
	viewAs,
	onViewAs,
	displayName,
	avatarUrl,
	onLogin,
	onLogout,
	onNavigate,
}: AccountSheetProps) {
	useEffect(() => {
		if (!visible) return;
		const onKey = (e: KeyboardEvent) => {
			if (e.key === 'Escape') onClose();
		};
		window.addEventListener('keydown', onKey);
		return () => window.removeEventListener('keydown', onKey);
	}, [visible, onClose]);

	if (!visible) return null;

	const go = (href: string) => () => {
		onNavigate(href);
		onClose();
	};

	return createPortal(
		<div className="kas-backdrop" onClick={onClose}>
			<div
				className="kas-sheet"
				role="dialog"
				aria-modal="true"
				aria-label="Account"
				onClick={(e) => e.stopPropagation()}>
				<div className="kas-head">
					<span className="kas-avatar" aria-hidden="true">
						{avatarUrl ? (
							<img src={avatarUrl} alt="" />
						) : (
							displayName.slice(0, 1).toUpperCase()
						)}
					</span>
					<span className="kas-meta">
						<span className="kas-name">{displayName}</span>
						<span
							className={
								isAuth ? 'kas-tone kas-tone--auth' : 'kas-tone'
							}>
							{isAuth ? 'Authenticated' : 'Guest'}
						</span>
					</span>
					<button
						type="button"
						className="kas-close"
						onClick={onClose}
						aria-label="Close menu">
						✕
					</button>
				</div>
				<hr className="kas-seam" />
				<div className="kas-actions">
					{isAuth ? (
						<>
							<button
								type="button"
								className="kas-btn"
								onClick={go('/dashboard/')}>
								Profile
							</button>
							{viewAs && (
								<button
									type="button"
									className="kas-btn"
									onClick={() =>
										onViewAs(viewAs === 'staff' ? 'member' : 'staff')
									}>
									{viewAs === 'staff'
										? 'View as a member'
										: 'Back to staff view'}
								</button>
							)}
							<button
								type="button"
								className="kas-btn kas-btn--danger"
								onClick={() => {
									onLogout();
									onClose();
								}}>
								Sign Out
							</button>
						</>
					) : (
						<>
							<button
								type="button"
								className="kas-btn kas-btn--primary"
								onClick={() => {
									onLogin();
									onClose();
								}}>
								Sign In
							</button>
							<button
								type="button"
								className="kas-btn"
								onClick={go('/auth/register')}>
								Create Account
							</button>
						</>
					)}
				</div>
			</div>
			<style>{SHEET_CSS}</style>
		</div>,
		document.body,
	);
}

const SHEET_CSS = `
.kas-backdrop {
	position: fixed;
	inset: 0;
	z-index: 60;
	display: flex;
	align-items: flex-end;
	justify-content: center;
	background: rgb(0 0 0 / 0.4);
}
.kas-sheet {
	width: 100%;
	max-width: 460px;
	padding: 6px 20px 28px;
	display: flex;
	flex-direction: column;
	gap: 18px;
	background: var(--sl-color-bg-nav, var(--sl-color-gray-6));
	color: var(--sl-color-white);
	border: 1px solid var(--bento-hairline-strong, var(--sl-color-gray-5));
	border-bottom: none;
	border-radius: 16px 16px 0 0;
}
.kas-head {
	display: flex;
	align-items: center;
	gap: 14px;
	padding-top: 14px;
}
.kas-avatar {
	width: 44px;
	height: 44px;
	flex: none;
	display: grid;
	place-items: center;
	overflow: hidden;
	border-radius: 50%;
	background: var(--sl-color-gray-5);
	font-weight: 600;
}
.kas-avatar img {
	width: 100%;
	height: 100%;
	object-fit: cover;
}
.kas-meta {
	flex: 1;
	min-width: 0;
	display: flex;
	flex-direction: column;
	gap: 2px;
}
.kas-name {
	font-weight: 600;
	overflow: hidden;
	text-overflow: ellipsis;
	white-space: nowrap;
}
.kas-tone {
	font-size: 0.8rem;
	color: var(--sl-color-orange);
}
.kas-tone--auth {
	color: var(--sl-color-green);
}
.kas-close {
	width: 36px;
	height: 36px;
	border-radius: 10px;
	border: 1px solid var(--sl-color-gray-5);
	background: transparent;
	color: inherit;
	cursor: pointer;
}
.kas-seam {
	margin: 0;
	border: none;
	height: 1px;
	background: var(--bento-hairline-strong, var(--sl-color-gray-5));
}
.kas-actions {
	display: flex;
	flex-direction: column;
	gap: 10px;
}
.kas-btn {
	width: 100%;
	padding: 10px 14px;
	border-radius: 10px;
	border: 1px solid var(--sl-color-gray-5);
	background: var(--sl-color-gray-6);
	color: inherit;
	font: inherit;
	cursor: pointer;
}
.kas-btn--primary {
	border-color: var(--sl-color-accent);
	background: var(--sl-color-accent);
	color: var(--sl-color-black);
}
.kas-btn--danger {
	background: transparent;
	color: var(--sl-color-red);
}
`;
