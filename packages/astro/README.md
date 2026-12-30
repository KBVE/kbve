# @kbve/astro

Unified Astro component library with React support and `@kbve/droid` integration.

## Installation

```bash
npm install @kbve/astro @kbve/droid
```

## Usage

### React hooks

```tsx
import { useDroid, useDroidEvents } from '@kbve/astro';

function MyComponent() {
	const { initialized, hasApi, hasEvents, error } = useDroid();

	useDroidEvents('droid-ready', (payload) => {
		console.log('Droid ready at', payload.timestamp);
	});

	if (!initialized) return <div>Loading workers...</div>;
	return <div>Workers ready!</div>;
}
```

### Astro components

```astro
---
import DroidProvider from '@kbve/astro/components/DroidProvider.astro';
import DroidStatus from '@kbve/astro/components/DroidStatus.astro';
---

<DroidProvider>
	<DroidStatus />
	<slot />
</DroidProvider>
```

### Ruffle

```astro
---
import AstroRuffle from '@kbve/astro/components/ruffle/AstroRuffle.astro';
---

<AstroRuffle
	src="/swf/game.swf"
	height={540}
	config={{ autoplay: 'on', splashScreen: false }}
/>
```

`AstroRuffle` loads Ruffle from `https://unpkg.com/@ruffle-rs/ruffle` by
default. Use `cdn="jsdelivr"`, `version="..."`, or `scriptUrl="..."` when a
page needs a pinned or custom CDN endpoint.

---

## Status in this workspace

Migrated from `packages/npm/astro` in `github.com/KBVE/kbve`. `src/`, `shims/` and
`sitemap/` are unchanged; this section records what differs around them.

**Resolves to source.** As with `@kbve/droid`, `package.json` advertised built
artifacts (`./astro.es.js`, `./index.d.ts`) that a vite build produced outside the
package, while consumers actually reached `src/` through a root tsconfig `paths`
map. That map is gone, so all 61 export entries were remapped onto real source
files — `./components/AskamaCard.astro` → `./src/components/AskamaCard.astro`,
`./utils/cn` → `./src/utils/cn.ts`, and so on. `sitemap/*` stayed at the package
root, where it already lived.

The same consequence applies: this cannot be published as-is, because nothing here
builds the entry points it used to advertise. `files` was dropped to match.

**Siblings resolve through pnpm, not tsconfig.** The KBVE `tsconfig.lib.json`
pulled `../chat/src/**/*.ts` into this project's own compilation and pointed
`@kbve/droid` at `dist/packages/npm/droid`. Both are gone: `@kbve/chat` and
`@kbve/droid` are `workspace:*` dependencies, so pnpm links them and moon derives
`dependsOn` from that. The `fileGroups` entry reaching into
`/packages/npm/chat/src/**/*` went with them.

**`noPropertyAccessFromIndexSignature` is off here.** The workspace base tsconfig
sets it and both sibling packages want it, but this one never did. Its components
read `style.container`, `user_metadata.avatar_url` and similar off index
signatures in 36 places. Turning it on would be a refactor of working code
wearing a migration's clothes.

**Dropped.** `vite.config.ts` (a library build that does not run here);
`tsconfig.spec.json` (project references are off); `.verify/` (a standalone vite
harness with its own hand-written droid stub — it duplicates what the real
workspace link now provides); the eslint config (no lint stack yet); and the
`e2e` task, which delegated to `astro-e2e`, not migrated.

**Dependencies are declared, not hoisted.** Everything the source imports —
`gsap`, `marked`, `dexie`, `d3-force`, `lucide-react`, `nanostores` — is a real
dependency now. `react`, `react-dom`, `astro` and `@supabase/supabase-js` stay
peers, since a consumer must supply one copy of each. Versions come from the
workspace catalog.
