import { computed } from 'nanostores';
import { $auth } from '@kbve/droid/state/auth';
import { listen, scheduler } from './binder';
import { gameOpsView } from './gameOps';
import { homeService } from './homeService';

export type StaffGate = 'loading' | 'checking' | 'unauthenticated' | 'forbidden' | 'ready';

/** For a page with no data of its own to be refused: who is looking decides. */
export const $staffGate = computed(
	[homeService.$authState, homeService.$isStaff, $auth, homeService.$staffSettled],
	(authState, isStaff, auth, settled): StaffGate => {
		const view = gameOpsView(authState, isStaff, auth.tone, settled);
		return view === 'staff' ? 'ready' : view === 'denied' ? 'forbidden' : view;
	},
);

export function bindStaffGate(root: HTMLElement): () => void {
	const paint = () => {
		const gate = $staffGate.get();
		if (gate === 'unauthenticated' || gate === 'forbidden')
			document.documentElement.removeAttribute('data-staff-hint');
		root.dataset['sgView'] = gate;
	};
	const unlisten = listen([$staffGate], scheduler(paint));
	paint();
	void homeService.initAuth();
	return unlisten;
}
