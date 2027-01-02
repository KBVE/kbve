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

export function prepaint(body: (apply: typeof applyScope, root: HTMLElement, ...helpers: any[]) => void, ...helpers: Function[]): string {
	const extra = helpers.map((h) => `, (${h.toString()})`).join('');
	return `try { (${body.toString()})((${applyScope.toString()}), document.currentScript.previousElementSibling${extra}); } catch {}`;
}
