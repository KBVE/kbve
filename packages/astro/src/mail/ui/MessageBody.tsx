import { useEffect, useMemo, useRef, useState } from 'react';
import DOMPurify from 'dompurify';
import { FileText, ImageOff, MoreHorizontal } from 'lucide-react';

interface Props {
	text: string | null;
	/** The mail service's cut between the sender's words and the quote. */
	replyText?: string | null;
	html: string | null;
	truncated?: boolean;
}

const MAX_HEIGHT = 2400;

/// Sanitize before the html ever reaches a document. The iframe below is the
/// boundary that matters, but a bypass should have to beat both.
function clean(html: string): string {
	return DOMPurify.sanitize(html, {
		FORBID_TAGS: [
			'script',
			'style',
			'svg',
			'form',
			'input',
			'button',
			'iframe',
			'object',
			'embed',
		],
		FORBID_ATTR: ['srcset', 'ping', 'formaction'],
		ALLOW_DATA_ATTR: false,
	});
}

function hasImages(html: string): boolean {
	return /<img\b/i.test(html);
}

/// A whole document rather than a fragment: the CSP lives in its head, so it
/// applies even if the sandbox attribute is ever lost.
function srcdocFor(html: string, showImages: boolean): string {
	const img = showImages ? 'https: data:' : "'none'";
	return `<!doctype html>
<html><head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src ${img}; media-src 'none'; font-src 'none'; connect-src 'none'; script-src 'none'; form-action 'none'; base-uri 'none'; frame-src 'none'">
<base target="_blank">
<style>
  /* HTML mail is authored for a light background and ships its own inline
     colours -- Gmail sets white panels on its quote blocks. Rendering it on a
     dark surface leaves the sender's dark-on-white text over our light-on-dark
     defaults, which is unreadable. So the frame is a sheet of paper. */
  html{background:#fff}
  body{margin:0;padding:12px;background:#fff;color:#1a1a1a;
    font:14px/1.6 ui-sans-serif,system-ui,-apple-system,'Segoe UI',sans-serif;
    overflow-wrap:anywhere;word-break:break-word}
  a{color:#0b5ed7}
  img{max-width:100%;height:auto}
  table{max-width:100%;border-collapse:collapse}
  blockquote{margin:0 0 0 .75rem;padding-left:.75rem;border-left:2px solid #d0d7de;color:#57606a}
  pre{white-space:pre-wrap;overflow-x:auto}
  /* Senders who specify only a colour inherit our white; senders who specify
     only a background inherit our dark text. Both stay legible. */
  [bgcolor]{color:#1a1a1a}
</style>
</head><body>${html}</body></html>`;
}


/// Where the sender's own words stop and the quoted chain begins. Gmail and
/// friends prefix the quote with an attribution line and then '>' markers, so
/// the first of those that is followed only by quote-ish lines is the seam.
function splitQuoted(text: string): { body: string; quoted: string } {
	const lines = text.split('\n');
	const attribution = /^\s*(on .+wrote:|-{2,}\s*original message|from:\s)/i;

	for (let i = 0; i < lines.length; i += 1) {
		const isMarker = lines[i].startsWith('>') || attribution.test(lines[i]);
		if (!isMarker) continue;
		const rest = lines.slice(i);
		const meaningful = rest.filter((l) => l.trim() !== '');
		const quoteish = meaningful.filter(
			(l) => l.startsWith('>') || attribution.test(l),
		);
		// Require the tail to be mostly quote, so a stray '>' mid-message does
		// not swallow everything the sender actually wrote.
		if (meaningful.length > 0 && quoteish.length / meaningful.length >= 0.6) {
			return {
				body: lines.slice(0, i).join('\n').trimEnd(),
				quoted: rest.join('\n').trim(),
			};
		}
	}
	return { body: text, quoted: '' };
}

