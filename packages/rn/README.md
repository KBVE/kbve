# @kbve/rn

KBVE UI kit, mid-port off React Native (#318): auth, hooks, stores, UI
primitives and the dashboard and workflows views still waiting on their
kbve-web ports. It renders through `react-native-web` only; there is no native
build.

Consumed as TypeScript source with no build step. Consumers alias
`react-native` to `react-native-web`, as `vitest.config.ts` does here.

`react` and `react-native` are peer dependencies, so the consuming app owns the
single React version.
