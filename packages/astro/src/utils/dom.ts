import type { ReadableAtom } from 'nanostores';

export type Child = Node | string | number | null | undefined | false;

type Props = Record<string, unknown> | null | undefined;

/** One element, its props and children; no diffing, no component model. */
export function h<K extends keyof HTMLElementTagNameMap>(
	tag: K,
	props?: Props,
	...children: Child[]
): HTMLElementTagNameMap[K] {
	const node = document.createElement(tag);
	if (props) {
		for (const [key, value] of Object.entries(props)) {
			if (value === undefined || value === null || value === false) continue;
			if (key === 'className') node.className = String(value);
			else if (key === 'style' && typeof value === 'object')
				Object.assign(node.style, value);
			else if (key.startsWith('on') && typeof value === 'function')
				node.addEventListener(
					key.slice(2).toLowerCase(),
					value as EventListener,
				);
			else if (value === true) node.setAttribute(key, '');
			else node.setAttribute(key, String(value));
		}
	}
	append(node, children);
	return node;
}

export function append(node: Node, children: Child[]): void {
	for (const child of children) {
		if (child === null || child === undefined || child === false) continue;
		node.appendChild(
			typeof child === 'object'
				? child
				: document.createTextNode(String(child)),
		);
	}
}

/**
 * Brings `parent`'s children in line with `items`, keyed by `data-key`. A
 * surviving node is reused and moved only when out of place, so a list that
 * gains one row costs one insertion rather than a rebuild. `create` builds a
 * row's structure; `update` paints it, for new and surviving rows alike.
 */
export function keyed<T>(
	parent: Element,
	items: readonly T[],
	key: (item: T) => string,
	create: (item: T) => HTMLElement,
	update?: (node: HTMLElement, item: T) => void,
): void {
	const existing = new Map<string, HTMLElement>();
	for (const child of Array.from(parent.children)) {
		const k = (child as HTMLElement).dataset.key;
		if (k !== undefined) existing.set(k, child as HTMLElement);
		else child.remove();
	}
	let cursor = parent.firstElementChild;
	for (const item of items) {
		const k = key(item);
		let node = existing.get(k);
		if (node) existing.delete(k);
		else {
			node = create(item);
			node.dataset.key = k;
		}
		update?.(node, item);
		if (node !== cursor) parent.insertBefore(node, cursor);
		else cursor = cursor.nextElementSibling;
	}
	for (const stale of existing.values()) stale.remove();
}

/**
 * Runs `render` now and again whenever any store changes, at most once per
 * frame: a burst of IRC lines that touches three stores paints once.
 */
export function watch(
	stores: readonly ReadableAtom<unknown>[],
	render: () => void,
): () => void {
	let queued = false;
	const schedule = () => {
		if (queued) return;
		queued = true;
		requestAnimationFrame(() => {
			queued = false;
			render();
		});
	};
	render();
	const offs = stores.map((s) => s.listen(schedule));
	return () => offs.forEach((off) => off());
}

export function show(node: HTMLElement, visible: boolean): void {
	node.hidden = !visible;
}

export function text(node: Node, value: string): void {
	if (node.textContent !== value) node.textContent = value;
}

/** A nick's avatar: the image when one is known, else its coloured initial. */
export function paintAvatar(
	node: HTMLElement,
	nick: string,
	url: string,
	color: string,
	initial: string,
): void {
	if (url) {
		const img = node.firstElementChild;
		if (img instanceof HTMLImageElement && img.src === url) return;
		node.replaceChildren(h('img', { src: url, alt: '', loading: 'lazy' }));
		node.style.background = '';
	} else {
		text(node, initial);
		node.style.background = color;
	}
	node.dataset.nick = nick;
}