export function MessageBody({ text, replyText, html, truncated }: Props) {
	const frameRef = useRef<HTMLIFrameElement | null>(null);
	const [showImages, setShowImages] = useState(false);
	const [showQuote, setShowQuote] = useState(false);
	const [rich, setRich] = useState(false);
	const [height, setHeight] = useState(160);

	const sanitized = useMemo(() => (html ? clean(html) : null), [html]);
	const blocked = useMemo(
		() => (sanitized ? hasImages(sanitized) && !showImages : false),
		[sanitized, showImages],
	);
	const srcdoc = useMemo(
		() => (sanitized ? srcdocFor(sanitized, showImages) : null),
		[sanitized, showImages],
	);

	const plain = text && text.trim() ? text : null;
	// The decoded text reads in the app's own theme, so that is the default.
	// The sheet of paper is a deliberate second view rather than the only one:
	// mail HTML carries its own light-background colours and cannot simply be
	// dropped onto a dark surface.
	const showFrame = srcdoc !== null && (rich || plain === null);
	const parts = useMemo(() => {
		if (!plain) return { body: '', quoted: '' };
		// The service's cut is the one agents read too, so prefer it; the local
		// guess covers a response from a service that does not send one.
		if (replyText && replyText !== plain && plain.startsWith(replyText)) {
			return { body: replyText, quoted: plain.slice(replyText.length).trim() };
		}
		return splitQuoted(plain);
	}, [plain, replyText]);

	useEffect(() => {
		if (!srcdoc || !showFrame) return;
		const frame = frameRef.current;
		if (!frame) return;

		let observer: ResizeObserver | null = null;

		const measure = () => {
			const body = frame.contentDocument?.body;
			if (!body) return;
			const next = Math.min(body.scrollHeight + 16, MAX_HEIGHT);
			if (next > 0) setHeight((prev) => (prev === next ? prev : next));
		};

		const attach = () => {
			measure();
			const body = frame.contentDocument?.body;
			if (!body || typeof ResizeObserver === 'undefined') return;
			observer?.disconnect();
			observer = new ResizeObserver(measure);
			observer.observe(body);
		};

		frame.addEventListener('load', attach);
		attach();

		return () => {
			frame.removeEventListener('load', attach);
			observer?.disconnect();
		};
	}, [srcdoc, showFrame]);

	if (!plain && !srcdoc) {
		return <p className="hm-muted">Empty message.</p>;
	}

	return (
		<div className="hm-body-wrap">
			{!showFrame && plain && (
				<>
					<pre className="hm-body hm-body-text">{parts.body}</pre>
					{parts.quoted && (
						<>
							<button
								type="button"
								className="hm-quote-toggle"
								aria-expanded={showQuote}
								onClick={() => setShowQuote((v) => !v)}
							>
								<MoreHorizontal size={14} aria-hidden="true" />
								<span>
									{showQuote ? 'Hide quoted text' : 'Show quoted text'}
								</span>
							</button>
							{showQuote && (
								<pre className="hm-body hm-body-text hm-body-quoted">
									{parts.quoted}
								</pre>
							)}
						</>
					)}
				</>
			)}

			{showFrame && (
				<>
					{blocked && (
						<div className="hm-images-blocked">
							<ImageOff size={14} aria-hidden="true" />
							<span>Images in this message were not loaded.</span>
							<button
								type="button"
								className="hm-btn hm-btn-ghost hm-btn-tiny"
								onClick={() => setShowImages(true)}
							>
								Show images
							</button>
						</div>
					)}
					<iframe
						ref={frameRef}
						className="hm-body-frame"
						title="Message content"
						sandbox="allow-same-origin allow-popups allow-popups-to-escape-sandbox"
						referrerPolicy="no-referrer"
						srcDoc={srcdoc ?? ''}
						style={{ height: `${height}px` }}
					/>
				</>
			)}

			{srcdoc && plain && (
				<button
					type="button"
					className="hm-quote-toggle"
					onClick={() => setRich((v) => !v)}
				>
					<FileText size={14} aria-hidden="true" />
					<span>{rich ? 'Plain text' : 'Formatted view'}</span>
				</button>
			)}

			{truncated && <p className="hm-muted hm-truncated">Message truncated.</p>}
		</div>
	);
}

export default MessageBody;
