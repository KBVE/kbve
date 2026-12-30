import type { ReadableAtom } from 'nanostores';

// Shared by every island whose markup is HTML written at build time: the island
// renders nothing and only patches values into that markup, so the first paint
// is the final layout.

// Atoms often change several at once (fetchAll settles a dozen); one paint per
// microtask keeps that to one DOM pass.
export function scheduler(run: () => void): () => void {
	let queued = false;
	return () => {
		if (queued) return;
		queued = true;
		queueMicrotask(() => {
			queued = false;
			run();
		});
	};
}

export const finder =
	(root: ParentNode) =>
	<T extends Element>(sel: string) =>
		root.querySelector<T>(sel);

export function setText(el: Element | null, t: string): void {
	if (el && el.textContent !== t) el.textContent = t;
}

export const clock = (t: number | Date) =>
	new Date(t).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });

export function setHtml(el: Element, html: string): void {
	// Re-assigning identical markup would restart the spinner animation.
	if (el.innerHTML !== html) el.innerHTML = html;
}

// A poll that changes one row repaints that row; swapping the whole list
// dropped focus and hover from rows that had not changed.
export function setRows(el: Element, html: string): void {
	if (el.innerHTML === html) return;
	const tpl = document.createElement('template');
	tpl.innerHTML = html;
	const next = Array.from(tpl.content.children);
	const prev = Array.from(el.children);
	next.forEach((n, i) => {
		const p = prev[i];
		if (!p) el.appendChild(n);
		else if (!p.isEqualNode(n)) p.replaceWith(n);
	});
	for (let i = next.length; i < prev.length; i++) prev[i].remove();
}

// Until the first answer the box holds row-shaped placeholders, not a line of
// text that the rows then replace.
export function placeholder(
	list: Element | null,
	empty: HTMLElement | null,
	waiting: boolean,
	rows: number,
	text: string,
): void {
	list?.toggleAttribute('data-sk', waiting);
	if (!empty) return;
	empty.hidden = waiting || rows > 0;
	if (empty.textContent !== text) empty.textContent = text;
}

export function listen(
	atoms: ReadableAtom<unknown>[],
	fn: () => void,
): () => void {
	const unsubs = atoms.map((a) => a.listen(fn));
	return () => unsubs.forEach((u) => u());
}

const registrations = new Map<string, () => void>();

// A binder is plain DOM work, so it mounts from an Astro <script> rather than a
// React island that renders nothing. The page may arrive by full load, by
// bfcache restore or by ClientRouter swap: `astro:page-load` fires for the
// router cases and the immediate attempt covers the full load, so the root
// being already bound is what stops the second from doubling the listeners.
// A missing root is a page that did not ship the markup, not an error.
export function bindOnLoad(
	selector: string,
	bind: (root: HTMLElement) => () => void,
): () => void {
	registrations.get(selector)?.();

	let bound: { root: HTMLElement; unbind: () => void } | null = null;
	const mount = () => {
		const root = document.querySelector<HTMLElement>(selector);
		if (!root || bound?.root === root) return;
		bound?.unbind();
		bound = { root, unbind: bind(root) };
	};
	const unmount = () => {
		bound?.unbind();
		bound = null;
	};

	document.addEventListener('astro:page-load', mount);
	document.addEventListener('astro:before-swap', unmount);
	let onReady: (() => void) | null = null;
	if (document.readyState === 'loading') {
		onReady = mount;
		document.addEventListener('DOMContentLoaded', onReady, { once: true });
	} else mount();

	const dispose = () => {
		document.removeEventListener('astro:page-load', mount);
		document.removeEventListener('astro:before-swap', unmount);
		if (onReady) document.removeEventListener('DOMContentLoaded', onReady);
		unmount();
		if (registrations.get(selector) === dispose) registrations.delete(selector);
	};
	registrations.set(selector, dispose);
	return dispose;
}
