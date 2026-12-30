/** A page's opening prose, as its meta description. */
export const firstParagraph = (body: string | undefined): string | undefined => {
	for (const block of (body ?? '').split(/\n\s*\n/)) {
		const text = block.trim();
		if (!text || /^[<#{>|!`\-*]|^import |^export /.test(text)) continue;
		const plain = text
			.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
			.replace(/[*_`]/g, '')
			.replace(/\s+/g, ' ');
		return plain.length > 160 ? `${plain.slice(0, 157).trimEnd()}…` : plain;
	}
	return undefined;
};
