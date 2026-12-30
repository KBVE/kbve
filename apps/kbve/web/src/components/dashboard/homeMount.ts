import { setViewAs } from '@/lib/viewAs';
import { bindOnLoad } from './binder';
import { bindAlertsStrip } from './alertsBind';
import {
	bindHomeAuth,
	bindMine,
	bindServiceCards,
	bindStatusBanner,
	bindViewAs,
} from './homeBind';

// Reached only through a dynamic import from an Astro <script>: homeService
// pulls in browser-only auth code that must not enter the server build.
bindOnLoad('#dashboard-home-body', bindHomeAuth);
bindOnLoad('[data-home-view-as]', (button) =>
	bindViewAs(button as HTMLButtonElement, setViewAs),
);
bindOnLoad('[data-home-mine]', bindMine);
bindOnLoad('[data-home-alerts]', bindAlertsStrip);
bindOnLoad('[data-home-cards]', bindServiceCards);
// The refresh button ships `disabled` and the binder enables it, so a click
// before the bind cannot be swallowed by a control that looks ready.
bindOnLoad('[data-home-banner]', (root) =>
	bindStatusBanner(root, {
		title: document.getElementById('dashboard-home-title'),
		subtitle: document.getElementById('dashboard-home-subtitle'),
	}),
);
