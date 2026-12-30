const ENTITY: Record<string, string> = {
	'&': '&amp;',
	'<': '&lt;',
	'>': '&gt;',
	'"': '&quot;',
	"'": '&#39;',
};

export const esc = (value: unknown): string =>
	String(value).replace(/[&<>"']/g, (c) => ENTITY[c]);
