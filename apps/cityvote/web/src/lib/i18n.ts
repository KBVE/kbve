import en from '../../../../../schemas/i18n/locales/en/web.cityvote.json';
import es from '../../../../../schemas/i18n/locales/es/web.cityvote.json';
import names from '../../../../../schemas/i18n/locales/locales.json';

export const LANGS = ['en', 'es'] as const;
export type Lang = (typeof LANGS)[number];

const WORDS: Record<Lang, unknown> = { en, es };

/** For dates and og:locale. */
export const REGION: Record<Lang, string> = { en: 'en-US', es: 'es-US' };

export const endonym = (l: Lang) => names.find((n) => n.code === l)?.name ?? l;

export const isLang = (v: unknown): v is Lang => LANGS.includes(v as Lang);

export const langOf = (astro: { currentLocale?: string | undefined }): Lang => (isLang(astro.currentLocale) ? astro.currentLocale : 'en');

/** A site path in a language: English keeps its own, the rest sit under their code. */
export const localPath = (l: Lang, path: string) => (l === 'en' ? path : `/${l}${path}`);

/** The path with any language prefix taken off. */
export const basePath = (path: string) => {
	const m = path.match(/^\/([a-z]{2})(\/.*)$/);
	return m && isLang(m[1]) && m[1] !== 'en' ? m[2]! : path;
};

function lookup(l: Lang, key: string): string {
	let at: unknown = WORDS[l];
	for (const part of key.split('.')) at = at && typeof at === 'object' ? (at as Record<string, unknown>)[part] : undefined;
	if (typeof at !== 'string') throw new Error(`i18n: ${l} has no "${key}" in web.cityvote.json`);
	return at;
}

export function t(l: Lang, key: string, vars: Record<string, string | number> = {}): string {
	return lookup(l, key).replace(/\{\{(\w+)\}\}/g, (_, name: string) => {
		if (!(name in vars)) throw new Error(`i18n: "${key}" needs {{${name}}}`);
		return String(vars[name]);
	});
}

export type Piece = string | { slot: string };

/** A sentence cut at its {{slots}}, for a page to put links into. */
export function pieces(l: Lang, key: string): Piece[] {
	return lookup(l, key)
		.split(/(\{\{\w+\}\})/)
		.filter((p) => p !== '')
		.map((p) => {
			const m = p.match(/^\{\{(\w+)\}\}$/);
			return m ? { slot: m[1]! } : p;
		});
}

/** Every dotted key a catalog holds, for comparing two of them. */
export function keys(tree: unknown, prefix = ''): string[] {
	if (typeof tree === 'string') return [prefix];
	if (!tree || typeof tree !== 'object') return [];
	return Object.entries(tree).flatMap(([k, v]) => keys(v, prefix ? `${prefix}.${k}` : k));
}

export const longDate = (d: Date, l: Lang = 'en') =>
	d.toLocaleDateString(REGION[l], { year: 'numeric', month: 'long', day: 'numeric', timeZone: 'UTC' });

/** A counted sentence from its `_one`/`_other`… family, the count in {{count}}. */
export function tn(l: Lang, key: string, count: number, vars: Record<string, string | number> = {}): string {
	const form = new Intl.PluralRules(REGION[l]).select(count);
	const all = { count: count.toLocaleString(REGION[l]), ...vars };
	try {
		return t(l, `${key}_${form}`, all);
	} catch {
		return t(l, `${key}_other`, all);
	}
}
