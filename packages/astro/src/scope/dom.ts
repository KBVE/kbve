/// Shows each `data-when` part of a scope that the state allows. Self-contained
/// on purpose: pages inline its source so the first paint already has the
/// right parts, and the island calls the same function after.
export function applyScope(root: HTMLElement, state: Record<string, string>): void {
	for (const [k, v] of Object.entries(state)) root.dataset[k] = v;
	root.querySelectorAll<HTMLElement>('[data-when]').forEach((el) => {
		if (el.closest('[data-scope]') !== root) return;
		const want: Record<string, string[]> = {};
		for (const token of el.dataset.when!.split(/\s+/)) {
			if (!token) continue;
			const at = token.indexOf(':');
			const key = at < 0 ? 'state' : token.slice(0, at);
			(want[key] ??= []).push(at < 0 ? token : token.slice(at + 1));
		}
		el.hidden = !Object.keys(want).every((key) => want[key].includes(state[key]));
	});
}

/// Inline source for a script placed right after a scope's root element.
/// `body` and each helper must close over nothing: only their source travels.
export function prepaint(body: (apply: typeof applyScope, root: HTMLElement, ...helpers: any[]) => void, ...helpers: Function[]): string {
	const extra = helpers.map((h) => `, (${h.toString()})`).join('');
	return `try { (${body.toString()})((${applyScope.toString()}), document.currentScript.previousElementSibling${extra}); } catch {}`;
}
