// Every story has an address and a ulid of its own, and keeps the ulid for good.
// Anything this cannot read plainly is refused rather than skipped.

import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import type { AstroIntegration } from 'astro';

const STORIES = new URL('../content/stories/', import.meta.url);
/** One `<ulid> <name>` a line, only ever added to, so a ulid is not changed or used again. */
export const LEDGER = new URL('../content/story-ids.txt', import.meta.url);

const NAME = /^[a-z0-9]+(-[a-z0-9]+)*$/;

export function readLedger(text: string): Map<string, string> {
	const names = new Map<string, string>();
	for (const line of text.split('\n').filter(Boolean)) {
		const m = line.match(/^([0-9a-f]{32}) ([a-z0-9-]+)$/);
		if (!m) throw new Error(`story-ids.txt: cannot read "${line}"`);
		if (names.has(m[1])) throw new Error(`story-ids.txt has ${m[1]} twice`);
		names.set(m[1], m[2]);
	}
	return names;
}

/** What is wrong with the stories, if anything; `files` maps a path under stories/ to its text. */
export function storyProblem(files: Map<string, string>, ledger: Map<string, string>): string | undefined {
	const ulids = new Map<string, string>();
	for (const [file, text] of files) {
		const lang = file.match(/^([a-z]{2})\//)?.[1];
		const name = file.replace(/^[a-z]{2}\//, '').replace(/\.mdx$/, '');
		if (!file.endsWith('.mdx') || !NAME.test(name)) return `${file}: a story is one file named like boston-parking-vote.mdx`;
		const front = text.match(/^---\n([\s\S]*?)\n---\n/)?.[1];
		if (front === undefined) return `${file}: no frontmatter between --- lines`;
		if (lang) {
			if (lang !== 'es') return `${file}: stories are only translated into es so far`;
			if (!files.has(`${name}.mdx`)) return `${file}: a translation takes the name of the story it translates, and ${name}.mdx is not one`;
			if (!new RegExp(`^original: '?${name}'?$`, 'm').test(front)) return `${file}: needs a line that reads original: ${name}`;
			if (/^ulid:/m.test(front)) return `${file}: a translation has no ulid of its own; it shares its original's thread`;
			continue;
		}
		const found = front.split('\n').flatMap((l) => l.match(/^ulid: '([0-9a-f]{32})'$/)?.[1] ?? []);
		if (found.length !== 1) return `${file}: needs one line that reads ulid: '<32 hex digits>'; node new-story.mjs makes it`;
		const [ulid] = found;
		const other = ulids.get(ulid);
		if (other) return `${other} and ${file} share the ulid ${ulid}`;
		ulids.set(ulid, file);
		if (ledger.get(ulid) !== name) {
			const kept = [...ledger].find(([, n]) => n === name)?.[0];
			return kept ? `${file}: its ulid is ${kept} in story-ids.txt and must not change` : `${file}: ${ulid} is not ${name}'s in story-ids.txt`;
		}
	}
	return undefined;
}

export default function storyFiles(): AstroIntegration {
	return {
		name: 'cityvote-story-files',
		hooks: {
			'astro:config:setup': () => {
				const dir = fileURLToPath(STORIES);
				const files = readdirSync(dir, { recursive: true, withFileTypes: true })
					.filter((e) => !e.isDirectory())
					.map((e) => `${e.parentPath}/${e.name}`.slice(dir.length - 1).replace(/^\/+/, ''))
					.sort();
				const ledger = readLedger(existsSync(LEDGER) ? readFileSync(LEDGER, 'utf8') : '');
				const problem = storyProblem(new Map(files.map((f) => [f, readFileSync(`${dir}${f}`, 'utf8')])), ledger);
				if (problem) throw new Error(problem);
			},
		},
	};
}
