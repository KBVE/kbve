import { atom } from 'nanostores';

export const $activeTooltip = atom<string | null>(null);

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
