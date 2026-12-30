/** Every sign-in provider the auth server offers; a site renders from this list. */
export const PROVIDERS = {
	google: { label: 'Google', background: '#ffffff', foreground: '#1f1f1f', edge: '#747775' },
	github: { label: 'GitHub', background: '#24292e', foreground: '#ffffff' },
	discord: { label: 'Discord', background: '#5865f2', foreground: '#ffffff' },
	twitch: { label: 'Twitch', background: '#9146ff', foreground: '#ffffff' },
} as const satisfies Record<string, { label: string; background: string; foreground: string; edge?: string }>;

export type OAuthProvider = keyof typeof PROVIDERS;

export const ALL_PROVIDERS = Object.keys(PROVIDERS) as OAuthProvider[];

export const isOAuthProvider = (value: unknown): value is OAuthProvider =>
	typeof value === 'string' && Object.hasOwn(PROVIDERS, value);
