import {
	$activeTooltip,
	closeTooltip,
	openTooltip,
} from '@kbve/droid/state/tooltip';
import './tip.css';

export type Side = 'top' | 'bottom' | 'left' | 'right';

export interface Box {
	left: number;
	top: number;
	width: number;
	height: number;
}

export interface TipContent {
	label: string;
	sub?: string;
}

const GAP = 8;
const EDGE = 8;

const OPPOSITE: Record<Side, Side> = {
	top: 'bottom',
	bottom: 'top',
	left: 'right',
	right: 'left',
};

function at(side: Side, a: Box, tw: number, th: number) {
	switch (side) {
		case 'top':
			return { left: a.left + a.width / 2 - tw / 2, top: a.top - th - GAP };
		case 'bottom':
			return {
				left: a.left + a.width / 2 - tw / 2,
				top: a.top + a.height + GAP,
			};
		case 'left':
			return { left: a.left - tw - GAP, top: a.top + a.height / 2 - th / 2 };
		case 'right':
			return {
				left: a.left + a.width + GAP,
				top: a.top + a.height / 2 - th / 2,
			};
	}
}

function fits(
	side: Side,
	p: { left: number; top: number },
	tw: number,
	th: number,
	vw: number,
	vh: number,
) {
	if (side === 'top') return p.top >= EDGE;
	if (side === 'bottom') return p.top + th <= vh - EDGE;
	if (side === 'left') return p.left >= EDGE;
	return p.left + tw <= vw - EDGE;
}

const clamp = (v: number, lo: number, hi: number) =>
	Math.max(lo, Math.min(v, Math.max(lo, hi)));

/** Viewport coordinates for a tip of tw×th beside anchor a, flipped when the preferred side would clip. */
export function place(
	a: Box,
	tw: number,
	th: number,
	side: Side,
	vw: number,
	vh: number,
) {
	let s = side;
	let p = at(s, a, tw, th);
	if (!fits(s, p, tw, th, vw, vh)) {
		const flip = at(OPPOSITE[s], a, tw, th);
		if (fits(OPPOSITE[s], flip, tw, th, vw, vh)) {
			s = OPPOSITE[s];
			p = flip;
		}
	}
	return {
		side: s,
		left: Math.round(clamp(p.left, EDGE, vw - tw - EDGE)),
		top: Math.round(clamp(p.top, EDGE, vh - th - EDGE)),
	};
}

export type Target = Element | { x: number; y: number };

let el: HTMLDivElement | null = null;
let labelEl: HTMLElement;
let subEl: HTMLElement;
let bodyEl: HTMLElement;
let owner: string | null = null;
let seq = 0;

function tipEl(): HTMLDivElement {
	if (el?.isConnected) return el;
	el = document.createElement('div');
	el.className = 'kb-tip';
	el.id = 'kb-tip';
	el.setAttribute('role', 'tooltip');
	el.hidden = true;
	labelEl = el.appendChild(document.createElement('div'));
	labelEl.className = 'kb-tip__label';
	subEl = el.appendChild(document.createElement('div'));
	subEl.className = 'kb-tip__sub';
	bodyEl = el.appendChild(document.createElement('div'));
	bodyEl.className = 'kb-tip__body';
	document.body.appendChild(el);
	// Another tip opening anywhere on the page closes this one.
	$activeTooltip.listen((id) => {
		if (owner && id !== owner) hideTip();
	});
	return el;
}

function anchorBox(t: Target): Box {
	if (t instanceof Element) {
		const r = t.getBoundingClientRect();
		return { left: r.left, top: r.top, width: r.width, height: r.height };
	}
	// A point is a zero-size anchor; the gap keeps the tip off the cursor.
	return { left: t.x, top: t.y, width: 0, height: 0 };
}

let lastAt: Target | null = null;
let lastSide: Side = 'top';

export function positionTip(t: Target, side: Side = 'top'): void {
	lastAt = t;
	lastSide = side;
	const tip = tipEl();
	const r = tip.getBoundingClientRect();
	const p = place(
		anchorBox(t),
		r.width,
		r.height,
		side,
		window.innerWidth,
		window.innerHeight,
	);
	tip.dataset.side = p.side;
	tip.style.transform = `translate(${p.left}px, ${p.top}px)`;
}

/**
 * Opens the page's one tip. `content` is text, or `null` when the caller fills
 * `tipBody()` itself (React portals, rich cards); `className` lets a card
 * style the shell. Returns the id to close with.
 */
export function showTip(
	t: Target,
	content: TipContent | null,
	side: Side = 'top',
	className = '',
): string {
	const tip = tipEl();
	tip.className = className ? `kb-tip ${className}` : 'kb-tip';
	labelEl.textContent = content?.label ?? '';
	subEl.textContent = content?.sub ?? '';
	labelEl.hidden = !content?.label;
	subEl.hidden = !content?.sub;
	bodyEl.hidden = content !== null;
	tip.hidden = false;
	owner = `kb-tip-${++seq}`;
	openTooltip(owner);
	positionTip(t, side);
	return owner;
}

export function hideTip(id?: string): void {
	if (!el || (id && id !== owner)) return;
	el.hidden = true;
	const was = owner;
	owner = null;
	if (was) closeTooltip(was);
}

/** Places the open tip again, for content that changed size after it opened. */
export function repositionTip(): void {
	if (el && !el.hidden && lastAt) positionTip(lastAt, lastSide);
}

