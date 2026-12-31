# <one-line goal>

## Goal

<What should be true when this is done, in one or two sentences.>

## In scope

- `<path>:<120-180>`: <what changes there; the range is the lines to read first>

Do not read: `<a long neighbour the work does not need>`.

Touch nothing outside these paths. If the work needs another file, stop and
say which in `blocked_on`.

## Contract

<The exact shape of the result: function signatures, types, field names, file
format. Paste the definitions inline; do not make agy go find them.>

## Example

<One worked input and its expected output.>

## Rules

- <What is the source of truth; what must be preserved verbatim.>
- <When not to act: missing data, ambiguous input.>
- Edit existing files with Edit; do not rewrite them with Write.
- Do not invent data; every fact traces back to the repo.

## Done when

`<validator command>` passes. Run it yourself before answering; set `done`
to false if it does not pass. A migration also needs its
`migration-tests/<name>.test.sql`, and `moon run sql:test-changed` as the validator. It takes about <N minutes>.
