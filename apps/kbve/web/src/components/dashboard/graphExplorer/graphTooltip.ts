import { $activeTooltip } from '@kbve/droid/state/tooltip';
import {
	hideTip,
	positionTip,
	showTip,
	tipBody,
} from '@kbve/astro/tooltip/tip';
import type { HoverInfo } from './TieredGraphScene';

let id = '';
let parts: [HTMLElement, HTMLElement, HTMLElement] | null = null;

function setText(el: HTMLElement, text: string) {
	if (el.textContent !== text) el.textContent = text;
}

/**
 * Written straight to the shared tip: pointer moves arrive faster than
 * frames, and through state each one re-rendered the explorer and the
 * whole scene.
 */
export function writeTooltip(h: HoverInfo | null) {
	if (!h) {
		if (id) hideTip(id);
		id = '';
		parts = null;
		return;
	}
	const at = { x: h.x, y: h.y };
	if (!id || $activeTooltip.get() !== id) {
		id = showTip(at, null, 'bottom', 'mgx-tip');
		const kind = document.createElement('span');
		const label = document.createElement('span');
		label.className = 'mgx__tip-label';
		const sub = document.createElement('span');
		sub.className = 'mgx__tip-sub';
		tipBody().replaceChildren(kind, label, sub);
		parts = [kind, label, sub];
	}
	const [kind, label, sub] = parts!;
	const kindClass = `mgx__kind mgx__kind--${h.kind}`;
	if (kind.className !== kindClass) kind.className = kindClass;
	setText(kind, h.kind);
	setText(label, h.label);
	setText(sub, h.sub);
	positionTip(at, 'bottom');
}