export function tipBody(): HTMLElement {
	tipEl();
	return bodyEl;
}

export interface BindOptions {
	/** Charts want the tip at the pointer; controls want it beside the element. */
	follow?: 'pointer' | 'element';
	side?: Side;
	/** Class on the tip while one of these targets holds it. */
	className?: string;
	/** What a target shows; `null` leaves `tipBody()` to the caller. */
	content?: (t: HTMLElement) => TipContent | null;
	/** Told which target holds the tip, or null once it lets go. */
	onTarget?: (t: HTMLElement | null) => void;
}

const dataTip = (t: HTMLElement): TipContent => ({
	label: t.dataset.tip ?? '',
	sub: t.dataset.tipSub,
});

/**
 * Hover or focus on any `selector` match under `root` shows the tip; by
 * default that is `[data-tip]`, with `data-tip-sub` as the second line and
 * `data-tip-side` / `data-tip-follow` overriding the options. One set of
 * listeners covers every target under the root.
 */
export function bindTips(
	root: HTMLElement | Document = document,
	opts: BindOptions = {},
	selector = '[data-tip]',
): () => void {
	let current: HTMLElement | null = null;
	let id = '';
	const content = opts.content ?? dataTip;

	const find = (e: Event) =>
		(e.target as Element | null)?.closest?.<HTMLElement>(selector) ?? null;
	const sideOf = (t: HTMLElement) =>
		(t.dataset.tipSide as Side | undefined) ?? opts.side ?? 'top';
	const followsPointer = (t: HTMLElement) =>
		(t.dataset.tipFollow ?? opts.follow) === 'pointer';

	const release = () => {
		current?.removeAttribute('aria-describedby');
		current = null;
		opts.onTarget?.(null);
	};
	// Another tip took the element; this target no longer holds it.
	const unsub = $activeTooltip.listen((active) => {
		if (current && active !== id) release();
	});

	const open = (t: HTMLElement, at: Target) => {
		id = showTip(at, content(t), sideOf(t), opts.className);
		current = t;
		t.setAttribute('aria-describedby', 'kb-tip');
		opts.onTarget?.(t);
	};
	const close = () => {
		if (!current) return;
		release();
		hideTip(id);
	};

	const onOver = (e: PointerEvent) => {
		const t = find(e);
		if (!t || t === current) return;
		open(t, followsPointer(t) ? { x: e.clientX, y: e.clientY } : t);
	};
	const onMove = (e: PointerEvent) => {
		if (current && followsPointer(current))
			positionTip({ x: e.clientX, y: e.clientY }, sideOf(current));
	};
	const onOut = (e: PointerEvent) => {
		if (!current) return;
		const to = e.relatedTarget as Node | null;
		if (to && current.contains(to)) return;
		close();
	};
	const onFocus = (e: FocusEvent) => {
		const t = find(e);
		if (t) open(t, t);
	};
	const onKey = (e: KeyboardEvent) => {
		if (e.key === 'Escape' && current) close();
	};

	root.addEventListener('pointerover', onOver as EventListener);
	root.addEventListener('pointermove', onMove as EventListener);
	root.addEventListener('pointerout', onOut as EventListener);
	root.addEventListener('focusin', onFocus as EventListener);
	root.addEventListener('focusout', close);
	root.addEventListener('keydown', onKey as EventListener);
	// A scroll moves the anchor out from under a fixed tip.
	window.addEventListener('scroll', close, { capture: true, passive: true });

	return () => {
		root.removeEventListener('pointerover', onOver as EventListener);
		root.removeEventListener('pointermove', onMove as EventListener);
		root.removeEventListener('pointerout', onOut as EventListener);
		root.removeEventListener('focusin', onFocus as EventListener);
		root.removeEventListener('focusout', close);
		root.removeEventListener('keydown', onKey as EventListener);
		window.removeEventListener('scroll', close, { capture: true });
		close();
		unsub();
	};
}

let cardSeq = 0;

/**
 * An in-page panel that opens on hover or focus, for cards that carry links
 * or richer layout than the floating tip. It shares the one-open rule with
 * the tip; `onChange` draws the open state (a class, aria-expanded).
 */
export function hoverCard(
	el: HTMLElement,
	onChange: (open: boolean) => void,
	trigger: HTMLElement = el,
): () => void {
	const id = el.id || `kb-card-${++cardSeq}`;
	let isOpen = false;
	const open = () => openTooltip(id);
	const close = () => closeTooltip(id);
	const onOut = (e: FocusEvent) => {
		if (!el.contains(e.relatedTarget as Node | null)) close();
	};
	const onKey = (e: KeyboardEvent) => {
		if (e.key === 'Escape') close();
	};
	el.addEventListener('pointerenter', open);
	el.addEventListener('pointerleave', close);
	trigger.addEventListener('focusin', open);
	el.addEventListener('focusout', onOut);
	el.addEventListener('keydown', onKey);
	const unsub = $activeTooltip.subscribe((active) => {
		const next = active === id;
		if (next === isOpen) return;
		isOpen = next;
		onChange(next);
	});
	return () => {
		el.removeEventListener('pointerenter', open);
		el.removeEventListener('pointerleave', close);
		trigger.removeEventListener('focusin', open);
		el.removeEventListener('focusout', onOut);
		el.removeEventListener('keydown', onKey);
		unsub();
		close();
	};
}
