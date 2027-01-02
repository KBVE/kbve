import { long } from './letters';

/** Where a text may be broken, and what stands between its parts: Japanese has no spaces, and no line of it begins with a mark. */
export const parted = (text: string): [string[], string] =>
	/[\u3040-\u30ff]/.test(text) ? [text.match(/[\w{}.,'-]+\s?|.[、。」』）！？…ーぁぃぅぇぉっゃゅょァィゥェォッャュョ]*/gu) ?? [], ''] : [text.split(' '), ' '];

/** Words broken into lines no wider than `wide`. */
export function broken(text: string, size: number, wide: number): string[] {
	const lines = [''];
	const [parts, space] = parted(text);
	for (const word of parts) {
		const longer = lines[lines.length - 1] ? `${lines[lines.length - 1]}${space}${word}` : word;
		if (long(longer, size) <= wide || !lines[lines.length - 1]) lines[lines.length - 1] = longer;
		else lines.push(word);
	}
	return lines;
}
