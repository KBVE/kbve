import { useEffect, useState, useCallback, useRef } from 'react';
import { createPortal } from 'react-dom';
import { useStore } from '@nanostores/react';
import {
	$auth,
	$currentPath,
	$drawerOpen,
	bootRouter,
	openDrawer,
	closeDrawer,
} from '@kbve/droid';
import { initSupa } from '../../lib/supa';
import { loginHref } from '../../lib/next';
import { forgetIfSignedOut } from '../../lib/signedOut';
import { getMailbox } from '../../lib/api';
import {
	Home,
	BookOpen,
	Inbox,
	LogIn,
	LogOut,
	X,
	User,
	UserCircle,
	ChevronDown,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

const ICON_SIZE = 16;

const cn = (...parts: Array<string | false | null | undefined>) => parts.filter(Boolean).join(' ');

interface NavItem {
	label: string;
	href: string;
	icon: LucideIcon;
}

const NAV_ITEMS: NavItem[] = [
	{ label: 'Home', href: '/', icon: Home },
	{ label: 'Docs', href: '/guides/getting-started', icon: BookOpen },
	{ label: 'Inbox', href: '/inbox', icon: Inbox },
];

const USER_MENU_ITEMS: NavItem[] = [
	{ label: 'Inbox', href: '/inbox', icon: Inbox },
	{ label: 'Your address', href: '/profile', icon: UserCircle },
];

/// The session knows the provider's display name; the username needs a round
/// trip to /mail/me. Remembering it paints the badge right on the next load.
const remembered = {
	get(): string | null {
		try {
			return localStorage.getItem('hm-username');
		} catch {
			return null;
		}
	},
	set(name: string | null) {
		try {
			if (name) localStorage.setItem('hm-username', name);
			else localStorage.removeItem('hm-username');
		} catch {
			// storage blocked; the badge waits for /mail/me
		}
	},
};

function rememberAvatar(url: string | null | undefined) {
	try {
		if (url) localStorage.setItem('hm-avatar', url);
		else localStorage.removeItem('hm-avatar');
	} catch {
		// storage blocked; the header shows a blank avatar first
	}
}

function isActive(href: string, path: string): boolean {
	if (href === '/') return path === '/' || path === '';
	return path.startsWith(href);
}

const styles = {
	surface: {
		backgroundColor: 'var(--color-paper)',
		color: 'var(--color-ink)',
		boxShadow: 'var(--shadow-card)',
	} as React.CSSProperties,

	activeLink: {
		backgroundColor: 'var(--color-paper-2)',
		color: 'var(--color-ink)',
	} as React.CSSProperties,

	avatarRing: {
		boxShadow: '0 0 0 1px var(--color-rule)',
	} as React.CSSProperties,

	userMenu: {
		background: 'var(--color-paper)',
		boxShadow: 'var(--shadow-card)',
	} as React.CSSProperties,

	scrim: {
		background: 'var(--color-scrim)',
	} as React.CSSProperties,

};

export default function ReactNavBar({
	currentPath: initialPath,
}: {
	currentPath?: string;
}) {
	const [mounted, setMounted] = useState(false);
	const [drawerVisible, setDrawerVisible] = useState(false);
	const [menuOpen, setMenuOpen] = useState(false);

	const menuRef = useRef<HTMLDivElement>(null);
	const avatarBtnRef = useRef<HTMLButtonElement>(null);
	const [menuPos, setMenuPos] = useState({ top: 0, right: 0 });

	const auth = useStore($auth);
	const drawerOpen = useStore($drawerOpen);

	const currentPath = useStore($currentPath);
	const [address, setAddress] = useState<string | null>(null);
	const [knownUsername] = useState(() => remembered.get());

	useEffect(() => {
		if (auth.tone === 'anon') {
			remembered.set(null);
			forgetIfSignedOut().catch(() => {});
		}
		if (auth.tone === 'anon' || auth.tone === 'auth') rememberAvatar(auth.tone === 'auth' ? auth.avatar : null);
	}, [auth.tone, auth.avatar]);

	useEffect(() => {
		if (auth.tone !== 'auth' || address) return;
		let live = true;
		getMailbox()
			.then((m) => {
				if (!live) return;
				setAddress(m.address);
				remembered.set(m.username);
				if (m.username && $auth.get().username !== m.username)
					$auth.set({ ...$auth.get(), username: m.username });
			})
			.catch(() => {});
		return () => {
			live = false;
		};
	}, [auth.tone, address]);

	useEffect(() => {
		setMounted(true);
	}, []);

	useEffect(() => {
		bootRouter(initialPath);
		initSupa().catch(() => {});
	}, []);

	useEffect(() => {
		if (drawerOpen) document.body.style.overflow = 'hidden';
		else document.body.style.overflow = '';
		return () => {
			document.body.style.overflow = '';
		};
	}, [drawerOpen]);

	useEffect(() => {
		if (!menuOpen) return;
		const handler = (e: MouseEvent) => {
			if (
				menuRef.current &&
				!menuRef.current.contains(e.target as Node)
			) {
				setMenuOpen(false);
			}
		};
		document.addEventListener('pointerdown', handler);
		return () => document.removeEventListener('pointerdown', handler);
	}, [menuOpen]);

	const doOpenDrawer = useCallback(() => {
		openDrawer();
		requestAnimationFrame(() =>
			requestAnimationFrame(() => setDrawerVisible(true)),
		);
	}, []);

	const doCloseDrawer = useCallback(() => {
		setDrawerVisible(false);
		setTimeout(() => closeDrawer(), 300);
	}, []);

	useEffect(() => {
		const hamburger = document.getElementById('nav-hamburger');
		if (!hamburger) return;
		const handler = () => doOpenDrawer();
		hamburger.addEventListener('click', handler);
		return () => hamburger.removeEventListener('click', handler);
	}, [doOpenDrawer]);

	if (!mounted) return null;

	const authDesktopEl = document.getElementById('nav-auth-desktop');

	const handle = auth.username || knownUsername || auth.name;
	const secondary = address ?? (auth.username ? `@${auth.username}` : null);

	const Avatar = ({ large }: { large?: boolean }) => {
		const cls = large ? 'w-8 h-8 rounded-full' : 'w-6 h-6 rounded-full';
		return auth.avatar ? (
			<img
				src={auth.avatar}
				alt=""
				className={cls}
				style={styles.avatarRing}
			/>
		) : (
			<div
				className={`${cls} flex items-center justify-center`}
				style={{
					backgroundColor: 'var(--color-paper-3)',
				}}
			>
				<User
					size={large ? 18 : ICON_SIZE}
					style={{
						color: 'var(--color-ink)',
					}}
				/>
			</div>
		);
	};

	const DesktopAuth = () => {
		if (auth.tone === 'loading') return null;

		return (
			<div
				data-auth-ready
				className="relative z-[1] flex min-w-0 items-center justify-end"
			>
				{auth.tone === 'auth' ? (
					<div className="group relative flex items-center">
						<button
							ref={avatarBtnRef}
							type="button"
							onClick={() => {
								if (!avatarBtnRef.current) return;
								const r =
									avatarBtnRef.current.getBoundingClientRect();
								setMenuPos({
									top: r.bottom + 8,
									right: window.innerWidth - r.right,
								});
								setMenuOpen((v) => !v);
							}}
							className="hm-nav-ctl hm-nav-account"
							aria-label={`Account menu for ${handle}`}
							aria-expanded={menuOpen}
							aria-haspopup="menu"
						>
							<Avatar />
							<span
								className="max-w-[5.5rem] truncate"
								style={{
									color: 'var(--color-ink)',
								}}
							>
								{handle}
							</span>
							<ChevronDown
								size={14}
								aria-hidden="true"
								className={cn(
									'transition-transform duration-150 motion-reduce:transition-none',
									menuOpen && 'rotate-180',
								)}
								style={{ color: 'var(--color-muted)' }}
							/>
						</button>
					</div>
				) : (
					<a
						href={loginHref(currentPath)}
						className="hm-nav-ctl"
						style={{ color: 'var(--color-ink)' }}
					>
						<LogIn size={16} aria-hidden="true" />
						Sign in
					</a>
				)}
			</div>
		);
	};

	const DrawerAuth = () => {
		if (auth.tone === 'loading') {
			return (
				<div className="flex items-center gap-2 px-4 py-3">
					<div
						className="w-7 h-7 rounded-full animate-pulse"
						style={{
							backgroundColor: 'var(--color-rule)',
						}}
					/>
				</div>
			);
		}

		if (auth.tone === 'auth') {
			return (
				<div className="flex items-center gap-2 px-4 py-3">
					<Avatar />
					<span className="min-w-0 grid">
						<span
							className="text-sm font-semibold truncate"
							style={{ color: 'var(--color-ink)' }}
						>
							{handle}
						</span>
						{secondary && (
							<span
								className="text-xs truncate"
								style={{ color: 'var(--color-muted)' }}
							>
								{auth.name && auth.name !== handle ? auth.name : secondary}
							</span>
						)}
					</span>
					<a
						href="/auth/logout"
						title="Sign out"
						className="inline-flex items-center gap-1 rounded-md text-sm ml-auto px-3 py-1.5 transition-colors duration-150 text-[var(--color-ink-2)] hover:text-[var(--color-error)] focus-visible:outline-2 focus-visible:outline-[var(--color-focus)] motion-reduce:transition-none"
					>
						<LogOut size={ICON_SIZE} />
						Sign out
					</a>
				</div>
			);
		}

		return (
			<a
				href={loginHref(currentPath)}
				className="flex items-center gap-1.5 w-full px-4 py-3 text-sm font-medium no-underline transition-colors duration-150 hover:bg-[var(--color-paper-2)] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--color-focus)] motion-reduce:transition-none"
				style={{
					color: 'var(--color-ink)',
				}}
			>
				<LogIn size={ICON_SIZE} />
				Sign in
			</a>
		);
	};

	return (
		<>
			{authDesktopEl && createPortal(<DesktopAuth />, authDesktopEl)}

			{/* Mobile drawer */}
			{drawerOpen &&
				createPortal(
					<div
						className={cn(
							'fixed inset-0 z-50 transition-opacity duration-300 motion-reduce:transition-none',
							drawerVisible ? 'opacity-100' : 'opacity-0',
						)}
						role="dialog"
						aria-modal="true"
						aria-label="Navigation menu"
					>
						<div
							className="absolute inset-0"
							style={styles.scrim}
							onClick={doCloseDrawer}
						/>

						<div
							className={cn(
								'absolute top-0 right-0 h-full w-72 flex flex-col transition-transform duration-300 ease-out motion-reduce:transition-none',
								drawerVisible
									? 'translate-x-0'
									: 'translate-x-full',
							)}
							style={styles.surface}
						>
							<div
								className="flex items-center justify-between px-4 py-3"
								style={{
									borderBottom: `1px solid var(--color-rule)`,
								}}
							>
								<span
									className="text-sm font-semibold"
									style={{
										color: 'var(--color-ink)',
									}}
								>
									Herbmail
								</span>
								<button
									type="button"
									onClick={doCloseDrawer}
									aria-label="Close menu"
									className="inline-flex items-center justify-center w-8 h-8 rounded-md transition-colors"
									style={{
										color: 'var(--color-muted)',
									}}
								>
									<X size={ICON_SIZE} />
								</button>
							</div>

							<nav className="flex-1 overflow-y-auto py-2">
								{NAV_ITEMS.map((item) => {
									const active = isActive(
										item.href,
										currentPath,
									);
									return (
										<a
											key={item.href}
											href={item.href}
											onClick={doCloseDrawer}
											className={cn(
												'flex items-center gap-3 px-4 py-3 text-sm font-medium transition-colors duration-150 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--color-focus)] motion-reduce:transition-none',
												!active &&
													'text-[var(--color-ink-2)] hover:text-[var(--color-ink)]',
											)}
											style={active ? styles.activeLink : undefined}
											aria-current={active ? 'page' : undefined}
										>
											<item.icon size={ICON_SIZE} />
											{item.label}
										</a>
									);
								})}
							</nav>

							<div
								style={{
									borderTop: `1px solid var(--color-rule)`,
								}}
								className="py-2"
							>
								<DrawerAuth />
							</div>
						</div>
					</div>,
					document.body,
				)}

			{/* User menu dropdown */}
			{menuOpen &&
				auth.tone === 'auth' &&
				createPortal(
					<div
						ref={menuRef}
						className="not-content fixed w-64 rounded-xl py-3 z-50"
						style={{
							...styles.userMenu,
							top: menuPos.top,
							right: menuPos.right,
						}}
						role="menu"
					>
						<div className="flex items-center gap-2.5 px-3 pb-2.5 mb-1">
							<Avatar large />
							<div className="min-w-0">
								<div
									className="text-sm font-semibold truncate"
									style={{
										color: 'var(--color-ink)',
									}}
								>
									{auth.name || handle}
								</div>
								{secondary && (
									<div
										className="text-xs truncate"
										style={{
											color: 'var(--color-muted)',
											fontFamily: 'var(--font-outlier)',
										}}
										title={secondary}
									>
										{secondary}
									</div>
								)}
							</div>
						</div>

						<div style={{ borderTop: '1px solid var(--color-rule)' }} />

						<div className="flex flex-col gap-1 px-2.5 pt-2">
							{USER_MENU_ITEMS.map((item) => (
								<a
									key={item.href}
									href={item.href}
									onClick={() => setMenuOpen(false)}
									className="flex items-center gap-2.5 px-2 py-1.5 rounded-md text-sm font-semibold no-underline transition-colors duration-200 ease-out hover:bg-[var(--color-paper-2)] focus-visible:outline-2 focus-visible:outline-[var(--color-focus)]"
									style={{ color: 'var(--color-ink)' }}
									role="menuitem"
								>
									<item.icon size={ICON_SIZE} />
									{item.label}
								</a>
							))}
						</div>

						<div
							className="mx-2.5 my-1.5"
							style={{ borderTop: '1px solid var(--color-rule)' }}
						/>

						<div className="flex flex-col gap-1 px-2.5">
							<a
								href="/auth/logout"
								className="flex items-center gap-2.5 px-2 py-1.5 rounded-md text-sm font-semibold no-underline transition-colors duration-200 ease-out hover:bg-[var(--color-paper-2)] hover:text-[var(--color-error)] focus-visible:outline-2 focus-visible:outline-[var(--color-focus)]"
								style={{ color: 'var(--color-ink)' }}
								role="menuitem"
							>
								<LogOut size={ICON_SIZE} />
								Sign out
							</a>
						</div>
					</div>,
					document.body,
				)}

		</>
	);
}
