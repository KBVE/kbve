import { memo, useState } from 'react';
import type { HTMLAttributes, KeyboardEvent } from 'react';
import { useTheme } from './ThemeProvider';

export interface PressableSurfaceProps extends HTMLAttributes<HTMLDivElement> {
	padded?: boolean;
	disabled?: boolean;
}

export const PressableSurface = memo(function PressableSurface({
	padded = true,
	disabled = false,
	style,
	onClick,
	onKeyDown,
	...rest
}: PressableSurfaceProps) {
	const t = useTheme();
	const [pressed, setPressed] = useState(false);
	const activate = (e: KeyboardEvent<HTMLDivElement>) => {
		onKeyDown?.(e);
		if (disabled || e.defaultPrevented) return;
		if (e.key === 'Enter' || e.key === ' ') {
			e.preventDefault();
			e.currentTarget.click();
		}
	};
	return (
		<div
			role="button"
			tabIndex={disabled ? -1 : 0}
			aria-disabled={disabled || undefined}
			onClick={disabled ? undefined : onClick}
			onKeyDown={activate}
			onPointerDown={() => setPressed(true)}
			onPointerUp={() => setPressed(false)}
			onPointerLeave={() => setPressed(false)}
			style={{
				display: 'flex',
				flexDirection: 'column',
				boxSizing: 'border-box',
				cursor: disabled ? 'default' : 'pointer',
				background: t.color.surface,
				borderRadius: t.radius.lg,
				border: `1px solid ${t.color.border}`,
				padding: padded ? t.space.lg : undefined,
				opacity: disabled ? 0.4 : pressed ? 0.7 : 1,
				...style,
			}}
			{...rest}
		/>
	);
});
