import { readFileSync } from 'node:fs';
import { validateGraph } from './graph.mjs';

const topFields = ['$schema', 'schemaVersion', 'planId', 'repository', 'project', 'generatedFrom', 'defaults', 'issues'];
const issueFields = ['key', 'kind', 'parent', 'title', 'objective', 'scope', 'boundaries', 'acceptanceCriteria', 'verification', 'labels', 'dependsOn'];
const kinds = new Set(['parent', 'implementation', 'research', 'documentation', 'rollout']);

function unknownFields(value, allowed, context) {
  return Object.keys(value ?? {}).filter((key) => !allowed.includes(key)).map((key) => `${context} has unknown field ${key}`);
}

export function readPlan(file) {
  return JSON.parse(readFileSync(file, 'utf8'));
}

export function validatePlan(plan, { projects } = {}) {
  const errors = [];
  if (!plan || typeof plan !== 'object' || Array.isArray(plan)) return ['plan must be an object'];
  errors.push(...unknownFields(plan, topFields, 'plan'));
  if (plan.schemaVersion !== 1) errors.push('schemaVersion must equal 1');
  if (!/^[a-z0-9][a-z0-9-]{2,63}$/.test(plan.planId ?? '')) errors.push('planId is invalid');
  if (plan.repository !== 'KBVE/kbve') errors.push('repository must equal KBVE/kbve');
  if (!plan.generatedFrom?.request || !plan.generatedFrom?.baseRef || !/^[0-9a-f]{7,64}$/.test(plan.generatedFrom?.baseSha ?? '')) errors.push('generatedFrom is incomplete or invalid');
  if (!Array.isArray(plan.defaults?.labels) || !Array.isArray(plan.defaults?.assignees)) errors.push('defaults must contain labels and assignees arrays');
  if (!Array.isArray(plan.issues) || plan.issues.length < 2) return [...errors, 'issues must contain a parent and at least one child'];
  for (const issue of plan.issues) {
    const context = `issue ${issue.key ?? '<unknown>'}`;
    errors.push(...unknownFields(issue, issueFields, context));
    if (!/^[a-z0-9][a-z0-9-]{1,63}$/.test(issue.key ?? '')) errors.push(`${context} has invalid key`);
    if (!kinds.has(issue.kind)) errors.push(`${context} has invalid kind`);
    if (!issue.title || issue.title.length > 100) errors.push(`${context} title must contain 1-100 characters`);
    if (!issue.objective) errors.push(`${context} objective is required`);
    if (!Array.isArray(issue.acceptanceCriteria) || issue.acceptanceCriteria.length === 0) errors.push(`${context} needs acceptance criteria`);
    for (const field of ['projects', 'tasks', 'paths']) if (!Array.isArray(issue.scope?.[field])) errors.push(`${context} scope.${field} must be an array`);
    for (const field of ['include', 'exclude']) if (!Array.isArray(issue.boundaries?.[field])) errors.push(`${context} boundaries.${field} must be an array`);
    for (const field of ['verification', 'labels', 'dependsOn']) if (!Array.isArray(issue[field])) errors.push(`${context} ${field} must be an array`);
    if (projects) for (const id of issue.scope?.projects ?? []) if (!projects[id]) errors.push(`${context} names unknown Moon project ${id}`);
  }
  errors.push(...validateGraph(plan.issues));
  return [...new Set(errors)];
}
