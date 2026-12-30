import type { ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { flushSync } from 'react-dom';

/** Draws into `host` with its effects already run. Reach it only through a dynamic import: it holds react-dom. */
export function mountIsland(host: HTMLElement, node: ReactNode): void {
	const root = createRoot(host);
	flushSync(() => root.render(node));
}
