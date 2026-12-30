import { esc } from '../dashboard/html';
import type { Choice } from './reelChoices';
import { formatBytes, type ReelFileListing } from './reelService';

export function kindOf(contentType: string): string {
	const [top, sub] = contentType.split('/');
	if (top === 'audio' || top === 'video' || top === 'image') return top;
	if (
		sub?.startsWith('zip') ||
		sub?.includes('compressed') ||
		sub === 'vnd.rar'
	)
		return 'archive';
	if (top === 'text') return 'text';
	return 'file';
}

export function fileRows(
	listing: ReelFileListing,
	busy: string | null,
): string {
	return listing.files
		.map((f) => {
			const key = `f${f.index}`;
			const base = f.name.split('/').pop() ?? f.name;
			return `<li class="rl-row"><div class="rl-row__main"><span class="rl-row__name">${esc(f.name)}</span><span class="rl-row__facts"><span>${kindOf(f.content_type)}</span><span>${formatBytes(f.size)}</span></span></div><div class="rl-row__actions"><button type="button" class="bd-btn" aria-label="Download ${esc(base)}" data-file="${f.index}"${busy === key ? ' disabled' : ''}>Download</button></div></li>`;
		})
		.join('');
}

/** A picker's options; `none` is the first, valued empty, when it has one. */
export function options(all: Choice[], none?: string): string {
	return (
		(none === undefined ? '' : `<option value="">${esc(none)}</option>`) +
		all
			.map((c) => `<option value="${c.index}">${esc(c.label)}</option>`)
			.join('')
	);
}
