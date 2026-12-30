/** The mail service refuses a reply body over 64 KiB, counted in UTF-8 bytes. */
export const REPLY_LIMIT_BYTES = 64 * 1024;

/** Long enough to catch a wrong recipient or a half-finished line. */
export const UNDO_SECONDS = 5;

const encoder = new TextEncoder();

export function replyBytes(text: string): number {
	return encoder.encode(text).length;
}

export function sizeLabel(bytes: number): string {
	const kb = bytes / 1024;
	if (bytes < 1024) return `${bytes} B of ${REPLY_LIMIT_BYTES / 1024} KB`;
	return `${kb < 10 ? kb.toFixed(1) : Math.round(kb)} KB of ${REPLY_LIMIT_BYTES / 1024} KB`;
}

// The quote quoted() writes: a blank line, "On <when>, <addr> wrote:", then
// only "> " lines to the end. Anything typed after it keeps the quote.
const QUOTE_TAIL = /\n*On [^\n]*wrote:\n(?:>[^\n]*(?:\n|$))*\s*$/;

export function hasQuote(text: string): boolean {
	return QUOTE_TAIL.test(text);
}

export function stripQuote(text: string): string {
	return text.replace(QUOTE_TAIL, '\n').replace(/\n+$/, '\n');
}
