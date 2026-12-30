import { memo } from 'react';
import type { CSSProperties, HTMLAttributes } from 'react';
import { useTheme } from './ThemeProvider';

export type TextVariant =
	| 'display'
	| 'title'
	| 'subtitle'
	| 'body'
	| 'label'
	| 'caption';
export type TextTone =
	| 'default'
	| 'muted'
	| 'faint'
	| 'primary'
	| 'success'
	| 'danger'
	| 'warning';
export type TextWeight = 'regular' | 'medium' | 'bold';

export interface TextProps extends HTMLAttributes<HTMLSpanElement> {
	variant?: TextVariant;
	tone?: TextTone;
	weight?: TextWeight;
}

const VARIANT_WEIGHT: Record<TextVariant, TextWeight | undefined> = {
	display: 'bold',
	title: 'bold',
	subtitle: 'medium',
	body: undefined,
	label: 'medium',
	caption: undefined,
};

export const Text = memo(function Text({
	variant = 'body',
	tone = 'default',
	weight,
	style,
	...rest
}: TextProps) {
	const t = useTheme();
	const color = {
		default: t.color.text,
		muted: t.color.textMuted,
		faint: t.color.textFaint,
		primary: t.color.primary,
		success: t.color.success,
		danger: t.color.danger,
		warning: t.color.warning,
	}[tone];
	const w = weight ?? VARIANT_WEIGHT[variant];
	const base: CSSProperties = {
		margin: 0,
		color,
		fontSize: t.font[variant],
		fontWeight: w ? t.weight[w] : undefined,
		lineHeight: 'normal',
		whiteSpace: 'pre-wrap',
		overflowWrap: 'break-word',
	};
	return <span style={{ ...base, ...style }} {...rest} />;
});
