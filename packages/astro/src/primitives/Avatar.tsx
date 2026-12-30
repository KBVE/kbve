import { memo } from 'react';
import type { CSSProperties } from 'react';
import { useTheme } from './ThemeProvider';
import { Text } from './Text';

export interface AvatarProps {
	name?: string;
	uri?: string | null;
	src?: string | null;
	alt?: string;
	size?: number;
	style?: CSSProperties;
}

export function initials(name: string): string {
	const parts = name.trim().split(/\s+/).filter(Boolean);
	if (parts.length === 0) return '?';
	if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
	return (parts[0][0] + parts[parts.length - 1][0]).toUpperCase();
}

export const Avatar = memo(function Avatar({
	name,
	uri,
	src,
	alt,
	size = 40,
	style,
}: AvatarProps) {
	const t = useTheme();
	const source = uri ?? src;
	const label = name ?? alt ?? '';
	const base: CSSProperties = {
		width: size,
		height: size,
		flexShrink: 0,
		borderRadius: '50%',
		border: `1px solid ${t.color.border}`,
		background: t.color.surfaceAlt,
		boxSizing: 'border-box',
	};

	if (source) {
		return (
			<img
				src={source}
				alt={label}
				style={{ ...base, objectFit: 'cover', ...style }}
			/>
		);
	}

	return (
		<div
			role="img"
			aria-label={label || undefined}
			style={{
				...base,
				display: 'flex',
				alignItems: 'center',
				justifyContent: 'center',
				...style,
			}}>
			<Text variant="label" style={{ fontSize: size * 0.4 }}>
				{initials(label)}
			</Text>
		</div>
	);
});
