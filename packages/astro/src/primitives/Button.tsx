import { memo, useState } from 'react';
import type { ButtonHTMLAttributes, CSSProperties, ReactNode } from 'react';
import { useTheme } from './ThemeProvider';
import { Text } from './Text';

export type ButtonVariant =
	| 'primary'
	| 'secondary'
	| 'outline'
	| 'ghost'
	| 'danger'
	| 'danger-ghost';

export interface ButtonProps
	extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'title'> {
	title?: ReactNode;
	variant?: ButtonVariant;
	loading?: boolean;
	/** Native hover tooltip (DOM `title`). */
	tooltip?: string;
	icon?: ReactNode;
}

const HOVER_TINT = 'rgba(127,127,127,0.10)';

export const Button = memo(function Button({
	title,
	children,
	variant = 'primary',
	disabled = false,
	loading = false,
	tooltip,
	icon,
	type = 'button',
	style,
	...rest
}: ButtonProps) {
	const t = useTheme();
	const inactive = disabled || loading;
	const [hovered, setHovered] = useState(false);
	const [pressed, setPressed] = useState(false);

	const fill: CSSProperties = {
		primary: {
			background: t.color.primary,
			borderColor: 'rgba(255,255,255,0.22)',
		},
		secondary: {
			background: t.color.surfaceAlt,
			borderColor: t.color.border,
		},
		outline: { background: 'transparent', borderColor: t.color.border },
		ghost: { background: 'transparent', borderColor: 'transparent' },
		danger: {
			background: t.color.danger,
			borderColor: 'rgba(255,255,255,0.22)',
		},
		'danger-ghost': {
			background: 'transparent',
			borderColor: t.color.border,
		},
	}[variant];

	const hover: CSSProperties | null =
		hovered && !inactive
			? {
					primary: { borderColor: 'rgba(255,255,255,0.5)' },
					secondary: { borderColor: t.color.primary },
					outline: {
						borderColor: t.color.primary,
						background: HOVER_TINT,
					},
					ghost: { background: HOVER_TINT },
					danger: { borderColor: 'rgba(255,255,255,0.5)' },
					'danger-ghost': {
						borderColor: t.color.danger,
						background: 'rgba(239,68,68,0.10)',
					},
				}[variant]
			: null;

	const color = {
		primary: t.color.onPrimary,
		secondary: t.color.text,
		outline: t.color.text,
		ghost: t.color.textMuted,
		danger: '#fff',
		'danger-ghost': t.color.danger,
	}[variant];

	return (
		<button
			type={type}
			disabled={inactive}
			aria-busy={loading || undefined}
			title={tooltip}
			onPointerEnter={() => setHovered(true)}
			onPointerLeave={() => {
				setHovered(false);
				setPressed(false);
			}}
			onPointerDown={() => setPressed(true)}
			onPointerUp={() => setPressed(false)}
			style={{
				display: 'inline-flex',
				alignItems: 'center',
				justifyContent: 'center',
				gap: t.space.sm,
				padding: `${t.space.md}px ${t.space.lg}px`,
				borderRadius: t.radius.md,
				borderWidth: 1,
				borderStyle: 'solid',
				cursor: inactive ? 'default' : 'pointer',
				font: 'inherit',
				opacity: inactive ? 0.4 : 1,
				transform: pressed && !inactive ? 'scale(0.95)' : 'scale(1)',
				transition:
					'transform 120ms ease-out, background-color 120ms, border-color 120ms',
				...fill,
				...hover,
				...style,
			}}
			{...rest}>
			{loading ? (
				<Spinner color={color} />
			) : (
				<>
					{icon}
					<Text
						variant="label"
						style={{ color, textShadow: '0 1px 2px rgba(0,0,0,0.35)' }}>
						{children ?? title}
					</Text>
				</>
			)}
		</button>
	);
});

function Spinner({ color }: { color: string }) {
	return (
		<svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true">
			<circle
				cx="12"
				cy="12"
				r="9"
				fill="none"
				stroke={color}
				strokeWidth="3"
				strokeLinecap="round"
				strokeDasharray="42 100">
				<animateTransform
					attributeName="transform"
					type="rotate"
					from="0 12 12"
					to="360 12 12"
					dur="0.8s"
					repeatCount="indefinite"
				/>
			</circle>
		</svg>
	);
}
