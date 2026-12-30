import { atom } from 'nanostores';
import type { Profile } from '../../profile/data';
import type { ProfileTarget } from '../../profile/card';

export * from '../../profile/data';
export type ChatProfile = Profile;

export type OpenProfile = ProfileTarget;

export const $openProfile = atom<OpenProfile | null>(null);

export function openProfile(nick: string, platform?: string): void {
	if (!nick) return;
	$openProfile.set({ name: nick, ...(platform ? { platform } : {}) });
}

export function closeProfile(): void {
	$openProfile.set(null);
}

// Read by the composer, which owns its own draft; `at` makes a second mention
// of the same nick a fresh value so the subscriber still fires.
export const $mention = atom<{ nick: string; at: number } | null>(null);

export function mention(nick: string): void {
	$mention.set({ nick, at: Date.now() });
}
