export type Direction = 'auto' | 'top' | 'bottom';
export type Align = 'center' | 'start' | 'end';
export type Size = 'sm' | 'md' | 'lg';

export function resolveDirection(
	rootEl: HTMLElement,
	panelEl: HTMLElement,
	preference: Direction,
): 'top' | 'bottom' {
	if (preference !== 'auto') return preference as 'top' | 'bottom';

	const root = rootEl.getBoundingClientRect();
	const panel = panelEl.getBoundingClientRect();
	const buffer = 16;
	const spaceBelow = window.innerHeight - root.bottom;
	const spaceAbove = root.top;

	return spaceBelow < panel.height + buffer &&
		spaceAbove > panel.height + buffer
		? 'top'
		: 'bottom';
}

const EDGE = 8;

export function nudgeInside(
	left: number,
	right: number,
	screenWidth: number,
): number {
	const pull = Math.min(screenWidth - EDGE - right, 0);
	return Math.round(left + pull < EDGE ? EDGE - left : pull);
}

export function prefersReducedMotion(): boolean {
	return (
		globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches ??
		false
	);
}
