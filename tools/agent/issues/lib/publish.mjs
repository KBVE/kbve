import { digest } from './canonicalize.mjs';
import { planOperations } from './operations.mjs';

export async function publishPlan({ plan, preview, approvedDigest, store, allowUpdate = false, now = () => new Date().toISOString() }) {
  if (!approvedDigest) throw Object.assign(new Error('--approved is required'), { exitCode: 1 });
  const currentDigest = digest(plan);
  if (approvedDigest !== currentDigest || preview.approvedDigest !== currentDigest) {
    throw Object.assign(new Error(`approval digest mismatch: current plan is ${currentDigest}`), { exitCode: 1 });
  }

  const labels = [...new Set([...plan.defaults.labels, ...plan.issues.flatMap((issue) => issue.labels)])];
  await store.preflight({ labels, assignees: plan.defaults.assignees, project: plan.project });
  const operations = await planOperations(preview, plan, store, { allowUpdate });
  const conflicts = operations.filter((item) => item.operation === 'conflict');
  if (conflicts.length) {
    throw Object.assign(new Error(`publication conflicts: ${conflicts.map((item) => `${item.key}: ${item.reason}`).join('; ')}`), { exitCode: 3 });
  }

  const receipt = {
    schemaVersion: 1, planId: plan.planId, repository: plan.repository,
    approvedDigest, startedAt: now(), completedAt: null, result: 'partial', issues: [], errors: [],
  };
  const resolved = new Map();
  try {
    for (const operation of operations) {
      const planIssue = plan.issues.find((issue) => issue.key === operation.key);
      let remote;
      if (operation.operation === 'create') {
        const parent = planIssue.parent ? resolved.get(planIssue.parent) : undefined;
        remote = await store.create(operation, {
          labels: [...new Set([...plan.defaults.labels, ...planIssue.labels])],
          assignees: plan.defaults.assignees,
          parent,
        });
      } else if (operation.operation === 'update') {
        remote = await store.update(operation.existing, operation, {
          labels: [...new Set([...plan.defaults.labels, ...planIssue.labels])],
          assignees: plan.defaults.assignees,
        });
      }
      else remote = operation.existing;
      resolved.set(operation.key, remote);
      const receiptOperation = { create: 'created', update: 'updated', unchanged: 'unchanged' }[operation.operation];
      receipt.issues.push({ key: operation.key, number: remote.number, url: remote.url, operation: receiptOperation });
      await store.ensureProject?.(remote);
      if (planIssue.parent && operation.operation !== 'create') {
        await store.ensureParent?.(resolved.get(planIssue.parent), remote);
      }
    }
    receipt.result = 'complete';
  } catch (error) {
    receipt.errors.push({ message: error.message, retrySafe: true });
    error.exitCode ??= 4;
    error.receipt = receipt;
    throw error;
  } finally {
    receipt.completedAt = now();
  }
  return receipt;
}
