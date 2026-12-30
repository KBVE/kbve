// Starts a story: writes web/src/content/stories/<name>.mdx as a draft, with the
// ulid its forum thread will have.
//   node new-story.mjs <name>

import { appendFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { LEDGER, readLedger } from './web/src/lib/story-files.ts';
import { newUlid } from './web/src/lib/ulid.ts';

const name = process.argv[2];
if (!/^[a-z0-9]+(-[a-z0-9]+)*$/.test(name ?? '')) throw new Error('give the story a name like boston-parking-vote');
const dir = new URL('./web/src/content/stories/', import.meta.url);
if (existsSync(new URL(`${name}.mdx`, dir))) throw new Error(`${name} is already a story`);
if ([...readLedger(readFileSync(LEDGER, 'utf8')).values()].includes(name)) throw new Error(`${name} was a story; its address is not used again`);
const ulid = newUlid();

const file = new URL(`${name}.mdx`, dir);
writeFileSync(
	file,
	`---
ulid: '${ulid}'
title: ''
description: ''
summary: ''
topics: [government]
published: ${new Date().toISOString().slice(0, 10)}
authors:
    - name: '@h0lybyte'
made: person
draft: true
forum:
    space: civics
sources: []
---

`,
	{ flag: 'wx' },
);
appendFileSync(LEDGER, `${ulid} ${name}\n`);
console.log(`started ${file.pathname}; write its title, description and summary`);
