export const tokens = {
	color: {
		bg: 'var(--sl-color-black, #121312)',
		bgSubtle: 'color-mix(in srgb, var(--sl-color-white) 3%, transparent)',
		surface: 'var(--bento-cell-bg, var(--sl-color-black, #1b1814))',
		surfaceAlt: 'color-mix(in srgb, var(--sl-color-white) 4%, transparent)',
		border: 'var(--bento-hairline-strong, var(--sl-color-hairline, #3a2f1f))',
		primary: 'var(--sl-color-accent-high, #c9a56a)',
		primaryDeep: 'var(--sl-color-accent-high, #a67d43)',
		bronze: 'var(--sl-color-accent-low, #7a5a2e)',
		onPrimary: 'var(--sl-color-black, #1b1814)',
		text: 'var(--sl-color-white, #f5ecd8)',
		textMuted: 'var(--sl-color-gray-2, #b3a589)',
		textFaint: 'var(--sl-color-gray-3, #7d705a)',
		success: '#22c55e',
		danger: '#ef4444',
		warning: '#f59e0b',
	},
	gradient: {
		hero: ['#d4b072', '#a67d43', '#5c421f'],
		gold: ['#c9a56a', '#7a5a2e'],
		surface: ['#1b1814', '#121312'],
	},
	radius: { sm: 6, md: 8, lg: 10, xl: 16, pill: 999 },
	space: { xs: 4, sm: 8, md: 12, lg: 16, xl: 24, xxl: 32 },
	font: {
		caption: 12,
		label: 13,
		body: 15,
		subtitle: 18,
		title: 24,
		display: 32,
	},
	weight: { regular: 400, medium: 600, bold: 700 },
} as const;

type Widen<T> = T extends string
	? string
	: T extends number
		? number
		: T extends readonly unknown[]
			? readonly string[]
			: { [K in keyof T]: Widen<T[K]> };

export type Tokens = Widen<typeof tokens>;
export type Space = keyof Tokens['space'];

export interface ThemeOverride {
	color?: Partial<Tokens['color']>;
	gradient?: Partial<Tokens['gradient']>;
	radius?: Partial<Tokens['radius']>;
	space?: Partial<Tokens['space']>;
	font?: Partial<Tokens['font']>;
}

export function mergeTheme(override?: ThemeOverride): Tokens {
	if (!override) return tokens;
	return {
		color: { ...tokens.color, ...override.color },
		gradient: { ...tokens.gradient, ...override.gradient },
		radius: { ...tokens.radius, ...override.radius },
		space: { ...tokens.space, ...override.space },
		font: { ...tokens.font, ...override.font },
		weight: tokens.weight,
	};
}
