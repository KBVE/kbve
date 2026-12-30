# Droid

<a href="https://kbve.com" style="float: right;"><img width="150" height="50" title="KBVE logo" src="https://kbve.com/assets/images/brand/letter_logo.svg" /></a>

Droid is a lightweight manager for service workers, shared workers, and web workers in modern JavaScript and TypeScript applications.
It simplifies the setup, communication, and lifecycle management of workers, making it easier to offload heavy computations, enable background tasks, and improve the responsiveness of your web apps.
With Droid, you can quickly integrate multi-threaded capabilities into your projects with minimal boilerplate and maximum flexibility.

Droid provides a unified API to register, manage, and communicate with different types of web workers. Whether you are using service workers for offline support, shared workers for cross-tab communication, or web workers for parallel processing, Droid abstracts away the boilerplate and browser inconsistencies. It is designed to be framework-agnostic, making it suitable for use in vanilla JavaScript projects as well as with popular frameworks like React, Vue, or Angular. The library aims to help developers harness the power of multi-threading in the browser with simple, consistent patterns and robust error handling.

<a href="https://kbve.com/application/javascript/#droid" style="float: right;"><img width="250" height="250" title="Droid WebP Logo" src="https://kbve.com/assets/images/brand/npm/droid.webp" /></a>


### Dependencies

Droid requires a few runtime dependencies to provide its full feature set:

- [tslib](https://www.npmjs.com/package/tslib): Runtime library for TypeScript helper functions
- [comlink](https://www.npmjs.com/package/comlink): Simplifies communication with web workers
- [@nanostores/persistent](https://www.npmjs.com/package/@nanostores/persistent): Persistent state management
- [dexie](https://www.npmjs.com/package/dexie): IndexedDB wrapper for browser storage
- [zod](https://www.npmjs.com/package/zod): TypeScript-first schema validation
- [flatbuffers](https://www.npmjs.com/flatbuffers) - Flatbuffers

These dependencies are automatically installed when you add Droid to your project. If you plan to use Droid with specific frameworks or build tools, you may need to install related peer dependencies (such as React, Vue, or Angular) according to your project requirements.

- Optional: TypeScript for type safety and better development experience
- Optional: Framework-specific packages if integrating with React, Vue, Angular, etc.

### Support

For questions, help, or to connect with the community, support can be reached via our [Discord server](https://kbve.com/discord/). Click the badge below to join and get assistance from the KBVE team and other users.

[![Discord](https://img.shields.io/discord/342732838598082562?logo=discord)](https://kbve.com/discord/)


### Examples

[Discord.SH](https://discord.sh/)
[KBVE.com](https://kbve.com/)

### Chores

Preparing to release next batch, trying to resolving the CDN issue, which might still be broken.
Updating the order on the init functions, but we will still have a CDN error that needs to be resolved.
---

## How it resolves

`packages/npm/droid` is the old copy, still used by the projects that have not
moved. This is the current one.

**Resolves to source, not to a build.** The old copy's `package.json` points
`main`/`types` at `./droid.mjs` and `./index.d.ts` — artifacts of a vite build
that lands in `dist/packages/npm/droid`, outside the package. Consumers never hit
them: a `paths` map in the root tsconfig sent `@kbve/droid` to `src/index.ts`
instead. This workspace resolves packages through pnpm `workspace:*` links, so
that map is gone and `exports` points at source directly. Every consumer here
bundles, so TypeScript source is what they want anyway.

The consequence is that this package cannot currently be published — the built
entry points it advertised are not produced by anything in this workspace. The
`files` array was dropped for the same reason. Restoring a publish path means
bringing back a build task and pointing `publishConfig` at its output.

**vite.config.ts dropped, its test settings kept.** It configured a library build
that does not run here, but it also held the vitest config — including
`resolve.alias` entries mapping `/workers/<name>` to source. Those are load-bearing:
`src/index.ts` imports its workers as `?worker&url`, which yields a `/workers/`
URL that nothing else resolves. They live in `vitest.config.ts` now.

One setting was deliberately not carried over. The original set `threads: false`;
vitest 3 spells that as a single shared thread, and under it `droid.spec.ts`
tears down the `window` that `state/toasts.spec.ts` and `state/ui.spec.ts` then
dispatch events on — 22 tests fail on a global they never touched. Each file gets
its own environment here instead.

**Dependencies that were hoisted are declared.** `typescript`, `vitest`,
`@vitest/web-worker`, `jsdom`, `fake-indexeddb`, `@types/node` and `vite` all lived
at the KBVE root. `vite` is here only for ambient types — `src/vite-env.d.ts`
references `vite/client`, which is where `?worker&url` and `import.meta.env` are
declared.

**eslint config and tsconfig.spec.json dropped.** The first extended a root
`eslint.base.config.mjs` and this workspace has no lint stack; the second existed
for TypeScript project references, which are off here and in
`.moon/toolchains.yml` alike.

**`e2e` task dropped.** It delegated to `droid-e2e:e2e`, a separate project that
has not migrated.
