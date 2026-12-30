/**
 * The words `/play` chose, for its bundled modules: read from the page's
 * `#words` JSON (`play-words.ts`), so the catalogs are not bundled twice.
 */
export const say = (key: string): string => {
	try {
		const { words } = JSON.parse(document.getElementById('words')?.textContent ?? '');
		return words[document.documentElement.lang]?.[key] ?? words.en?.[key] ?? key;
	} catch {
		return key;
	}
};
