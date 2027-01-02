# @kbve/droid

Runs a web app's storage, sockets and canvas drawing in workers, shared between its
tabs, and keeps the small state a page needs: toasts, dialogs, sign-in and profile.

```bash
npm install @kbve/droid
```

It is for browsers, and expects a bundler that understands
`new URL('./worker.js', import.meta.url)`, such as Vite or webpack 5. Add
`@supabase/supabase-js` if you use the Supabase gateway.

## Start it

```ts
import { droid, DroidEvents, workerURLs } from '@kbve/droid';

DroidEvents.on('droid-ready', ({ timestamp }) => console.log('ready', timestamp));

await droid({ workerURLs, initTimeout: 10_000 });
```

`workerURLs` points at the workers in this package. Without it, droid looks for them
at `/workers/<name>` on your site.

## Events

`DroidEvents` is typed, and checks every payload. Each event is also sent on
`window`, so code outside your bundle can listen.

```ts
import { DroidEvents } from '@kbve/droid';

DroidEvents.on('toast-added', (toast) => console.log(toast.message));
```

## State

The state lives in [nanostores](https://github.com/nanostores/nanostores), so it
works with any framework. Each part has its own small entry.

```ts
import { $toasts, addToast, removeToast } from '@kbve/droid/state/toasts';
import { $auth } from '@kbve/droid/state/auth';

$toasts.subscribe((toasts) => console.log(Object.keys(toasts).length));
addToast({ id: 'saved', message: 'Saved', severity: 'success', duration: 3000 });
removeToast('saved');

$auth.subscribe((auth) => console.log(auth.tone));
```

## Storage

`droidStorage()` waits for droid and returns its IndexedDB store, which runs in the
shared worker. It is `null` on a server, or if droid is not ready in time.

```ts
import { droidStorage } from '@kbve/droid/storage';

const storage = await droidStorage();
const token = await storage?.getAuthToken('example');
console.log(token);
```

## Entries

| Entry                                                          | What is in it                                                       |
| -------------------------------------------------------------- | ------------------------------------------------------------------- |
| `@kbve/droid`                                                  | Everything                                                          |
| `@kbve/droid/state/auth`, `staff`, `toasts`, `tooltip`, `bento` | One part of the state                                               |
| `@kbve/droid/storage`                                          | The shared store                                                    |
| `@kbve/droid/session-ended`                                    | Tells every tab that a session is over                              |
| `@kbve/droid/held-keys`                                        | Idempotency keys that outlive a retry                               |
| `@kbve/droid/lib/workers/*`                                    | The worker sources, for a bundler that builds them itself           |

## Help

[Discord](https://kbve.com/discord/) · [Issues](https://github.com/KBVE/kbve/issues)

## License

MIT
