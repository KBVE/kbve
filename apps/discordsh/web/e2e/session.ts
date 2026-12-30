import type { Page } from '@playwright/test';

/** A session seeded where supabase-js keeps it, so the site reads as signed in. */
export async function signIn(page: Page) {
	await page.goto('/404');
	await page.evaluate(
		() =>
			new Promise<void>((resolve, reject) => {
				// Dexie's version 1 is IndexedDB's 10.
				const open = indexedDB.open('sb-auth-v2', 10);
				open.onupgradeneeded = () =>
					open.result.createObjectStore('kv', { keyPath: 'key' });
				open.onerror = () => reject(open.error);
				open.onsuccess = () => {
					const tx = open.result.transaction('kv', 'readwrite');
					tx.objectStore('kv').put({
						key: 'sb-supabase-auth-token',
						value: JSON.stringify({
							access_token: 'e30.eyJzdWIiOiJ1MSJ9.sig',
							refresh_token: 'r',
							token_type: 'bearer',
							expires_in: 3600,
							expires_at: 4_102_444_800,
							user: { id: 'u1', aud: 'authenticated' },
						}),
					});
					tx.oncomplete = () => resolve();
					tx.onerror = () => reject(tx.error);
				};
			}),
	);
}

/** The form that lists by invite, one step past the server picker. */
export async function openPasteForm(page: Page) {
	await page.goto('/servers/submit/');
	await page
		.getByRole('button', { name: /List with an invite link/ })
		.click();
}
