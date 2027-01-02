import { RealmChatClient } from '../net/realm-chat-client';

export interface GameSession {
	access_token: string;
}

export interface SessionSource {
	getSession(): Promise<GameSession | null>;
}

export interface GameNetConfig {
	wsUrl: string;
	jwt: string;
	username: string;
}

export function usernameFromToken(token: string): string {
	try {
		const payload = token.split('.')[1];
		const json = atob(payload.replace(/-/g, '+').replace(/_/g, '/'));
		const claims = JSON.parse(json) as { kbve_username?: string };
		return claims.kbve_username ?? '';
	} catch {
		return '';
	}
}

export interface NetConfigOptions {
	source: SessionSource;
	resolveWsUrl: () => string;
}

export function createNetConfig(opts: NetConfigOptions) {
	let current: GameNetConfig | null = null;

	return {
		get(): GameNetConfig | null {
			return current;
		},
		set(cfg: GameNetConfig): void {
			current = cfg;
		},
		clear(): void {
			current = null;
		},
		async build(): Promise<GameNetConfig | null> {
			const session = await opts.source.getSession();
			const jwt = session?.access_token ?? '';
			if (!jwt) return null;
			current = {
				wsUrl: opts.resolveWsUrl(),
				jwt,
				username: usernameFromToken(jwt),
			};
			return current;
		},
	};
}

export type GameNetConfigStore = ReturnType<typeof createNetConfig>;

export function makeWsResolver(
	envValue: unknown,
	fallback: string,
): () => string {
	return () => {
		const env = typeof envValue === 'string' ? envValue : undefined;
		return env && env.length > 0 ? env : fallback;
	};
}

export interface ChatConfig {
	game: string;
	channel: string;
	resolveUrl: () => string;
}

export function createChatClient(
	chat: ChatConfig,
	jwt: string | null | undefined,
): RealmChatClient | null {
	if (!jwt) return null;
	return new RealmChatClient({
		url: chat.resolveUrl(),
		jwt,
		game: chat.game,
		channel: chat.channel,
		nick: usernameFromToken(jwt),
	});
}
