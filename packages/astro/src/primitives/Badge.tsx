import { memo } from 'react';
import { useTheme } from './ThemeProvider';
import { Text } from './Text';

export type BadgeTone = 'neutral' | 'primary' | 'success' | 'danger' | 'warning';

export interface BadgeProps {
	label: string;
	tone?: BadgeTone;
}

const TINT = { success: '#0e2a1a', danger: '#2a0e12', warning: '#2a210e' };

export const Badge = memo(function Badge({
	label,
	tone = 'neutral',
}: BadgeProps) {
	const t = useTheme();
	const background = {
		neutral: t.color.surfaceAlt,
		primary: t.color.primary,
		...TINT,
	}[tone];
	const color = {
		neutral: t.color.textMuted,
		primary: t.color.onPrimary,
		success: t.color.success,
		danger: t.color.danger,
		warning: t.color.warning,
	}[tone];
	return (
		<span
			style={{
				display: 'inline-flex',
				alignSelf: 'flex-start',
				flexShrink: 0,
				padding: `2px ${t.space.sm}px`,
				borderRadius: t.radius.pill,
				background,
			}}>
			<Text variant="caption" weight="medium" style={{ color, whiteSpace: 'nowrap' }}>
				{label}
			</Text>
		</span>
	);
});
