import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { applyScope } from './scope-dom';

export type ScopeState = Record<string, string>;

export function useScope() {
	const ref = useRef<HTMLSpanElement>(null);
	const [root, setRoot] = useState<HTMLElement | null>(null);
	useLayoutEffect(() => {
		setRoot(ref.current?.closest<HTMLElement>('[data-scope]') ?? null);
	}, []);
	return { anchor: <span ref={ref} hidden />, root };
}

function own(root: HTMLElement, selector: string): HTMLElement[] {
	return Array.from(root.querySelectorAll<HTMLElement>(selector)).filter(
		(el) => el.closest('[data-scope]') === root,
	);
}

export function useScopeState(root: HTMLElement | null, state: ScopeState) {
	const key = JSON.stringify(state);
	useLayoutEffect(() => {
		if (root) applyScope(root, state);
	}, [root, key]);
}

export function usePick(root: HTMLElement | null, name: string, value: string) {
	useLayoutEffect(() => {
		if (!root) return;
		for (const el of own(root, `[data-pick="${name}"]`)) {
			const on = el.dataset.value === value;
			el.classList.toggle('is-active', on);
			if (el.getAttribute('role') === 'tab') el.setAttribute('aria-selected', String(on));
		}
	}, [root, name, value]);
}

export function useActions(
	root: HTMLElement | null,
	actions: Record<string, (el: HTMLElement, e: Event) => void>,
) {
	const latest = useRef(actions);
	latest.current = actions;
	useEffect(() => {
		if (!root) return;
		const run = (el: HTMLElement | null, e: Event) => {
			if (!el || el.closest('[data-scope]') !== root) return;
			const act = latest.current[el.dataset.action!];
			if (!act) return;
			e.preventDefault();
			act(el, e);
		};
		const onClick = (e: MouseEvent) =>
			run((e.target as Element).closest<HTMLElement>('[data-action]:not(form)'), e);
		const onSubmit = (e: SubmitEvent) =>
			run((e.target as Element).closest<HTMLElement>('form[data-action]'), e);
		root.addEventListener('click', onClick);
		root.addEventListener('submit', onSubmit);
		return () => {
			root.removeEventListener('click', onClick);
			root.removeEventListener('submit', onSubmit);
		};
	}, [root]);
}

export function Bind({
	root,
	name,
	children,
}: {
	root: HTMLElement | null;
	name: string;
	children: ReactNode;
}) {
	const [el, setEl] = useState<HTMLElement | null>(null);
	useLayoutEffect(() => {
		const found = root ? (own(root, `[data-bind="${name}"]`)[0] ?? null) : null;
		found?.replaceChildren();
		setEl(found);
	}, [root, name]);
	return el ? createPortal(children, el) : null;
}
