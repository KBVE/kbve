/**
 * Boots the nav's account widget for a visitor who has a session hint.
 *
 * Both imports are dynamic so the widget and the Supabase gateway are their own
 * chunks: a visitor with no hint requests neither, and the static "Sign In"
 * link the header rendered is the whole UI.
 */
export async function mountNavAuth(slot: HTMLElement): Promise<void> {
	const [{ mountNavAuth: mount }, { initSupa }] = await Promise.all([
		import('./nav-auth'),
		import('../../lib/supa'),
	]);

	mount(slot);
	initSupa().catch(() => {
		// The store keeps whatever it read locally; the widget renders that.
	});
}
