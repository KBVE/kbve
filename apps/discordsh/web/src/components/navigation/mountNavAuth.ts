import { createRoot } from 'react-dom/client';
import { createElement } from 'react';
import NavAuth from './NavAuth';
import { initSupa } from '../../lib/supa';

/**
 * Mounts the auth island beside the header's login glyph. Imported dynamically
 * by lib/navAuth.ts, which is what keeps React out of a page nobody signs in
 * on.
 */
export function mountNavAuth(): void {
	const slot = document.getElementById('nav-auth-desktop');
	if (!slot) return;

	// Supabase boots with the island rather than with the page: it was the
	// heaviest thing in the header's critical path and it is only needed once
	// there is a session to ask about.
	void initSupa().catch(() => {});

	createRoot(document.createElement('div')).render(
		createElement(NavAuth, { slot }),
	);
}
