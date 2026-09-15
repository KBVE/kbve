import { parseMarker } from './identity.mjs';

export function classifyIssue(expected, matches, { allowUpdate = false } = {}) {
  if (matches.length > 1) return { operation: 'conflict', reason: 'duplicate stable identity' };
  if (matches.length === 0) return { operation: 'create' };
  const existing = matches[0];
  try {
    const marker = parseMarker(existing.body);
    const expectedMarker = parseMarker(expected.body);
    if (marker.plan !== expectedMarker.plan || marker.key !== expectedMarker.key) {
      return { operation: 'conflict', reason: 'stable identity mismatch', existing };
    }
    if (existing.title === expected.title && existing.body.replaceAll('\r\n', '\n') === expected.body.replaceAll('\r\n', '\n')) {
      return { operation: 'unchanged', existing };
    }
    if (!allowUpdate) return { operation: 'conflict', reason: 'existing issue was modified', existing };
    return { operation: 'update', existing };
  } catch (error) {
    return { operation: 'conflict', reason: error.message, existing };
  }
}

export async function planOperations(preview, plan, store, options = {}) {
  const operations = [];
  for (const expected of preview.issues) {
    const matches = await store.findByIdentity(plan.planId, expected.key);
    operations.push({ ...expected, ...classifyIssue(expected, matches, options) });
  }
  return operations;
}
