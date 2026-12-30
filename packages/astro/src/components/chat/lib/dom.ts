export * from '../../../utils/dom';

export function q<T extends HTMLElement = HTMLElement>(
	root: ParentNode,
	name: string,
): T {
	const node = root.querySelector<T>(`[data-chat="${name}"]`);
	if (!node) throw new Error(`[chat] missing [data-chat="${name}"]`);
	return node;
}
