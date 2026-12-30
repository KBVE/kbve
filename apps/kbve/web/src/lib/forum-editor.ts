export const BODY_MAX = 20000;

export const EXPIRED = 'Your sign-in has expired. Sign in again; your draft is kept.';

type Tab = 'write' | 'preview';

export interface ForumEditor {
	body: HTMLTextAreaElement;
	showTab: (tab: Tab) => Promise<void>;
	/** Call after setting `body.value` from script. */
	refresh: () => void;
}

interface Options {
	/** Asked at each preview: a token read once is dead within the hour. */
	token: () => string | Promise<string>;
	/** Fields the preview needs beside the body, such as the space. */
	extra?: () => Record<string, string>;
	onTags?: (tags: string[]) => void;
	onSubmit?: () => void;
}

const formatCount = (n: number) => n.toLocaleString('en-US');

/** Renders markdown with the forum's own renderer, as the thread page does. */
export async function renderForumMarkdown(
	body: string,
	token: string,
	extra: Record<string, string> = {},
): Promise<{ html: string; tags: string[] }> {
	const res = await fetch('/api/v1/forum/preview', {
		method: 'POST',
		headers: {
			'Content-Type': 'application/json',
			Authorization: `Bearer ${token}`,
		},
		body: JSON.stringify({ body, ...extra }),
	});
	if (!res.ok) throw new Error(String(res.status));
	return (await res.json()) as { html: string; tags: string[] };
}

/** What to tell the author when the forum turns a write down. */
export async function writeError(res: Response, draftKept = true): Promise<string> {
	const data = (await res.json().catch(() => ({}))) as {
		error?: string;
		refused?: boolean;
		fields?: string[];
	};
	if (res.status === 401) return draftKept ? EXPIRED : 'Your sign-in has expired. Sign in again.';
	if (res.status === 429) return 'You are posting quickly. Wait a moment, then try again.';
	if (res.status >= 500) return 'The forum could not save that just now. Try again in a moment.';
	const said = data.fields?.length ? data.fields.join('; ') : data.error;
	if (!said || said === 'invalid payload') return `That could not be saved (${res.status}).`;
	return said.charAt(0).toUpperCase() + said.slice(1).replace(/\.?$/, '.');
}

export function mountForumEditor(root: HTMLElement, opts: Options): ForumEditor {
	const body = root.querySelector<HTMLTextAreaElement>('textarea')!;
	const preview = root.querySelector<HTMLElement>('[data-preview]')!;
	const count = root.querySelector<HTMLElement>('[data-body-count]');
	const max = Number(body.maxLength > 0 ? body.maxLength : BODY_MAX);
	// A formatter can leave the closing tag on its own line.
	if (/^\s+$/.test(body.value)) body.value = '';

	const refresh = () => {
		if (!count) return;
		count.textContent = `${formatCount(body.value.length)} / ${formatCount(max)}`;
		count.dataset.near = String(body.value.length > max - 1000);
	};

	const edit = (fn: (sel: string, before: string) => [string, number, number]) => {
		const { selectionStart: s, selectionEnd: e, value } = body;
		const [text, a, b] = fn(value.slice(s, e), value.slice(0, s));
		body.focus();
		body.setRangeText(text, s, e, 'end');
		body.setSelectionRange(s + a, s + b);
		body.dispatchEvent(new Event('input', { bubbles: true }));
	};
	const wrap = (mark: string, end = mark, placeholder = 'text') =>
		edit((sel) => {
			const inner = sel || placeholder;
			return [`${mark}${inner}${end}`, mark.length, mark.length + inner.length];
		});
	const prefix = (mark: string, placeholder: string) =>
		edit((sel, before) => {
			const lead = before && !before.endsWith('\n') ? '\n' : '';
			const lines = (sel || placeholder)
				.split('\n')
				.map((l) => mark + l)
				.join('\n');
			return [lead + lines, lead.length + mark.length, lead.length + lines.length];
		});
	const TOOL: Record<string, () => void> = {
		bold: () => wrap('**'),
		italic: () => wrap('_'),
		heading: () => prefix('## ', 'Heading'),
		link: () =>
			edit((sel) => {
				const text = sel || 'link text';
				return [`[${text}](https://)`, text.length + 3, text.length + 11];
			}),
		quote: () => prefix('> ', 'Quote'),
		code: () =>
			body.value.slice(body.selectionStart, body.selectionEnd).includes('\n')
				? wrap('```\n', '\n```', 'code')
				: wrap('`', '`', 'code'),
		list: () => prefix('- ', 'Item'),
	};

	let previewed = '';
	const showTab = async (tab: Tab) => {
		root.dataset.mode = tab;
		root.querySelectorAll<HTMLButtonElement>('[data-tab]').forEach((b) =>
			b.setAttribute('aria-selected', String(b.dataset.tab === tab)),
		);
		body.hidden = tab === 'preview';
		preview.hidden = tab === 'write';
		if (tab === 'write') return body.focus();
		if (!body.value.trim()) {
			preview.innerHTML = '<p class="compose-preview__empty">Nothing to preview yet.</p>';
			opts.onTags?.([]);
			return;
		}
		const extra = opts.extra?.() ?? {};
		const key = JSON.stringify([body.value, extra]);
		if (previewed === key) return;
		preview.innerHTML = '<p class="compose-preview__empty">Rendering…</p>';
		try {
			const data = await renderForumMarkdown(body.value, await opts.token(), extra);
			// Sanitized by the forum, as the thread page is.
			preview.innerHTML = data.html;
			opts.onTags?.(data.tags);
			previewed = key;
		} catch {
			preview.innerHTML =
				'<p class="compose-preview__empty">Preview is unavailable right now. Your post will still render.</p>';
		}
	};

	root.querySelectorAll<HTMLButtonElement>('[data-tool]').forEach((b) =>
		b.addEventListener('click', () => {
			if (root.dataset.mode !== 'write') void showTab('write');
			TOOL[b.dataset.tool!]?.();
		}),
	);
	root.querySelectorAll<HTMLButtonElement>('[data-tab]').forEach((b) =>
		b.addEventListener('click', () => void showTab(b.dataset.tab as Tab)),
	);
	body.addEventListener('input', refresh);
	root.addEventListener('keydown', (ev) => {
		if (!(ev.metaKey || ev.ctrlKey)) return;
		const key = ev.key.toLowerCase();
		if (key === 'enter' && opts.onSubmit) {
			ev.preventDefault();
			opts.onSubmit();
			return;
		}
		if (ev.target !== body) return;
		const tool = key === 'b' ? 'bold' : key === 'i' ? 'italic' : key === 'k' ? 'link' : '';
		if (tool) {
			ev.preventDefault();
			TOOL[tool]();
		}
	});

	refresh();
	return { body, showTab, refresh };
}
