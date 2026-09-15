import { atom } from 'nanostores';
import { resetCore } from '@kbve/astro/components/chat';

export * from '@kbve/astro/components/chat';

// Embed-only auth/session atoms. The main-app chat tree keeps its avatar in
// components/chat/auth.ts; the embed surfaces it directly off the store.
export const $canSend = atom<boolean>(false);
export const $avatarUrl = atom<string>('');

export function resetState(): void {
	resetCore();
	$canSend.set(false);
	$avatarUrl.set('');
}
