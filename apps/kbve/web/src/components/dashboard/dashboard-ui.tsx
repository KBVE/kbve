import { useEffect, useRef, type ReactNode } from 'react';
import { useStore } from '@nanostores/react';
import type { ReadableAtom } from 'nanostores';
import { Loader2, Shield, User, RefreshCw, ChevronRight } from 'lucide-react';
import { gateText, LOGIN_HREF, type GateCopy, type GateState } from './dashGate';
import './dashGate.css';

export const styles = {
	fullCenter: {
		display: 'flex',
		flexDirection: 'column',
		alignItems: 'center',
		justifyContent: 'center',
		minHeight: '40vh',
		textAlign: 'center',
	} as React.CSSProperties,

	iconBadge: (color: string) =>
		({
			width: 56,
			height: 56,
			borderRadius: 14,
			background: `${color}18`,
			display: 'flex',
			alignItems: 'center',
			justifyContent: 'center',
			marginBottom: '0.5rem',
		}) as React.CSSProperties,

	sectionBorder: {
		border: '1px solid var(--sl-color-gray-5, #262626)',
		borderRadius: 12,
		background: 'var(--sl-color-bg-nav, #111)',
		overflow: 'hidden' as const,
	},
};

type AuthState = 'loading' | 'authenticated' | 'unauthenticated' | 'forbidden';

const GATE_ICON = { loading: Loader2, checking: Loader2, unauthenticated: User, forbidden: Shield };

/** The React twin of DashGate.astro: same markup, same classes. */
export function DashGateView({ state, ...copy }: GateCopy & { state: GateState }) {
	const { title, text } = gateText(state, copy);
	const Icon = GATE_ICON[state];
	const spin = state === 'loading' || state === 'checking';
	return (
		<div className="dg not-content" role="status">
			<span className={spin ? 'dg__badge dg__badge--spin' : 'dg__badge'} aria-hidden="true">
				<Icon size={spin ? 28 : 24} />
			</span>
			{spin ? <p className="dg__text">{title}</p> : <h2 className="dg__title">{title}</h2>}
			{text && <p className="dg__text">{text}</p>}
			{state === 'unauthenticated' && (
				<a className="dg__btn" href={LOGIN_HREF}>
					Sign in
				</a>
			)}
		</div>
	);
}

interface AuthGateProps extends GateCopy {
	$authState: ReadableAtom<AuthState>;
	initAuth: () => void;
	fallback?: ReactNode;
	children: ReactNode;
}

/**
 * Renders loading, sign-in or forbidden without the child tree ever
 * mounting. `fallback` replaces the loading gate; pass `null` when the
 * page paints its own static skeleton.
 */
export function AuthGate({ $authState, initAuth, fallback, children, ...copy }: AuthGateProps) {
	const authState = useStore($authState);

	useEffect(() => {
		initAuth();
	}, [initAuth]);

	if (authState === 'authenticated') return <>{children}</>;
	if (authState === 'loading' && fallback !== undefined) return <>{fallback}</>;
	return <DashGateView state={authState} {...copy} />;
}

interface RefreshButtonProps {
	onClick: () => void;
	loading?: boolean;
	label?: string;
}

export function RefreshButton({
	onClick,
	loading = false,
	label = 'Refresh',
}: RefreshButtonProps) {
	return (
		<button
			onClick={onClick}
			disabled={loading}
			style={{
				display: 'flex',
				alignItems: 'center',
				gap: 6,
				padding: '0.4rem 0.8rem',
				borderRadius: 8,
				border: '1px solid var(--sl-color-gray-5, #30363d)',
				background: 'var(--sl-color-gray-6, #161b22)',
				color: 'var(--sl-color-text, #e6edf3)',
				cursor: loading ? 'not-allowed' : 'pointer',
				opacity: loading ? 0.6 : 1,
				fontSize: '0.8rem',
				fontWeight: 500,
				transition: 'opacity 0.15s',
			}}>
			<RefreshCw
				size={14}
				style={
					loading
						? { animation: 'spin 1s linear infinite' }
						: undefined
				}
			/>
			{label}
		</button>
	);
}

interface SectionProps {
	id: string;
	title: string;
	accentColor?: string;
	defaultOpen?: boolean;
	badge?: string;
	children: ReactNode;
}

const STORAGE_PREFIX = 'dash-section-';

/** Toggles the DOM node directly, so opening or closing never re-renders the children. */
export function Section({
	id,
	title,
	accentColor = '#8b5cf6',
	defaultOpen = true,
	badge,
	children,
}: SectionProps) {
	const contentRef = useRef<HTMLDivElement>(null);
	const chevronRef = useRef<SVGSVGElement>(null);
	const key = STORAGE_PREFIX + id;

	useEffect(() => {
		const saved = localStorage.getItem(key);
		const isOpen = saved !== null ? saved === '1' : defaultOpen;
		if (contentRef.current) {
			contentRef.current.style.display = isOpen ? '' : 'none';
		}
		if (chevronRef.current) {
			chevronRef.current.style.transform = isOpen
				? 'rotate(90deg)'
				: 'rotate(0deg)';
		}
	}, [key, defaultOpen]);

	const toggle = () => {
		const el = contentRef.current;
		const chev = chevronRef.current;
		if (!el) return;
		const opening = el.style.display === 'none';
		el.style.display = opening ? '' : 'none';
		if (chev) {
			chev.style.transform = opening ? 'rotate(90deg)' : 'rotate(0deg)';
		}
		localStorage.setItem(key, opening ? '1' : '0');
	};

	return (
		<div style={styles.sectionBorder}>
			<div
				onClick={toggle}
				role="button"
				tabIndex={0}
				onKeyDown={(e) => {
					if (e.key === 'Enter' || e.key === ' ') toggle();
				}}
				style={{
					display: 'flex',
					alignItems: 'center',
					gap: '0.5rem',
					padding: '0.75rem 1rem',
					cursor: 'pointer',
					userSelect: 'none',
					borderBottom: '1px solid var(--sl-color-gray-5, #262626)',
				}}>
				<ChevronRight
					ref={chevronRef}
					size={16}
					style={{
						color: 'var(--sl-color-gray-3, #8b949e)',
						transition: 'transform 0.15s ease',
						flexShrink: 0,
					}}
				/>
				<span
					style={{
						fontWeight: 600,
						fontSize: '0.95rem',
						color: 'var(--sl-color-text, #e6edf3)',
					}}>
					{title}
				</span>
				{badge && (
					<span
						style={{
							fontSize: '0.7rem',
							fontWeight: 600,
							padding: '2px 8px',
							borderRadius: 10,
							background: `${accentColor}22`,
							color: accentColor,
						}}>
						{badge}
					</span>
				)}
			</div>
			<div ref={contentRef} style={{ padding: '1rem' }}>
				{children}
			</div>
		</div>
	);
}

export function CachedBadge({ visible }: { visible: boolean }) {
	if (!visible) return null;
	return (
		<span
			style={{
				marginLeft: '0.75rem',
				padding: '2px 8px',
				borderRadius: 4,
				background: 'var(--sl-color-gray-6, #1c1c1c)',
				color: 'var(--sl-color-gray-3, #8b949e)',
				fontSize: '0.7rem',
				fontWeight: 500,
				textTransform: 'uppercase' as const,
				letterSpacing: '0.05em',
			}}>
			cached
		</span>
	);
}
