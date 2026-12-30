import { bindOnLoad, setHtml } from './binder';
import { renderReport, type ReportSlot } from './reportRender';
import { fetchReport } from './reportView';

// The build baked in the committed report; the graph's daily one replaces it
// only when it is newer, so a graph that is down leaves the page as built.
bindOnLoad('[data-report]', (root) => {
	let live = true;
	void fetchReport().then((v) => {
		if (!live || !v || v.generatedAt <= (root.dataset.generated ?? '')) return;
		const html = renderReport(v);
		for (const el of root.querySelectorAll<HTMLElement>('[data-rp]'))
			setHtml(el, html[el.dataset.rp as ReportSlot] ?? el.innerHTML);
		root.dataset.generated = v.generatedAt;
	});
	return () => {
		live = false;
	};
});
