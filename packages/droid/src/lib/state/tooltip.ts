import { atom } from 'nanostores';

export const $activeTooltip = atom<string | null>(null);

// The event bus validates payloads with zod, which is most of what the
// droid barrel costs. Tooltips run on every page, so the bus is loaded on
// first use instead of in the page's static import closure. Emission is
// therefore async here; ui.ts keeps the synchronous variants for barrel users.
function emit(event: 'tooltip-opened' | 'tooltip-closed', id: string) {
	void import('../workers/events').then(({ DroidEvents }) =>
		DroidEvents.emit(event, { id }),
	);
}

export function openTooltip(id: string) {
	$activeTooltip.set(id);
	emit('tooltip-opened', id);
}

export function closeTooltip(id?: string) {
	if (id && $activeTooltip.get() !== id) return;
	const closedId = $activeTooltip.get();
	$activeTooltip.set(null);
	if (closedId) emit('tooltip-closed', closedId);
}
