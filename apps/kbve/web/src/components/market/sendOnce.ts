import { NOT_SENT } from '@kbve/droid/held-keys';
import { RequestError } from '../dashboard/sessionFetch';

export { heldKeys, idempotencyKey, outcomeUnknown, type HeldKeys } from '@kbve/droid/held-keys';

/** A step the page stopped before anything went to the wallet. */
export const notSent = (message: string) => new RequestError(message, 0, NOT_SENT);
