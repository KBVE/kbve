import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useStore } from '@nanostores/react';
import {
	$auth,
	addToast,
	useAuthBridge,
	PROVIDERS,
	PROVIDER_ICONS,
} from '@kbve/astro';
import { ALL_PROVIDERS } from '@kbve/astro';
import type { OAuthProvider } from '@kbve/astro';
import {
	$profileCache,
	PROFILE_CACHE_TTL_MS,
	fetchAndCacheProfile,
} from '@kbve/droid';
import { LogOut, User, X } from 'lucide-react';
import { authBridge } from '../../lib/supa';
import { USER_MENU_ITEMS } from '../../lib/nav';
import { registerSignIn } from '../../lib/navAuth';
import { rememberReturn } from '../../lib/auth/returnTo';

const SIGN_IN_ORDER: OAuthProvider[] = [
	'discord',
	...ALL_PROVIDERS.filter((id) => id !== 'discord'),
];

const ICON_SIZE = 16;

/**
 * Everything in the header that needs React: the avatar, its menu, and the
 * sign-in modal. The links, the active state, the tooltips and the mobile
 * drawer are markup and CSS in NavBar.astro, and work without this file.
 */
export default function NavAuth({ slot }: { slot: HTMLElement }) {
	const auth = useStore($auth);
	const { signInWithOAuth, loading: busy } = useAuthBridge(authBridge);

	const [menuOpen, setMenuOpen] = useState(false);
	const [signInOpen, setSignInOpen] = useState(false);
	const [menuPos, setMenuPos] = useState({ top: 0, right: 0 });
	const menuRef = useRef<HTMLDivElement>(null);

	// The click that loaded this island is the one that should open the modal,
	// and it happened before React was here to see it. The loader holds that
	// intent and hands it over on registration.
	useEffect(() => {
		registerSignIn(() => {
			if ($auth.get().tone !== 'auth') setSignInOpen(true);
		});
	}, []);

	// $auth carries the kbve.com username only once something fetches the
	// profile; the cached one paints at once and a stale one is refreshed.
	useEffect(() => {
		if (auth.tone !== 'auth' || !auth.id) return;
		const id = auth.id;
		const claim = (username: unknown) => {
			if (typeof username !== 'string' || !username) return;
			if ($auth.get().id === id && $auth.get().username !== username) {
				$auth.setKey('username', username);
			}
		};
		const entry = $profileCache.get();
		const cached = entry?.user_id === id ? entry : null;
		claim(cached?.profile.username);
		if (cached && Date.now() - cached.cached_at < PROFILE_CACHE_TTL_MS)
			return;

		let live = true;
		void authBridge
			.getSession()
			.then((session) =>
				session?.access_token
					? fetchAndCacheProfile({ token: session.access_token })
					: null,
			)
			.then((profile) => {
				if (live && profile?.user_id === id) claim(profile.username);
			})
			.catch(() => {});
		return () => {
			live = false;
		};
	}, [auth.tone, auth.id]);

	useEffect(() => {
		if (!menuOpen) return;
		const away = (event: MouseEvent) => {
			if (!menuRef.current?.contains(event.target as Node)) {
				setMenuOpen(false);
			}
		};
		// A menu anchored to the button by fixed coordinates follows nothing, so
		// it closes rather than drifting away from what it belongs to.
		const close = () => setMenuOpen(false);
		document.addEventListener('pointerdown', away);
		window.addEventListener('scroll', close, { passive: true });
		window.addEventListener('resize', close);
		return () => {
			document.removeEventListener('pointerdown', away);
			window.removeEventListener('scroll', close);
			window.removeEventListener('resize', close);
		};
	}, [menuOpen]);

	const toggleMenu = useCallback(() => {
		const rect = slot.getBoundingClientRect();
		setMenuPos({
			top: rect.bottom + 8,
			right: window.innerWidth - rect.right,
		});
		setMenuOpen((open) => !open);
	}, [slot]);

	const handleOAuth = useCallback(
		async (provider: OAuthProvider) => {
			try {
				rememberReturn();
				await signInWithOAuth(provider);
				setSignInOpen(false);
				addToast({
					id: `auth-ok-${Date.now()}`,
					message: 'Signed in successfully!',
					severity: 'success',
					duration: 4000,
				});
			} catch {
				// useAuthBridge tracks the error; auth.error renders it below.
			}
		},
		[signInWithOAuth],
	);

	const signedIn = auth.tone === 'auth';
	const label = auth.username || auth.name;
	const drawerSlot = document.getElementById('nav-auth-drawer');

	return (
		<>
			{signedIn &&
				createPortal(
					<button
						type="button"
						onClick={toggleMenu}
						className="nb-avatar-btn"
						aria-label={label ? undefined : 'User menu'}
						aria-expanded={menuOpen}
						aria-haspopup="true"
						data-auth-avatar="">
						{auth.avatar ? (
							<img
								src={auth.avatar}
								alt=""
								width={28}
								height={28}
								className="nb-avatar-ring"
							/>
						) : (
							<User size={ICON_SIZE} className="nb-text-accent" />
						)}
						{label && (
							<span className="nav-user-name">{label}</span>
						)}
					</button>,
					slot,
				)}

			{/* The drawer is the only nav a phone has, so the account lives there
			    too -- before this a signed-in phone had a "Sign in" that did
			    nothing and no way to its profile or out. */}
			{signedIn &&
				drawerSlot &&
				createPortal(
					<div data-auth-drawer="">
						<div className="nb-drawer-who">
							{auth.avatar ? (
								<img
									src={auth.avatar}
									alt=""
									width={28}
									height={28}
									className="w-7 h-7 rounded-full nb-avatar-ring"
								/>
							) : (
								<User
									size={ICON_SIZE}
									className="nb-text-accent"
								/>
							)}
							<span className="truncate">{label}</span>
						</div>
						{USER_MENU_ITEMS.map((item) => (
							<a
								key={item.href}
								href={item.href}
								className="nb-drawer-item">
								{item.label}
							</a>
						))}
						<a
							href="/auth/logout"
							className="nb-drawer-item nb-drawer-logout">
							<LogOut size={ICON_SIZE} />
							Sign Out
						</a>
					</div>,
					drawerSlot,
				)}

			{menuOpen &&
				signedIn &&
				createPortal(
					<div
						ref={menuRef}
						className="not-content fixed w-52 rounded-xl py-3 z-50 nb-user-menu"
						style={{ top: menuPos.top, right: menuPos.right }}
						role="menu">
						<div className="flex items-center gap-2.5 px-3 pb-2.5 mb-1">
							{auth.avatar ? (
								<img
									src={auth.avatar}
									alt={auth.name}
									width={32}
									height={32}
									className="w-8 h-8 rounded-full nb-avatar-ring"
								/>
							) : (
								<div className="w-8 h-8 rounded-full flex items-center justify-center nb-avatar-fallback">
									<User
										size={18}
										className="nb-text-accent"
									/>
								</div>
							)}
							<div className="min-w-0">
								<div className="text-sm font-semibold truncate nb-text">
									{label}
								</div>
								<div className="text-xs truncate nb-menu-status">
									Online
								</div>
							</div>
						</div>

						<div className="nb-menu-divider" />

						<div className="flex flex-col gap-1 px-2.5 pt-2">
							{USER_MENU_ITEMS.map((item) => (
								<a
									key={item.href}
									href={item.href}
									className="nb-menu-item"
									role="menuitem">
									{item.label}
								</a>
							))}
						</div>

						<div className="mx-2.5 my-1.5 nb-menu-divider" />

						<div className="flex flex-col gap-1 px-2.5">
							<a
								href="/auth/logout"
								className="nb-menu-item-logout"
								role="menuitem">
								<LogOut size={ICON_SIZE} />
								Sign Out
							</a>
						</div>
					</div>,
					document.body,
				)}

			{signInOpen &&
				createPortal(
					<div
						className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-sm p-4"
						role="dialog"
						aria-modal="true"
						aria-label="Sign in"
						onClick={(event) => {
							if (event.target === event.currentTarget && !busy)
								setSignInOpen(false);
						}}>
						<div className="w-full max-w-sm rounded-xl shadow-2xl p-5 nb-surface">
							<div className="flex items-center justify-between mb-4">
								<h2 className="text-base font-semibold nb-text">
									Sign in to Discord.sh
								</h2>
								<button
									className="inline-flex items-center justify-center w-8 h-8 rounded-md transition-colors nb-muted"
									onClick={() =>
										!busy && setSignInOpen(false)
									}
									aria-label="Close">
									<X size={ICON_SIZE} />
								</button>
							</div>

							{auth.error && (
								<div className="nb-auth-error">
									{auth.error}
								</div>
							)}

							<div className="flex flex-col gap-2">
								{SIGN_IN_ORDER.map((id) => {
									const Icon = PROVIDER_ICONS[id];
									return (
										<button
											key={id}
											type="button"
											onClick={() => handleOAuth(id)}
											disabled={busy}
											className={`nb-oauth-btn nb-oauth-${id}`}>
											<Icon
												className="w-5 h-5"
												aria-hidden="true"
											/>
											Continue with {PROVIDERS[id].label}
										</button>
									);
								})}
							</div>

							<p className="mt-4 text-[11px] text-center nb-muted">
								Your session syncs automatically across all
								tabs.
							</p>
						</div>
					</div>,
					document.body,
				)}
		</>
	);
}
