import { memo } from 'react';
import type { CSSProperties, HTMLAttributes } from 'react';
import { useTheme } from './ThemeProvider';
import type { Space } from './theme';

export interface StackProps extends HTMLAttributes<HTMLDivElement> {
	direction?: 'row' | 'column';
	gap?: Space;
	align?: CSSProperties['alignItems'];
	justify?: CSSProperties['justifyContent'];
	wrap?: boolean;
}

export const Stack = memo(function Stack({
	direction = 'column',
	gap = 'md',
	align,
	justify,
	wrap = false,
	style,
	...rest
}: StackProps) {
	const t = useTheme();
	return (
		<div
			style={{
				display: 'flex',
				flexDirection: direction,
				gap: t.space[gap],
				alignItems: align,
				justifyContent: justify,
				flexWrap: wrap ? 'wrap' : 'nowrap',
				minWidth: 0,
				...style,
			}}
			{...rest}
		/>
	);
});
