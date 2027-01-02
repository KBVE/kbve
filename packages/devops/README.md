# @kbve/devops

Helpers for KBVE's sites and tools: a typed client for the KBVE API, text and
container clean-up, and [zod](https://zod.dev) schemas for Argo CD, telemetry and
the forum.

```bash
npm install @kbve/devops
```

Needs Node 22 or newer. In a browser, import only the last two entries:

| Entry                  | What is in it                                        |
| ---------------------- | ---------------------------------------------------- |
| `@kbve/devops`         | Everything                                           |
| `@kbve/devops/client`  | The KBVE API client                                  |
| `@kbve/devops/argocd`  | Schemas for Argo CD applications and their health    |

## KBVE API

`unwrap` returns the data, or throws a `KbveApiError` with the status.

```ts
import { createKbveClient, withBearerAuth, KbveApiError } from '@kbve/devops/client';

const api = createKbveClient({ baseUrl: 'https://kbve.com' });
api.use(withBearerAuth(() => localStorage.getItem('token')));

export const isSignedOut = (error: unknown) => error instanceof KbveApiError && error.status === 401;
```

## Argo CD

```ts
import { ApplicationListSchema } from '@kbve/devops/argocd';

export function readApplications(answer: unknown) {
	return ApplicationListSchema.parse(answer);
}
```

## Clean-up

```ts
import { sanitizeContainerImage, sanitizeContainerName, sanitizePort } from '@kbve/devops';

sanitizeContainerName('my app!'); // "myapp"
sanitizeContainerImage('ghcr.io/acme/app:1.0'); // unchanged
sanitizePort(8080); // 8080; throws for 22, 80, 443 and anything out of range
```

`sanitizeContainerName` keeps letters, digits and `_`. `sanitizeContainerImage`
also keeps `:`, `/` and `.`, so a name with a dash loses it.

## Moving from 0.1 to 0.2

Gone: `CI_FAILURE_PATTERNS`, `actions`, `buildDispatchManifest`,
`buildDispatchManifestSafe`, `ci`, `findActionInTitleSafe`, `gha` and
`withGitHubRetry`.

## Help

[Discord](https://kbve.com/discord/) · [Issues](https://github.com/KBVE/kbve/issues)

## License

MIT
