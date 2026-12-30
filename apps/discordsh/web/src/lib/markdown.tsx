import { useState } from 'react';
import type { ReactNode } from 'react';
import { httpsUrl } from '@/components/listing/Stars';

// Owner-written text: everything reaches the page as React text nodes, and
// only https links become anchors. No HTML is ever parsed from it.

const FENCE = /^\s*```/;
const HEADING = /^(#{1,3})\s+(.+)$/;
const BULLET = /^\s*[-*]\s+(.*)$/;
const NUMBERED = /^\s*(\d{1,4})[.)]\s+(.*)$/;
const QUOTE = /^\s*>\s?(.*)$/;

// Ordered by precedence: a code span hides everything inside it, and a link's
// text cannot hold another link.
const INLINE = new RegExp(
	[
		/\\([\\`*_[\]()#>-])/u.source,
		/(`+)([^`]+?)\2/u.source,
		/\[([^\]\n]+)\]\(([^()\s]*(?:\([^()\s]*\)[^()\s]*)*)\)/u.source,
		/(https:\/\/[^\s<>"]*[^\s<>".,:;!?'")\]])/u.source,
		/\*\*(?=\S)(.+?)(?<=\S)\*\*/u.source,
		/\*(?=[^\s*])(.+?)(?<=[^\s*])\*/u.source,
		/(?<![\p{L}\p{N}_])_(?=\S)(.+?)(?<=\S)_(?![\p{L}\p{N}_])/u.source,
	].join('|'),
	'gu',
);

// Bold inside italic inside a link is as deep as anything needs to go.
const DEPTH = 4;

function link(href: string, children: ReactNode, key: number) {
	return (
		<a key={key} href={href} target="_blank" rel="noopener nofollow ugc">
			{children}
		</a>
	);
}

function inline(text: string, depth = 0, links = true): ReactNode[] {
	if (depth >= DEPTH) return [text];
	const out: ReactNode[] = [];
	let at = 0;
	let key = 0;
	for (const m of text.matchAll(INLINE)) {
		const i = m.index ?? 0;
		if (i > at) out.push(text.slice(at, i));
		at = i + m[0].length;
		const [whole, escaped, , code, label, target, bare, bold, star, under] =
			m;
		if (escaped !== undefined) out.push(escaped);
		else if (code !== undefined)
			out.push(<code key={key++}>{code.trim() || code}</code>);
		else if (label !== undefined) {
			const href = httpsUrl(target);
			out.push(
				links && href
					? link(href, inline(label, depth + 1, false), key++)
					: whole,
			);
		} else if (bare !== undefined) {
			const href = httpsUrl(bare);
			out.push(links && href ? link(href, bare, key++) : bare);
		} else if (bold !== undefined)
			out.push(
				<strong key={key++}>{inline(bold, depth + 1, links)}</strong>,
			);
		else {
			const body = star ?? under ?? '';
			out.push(<em key={key++}>{inline(body, depth + 1, links)}</em>);
		}
	}
	if (at < text.length) out.push(text.slice(at));
	return out;
}

function lines(rows: string[]): ReactNode[] {
	return rows.flatMap((row, i) =>
		i === 0 ? inline(row) : [<br key={`br${i}`} />, ...inline(row)],
	);
}

function startsBlock(line: string): boolean {
	return (
		FENCE.test(line) ||
		HEADING.test(line) ||
		BULLET.test(line) ||
		NUMBERED.test(line) ||
		QUOTE.test(line)
	);
}

/** A safe markdown subset as React elements, for listing and review text. */
export function renderMarkdown(text: string): ReactNode {
	const src = text.replace(/\r\n?/g, '\n').split('\n');
	const blocks: ReactNode[] = [];
	let i = 0;
	while (i < src.length) {
		const line = src[i]!;
		const key = blocks.length;
		if (!line.trim()) {
			i++;
			continue;
		}
		if (FENCE.test(line)) {
			const body: string[] = [];
			i++;
			while (i < src.length && !FENCE.test(src[i]!)) body.push(src[i++]!);
			i++;
			blocks.push(
				<pre key={key}>
					<code>{body.join('\n')}</code>
				</pre>,
			);
			continue;
		}
		const heading = HEADING.exec(line);
		if (heading) {
			const Tag = heading[1]!.length === 3 ? 'h4' : 'h3';
			blocks.push(<Tag key={key}>{inline(heading[2]!.trim())}</Tag>);
			i++;
			continue;
		}
		if (BULLET.test(line) || NUMBERED.test(line)) {
			const ordered = !BULLET.test(line);
			const re = ordered ? NUMBERED : BULLET;
			const items: ReactNode[] = [];
			const start = ordered ? Number(NUMBERED.exec(line)![1]) : 1;
			let m: RegExpExecArray | null;
			while (i < src.length && (m = re.exec(src[i]!))) {
				items.push(
					<li key={items.length}>{inline(m[ordered ? 2 : 1]!)}</li>,
				);
				i++;
			}
			blocks.push(
				ordered ? (
					<ol key={key} start={start === 1 ? undefined : start}>
						{items}
					</ol>
				) : (
					<ul key={key}>{items}</ul>
				),
			);
			continue;
		}
		if (QUOTE.test(line)) {
			const rows: string[] = [];
			let m: RegExpExecArray | null;
			while (i < src.length && (m = QUOTE.exec(src[i]!))) {
				rows.push(m[1]!);
				i++;
			}
			blocks.push(<blockquote key={key}>{lines(rows)}</blockquote>);
			continue;
		}
		const rows: string[] = [];
		while (i < src.length && src[i]!.trim() && !startsBlock(src[i]!))
			rows.push(src[i++]!);
		blocks.push(<p key={key}>{lines(rows)}</p>);
	}
	return blocks;
}

export const FORMAT_HINT =
	'Formatting: **bold**, *italic*, - lists, [links](https://…)';

/** The formatting hint under a description box, and a preview of it. */
export function MarkdownPreview({ text }: { text: string }) {
	const [open, setOpen] = useState(false);
	return (
		<>
			<div className="md-hint">
				<p className="sf-hint m-0">{FORMAT_HINT}</p>
				<button
					type="button"
					className="md-toggle"
					aria-expanded={open}
					onClick={() => setOpen((o) => !o)}>
					{open ? 'Hide preview' : 'Preview'}
				</button>
			</div>
			{open && (
				<div className="md-preview dsl-prose" data-md-preview>
					{text.trim() ? (
						renderMarkdown(text)
					) : (
						<p className="md-empty">Nothing to preview yet.</p>
					)}
				</div>
			)}
		</>
	);
}
