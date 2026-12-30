import { afterEach, describe, expect, it, vi } from 'vitest';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { createPortal } from 'react-dom';
import { $activeTooltip } from '@kbve/droid/state/tooltip';
import { bindTips, hideTip, hoverCard, place, showTip } from './tip';
import { TipCards, Tooltip, useTipAt } from './Tooltip';

const box = (left: number, top: number, width = 40, height = 20) => ({
	left,
	top,
	width,
	height,
});
const tip = () => document.getElementById('kb-tip') as HTMLElement;
const pointer = (type: string, target: Element, init: PointerEventInit = {}) =>
	target.dispatchEvent(new PointerEvent(type, { bubbles: true, ...init }));

afterEach(() => {
	hideTip();
	document.body.innerHTML = '';
});

describe('place', () => {
	it('centres above the anchor when there is room', () => {
		expect(place(box(500, 300), 100, 30, 'top', 1280, 800)).toEqual({
			side: 'top',
			left: 470,
			top: 262,
		});
	});

	it('flips below when the top would clip', () => {
		expect(place(box(500, 10), 100, 30, 'top', 1280, 800).side).toBe('bottom');
	});

	it('keeps the preferred side when neither fits, and clamps into the viewport', () => {
		const p = place(box(5, 5, 100, 790), 100, 30, 'left', 120, 800);
		expect(p.side).toBe('left');
		expect(p.left).toBe(8);
		expect(p.top).toBeGreaterThanOrEqual(8);
	});
});

describe('bindTips', () => {
	it('shows data-tip on hover and hides it on leave', () => {
		document.body.innerHTML =
			'<div id="r"><button data-tip="Deploy" data-tip-sub="3 pending">x</button><p id="o">o</p></div>';
		const off = bindTips(document.getElementById('r')!);
		const btn = document.querySelector('button')!;
		pointer('pointerover', btn);
		expect(tip().hidden).toBe(false);
		expect(tip().textContent).toBe('Deploy3 pending');
		expect(btn.getAttribute('aria-describedby')).toBe('kb-tip');
		pointer('pointerout', btn, { relatedTarget: document.getElementById('o') });
		expect(tip().hidden).toBe(true);
		expect(btn.hasAttribute('aria-describedby')).toBe(false);
		off();
	});

	it('opens on focus and closes on Escape', () => {
		document.body.innerHTML = '<button data-tip="Copy">x</button>';
		const off = bindTips(document);
		const btn = document.querySelector('button')!;
		btn.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
		expect(tip().hidden).toBe(false);
		btn.dispatchEvent(
			new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
		);
		expect(tip().hidden).toBe(true);
		off();
	});

	it('keeps one tip open on the page', () => {
		showTip({ x: 10, y: 10 }, { label: 'a' });
		const first = $activeTooltip.get();
		showTip({ x: 20, y: 20 }, { label: 'b' });
		expect($activeTooltip.get()).not.toBe(first);
		expect(document.querySelectorAll('.kb-tip')).toHaveLength(1);
		expect(tip().textContent).toBe('b');
	});
});

describe('Tooltip', () => {
	it('portals rich content into the shared tip and leaves when another opens', async () => {
		vi.useFakeTimers();
		const host = document.body.appendChild(document.createElement('div'));
		const root = createRoot(host);
		await act(async () => {
			root.render(
				<Tooltip content={<strong>Rich</strong>} delay={0}>
					<button>go</button>
				</Tooltip>,
			);
		});
		const btn = host.querySelector('button')!;
		await act(async () => {
			pointer('pointerover', btn);
			btn.dispatchEvent(new PointerEvent('pointerenter', { bubbles: false }));
			vi.runAllTimers();
		});
		expect(tip().querySelector('strong')?.textContent).toBe('Rich');
		await act(async () => {
			showTip({ x: 1, y: 1 }, { label: 'other' });
		});
		expect(tip().querySelector('strong')).toBeNull();
		await act(async () => root.unmount());
		vi.useRealTimers();
	});
});

describe('hoverCard', () => {
	it('opens on hover and focus, one at a time, and closes on Escape', () => {
		document.body.innerHTML =
			'<div id="a"><a href="#">a</a></div><div id="b"></div>';
		const a = document.getElementById('a')!;
		const b = document.getElementById('b')!;
		const seen: string[] = [];
		const offA = hoverCard(a, (o) => seen.push(`a${o}`));
		const offB = hoverCard(b, (o) => seen.push(`b${o}`));
		a.dispatchEvent(new PointerEvent('pointerenter'));
		b.dispatchEvent(new PointerEvent('pointerenter'));
		expect(seen).toEqual(['atrue', 'afalse', 'btrue']);
		b.dispatchEvent(new PointerEvent('pointerleave'));
		a.querySelector('a')!.dispatchEvent(
			new FocusEvent('focusin', { bubbles: true }),
		);
		a.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
		expect(seen.slice(3)).toEqual(['bfalse', 'atrue', 'afalse']);
		offA();
		offB();
	});
});

describe('TipCards', () => {
	it('draws a card for the hovered link and lets go when another tip opens', async () => {
		const host = document.body.appendChild(document.createElement('div'));
		host.innerHTML =
			'<section id="panel"><a data-item="Iron ingot" href="#">i</a></section><div id="app"></div>';
		const root = createRoot(document.getElementById('app')!);
		await act(async () => {
			root.render(
				<TipCards selector="[data-item]" root="#panel" className="item-card">
					{(t) => <b>{t.dataset.item}</b>}
				</TipCards>,
			);
		});
		const link = host.querySelector('a')!;
		await act(async () =>
			pointer('pointerover', link, { clientX: 5, clientY: 5 }),
		);
		expect(tip().classList.contains('item-card')).toBe(true);
		expect(tip().querySelector('b')?.textContent).toBe('Iron ingot');
		await act(async () => {
			showTip({ x: 1, y: 1 }, { label: 'other' });
		});
		expect(tip().querySelector('b')).toBeNull();
		expect(tip().classList.contains('item-card')).toBe(false);
		await act(async () => root.unmount());
	});
});

describe('useTipAt', () => {
	function Readout({ at }: { at: { x: number; y: number } | null }) {
		const host = useTipAt(at, 'right', 'chart-tip');
		return host ? createPortal(<i>{at?.x}</i>, host) : null;
	}

	it('follows the point it is given and closes on null', async () => {
		const el = document.body.appendChild(document.createElement('div'));
		const root = createRoot(el);
		await act(async () => root.render(<Readout at={{ x: 40, y: 50 }} />));
		expect(tip().classList.contains('chart-tip')).toBe(true);
		expect(tip().querySelector('i')?.textContent).toBe('40');
		await act(async () => root.render(<Readout at={{ x: 60, y: 50 }} />));
		expect(tip().querySelector('i')?.textContent).toBe('60');
		await act(async () => root.render(<Readout at={null} />));
		expect(tip().hidden).toBe(true);
		await act(async () => root.unmount());
	});
});
