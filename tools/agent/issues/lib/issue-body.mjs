import { createHash } from 'node:crypto';
import { renderMarker } from './identity.mjs';

const bullets = (values, fallback = 'None') => values.length ? values.map((value) => `- ${value}`).join('\n') : `- ${fallback}`;
const checks = (values) => values.map((value) => `- [ ] ${value}`).join('\n');

export function renderIssueBody(plan, issue, references) {
  const sections = [
    `## Objective\n\n${issue.objective}`,
    `## Moon scope\n\n${bullets(issue.scope.projects.map((id) => `Project: ${id}`))}\n${bullets(issue.scope.tasks.map((id) => `Task: ${id}`), 'No declared tasks')}`,
    `## KBVE references\n\n${bullets(references.map((ref) => `[${ref.title}](${ref.url})`), 'No documented page matched this scope')}`,
    `## Dependencies\n\n${issue.parent ? `- Parent: ${issue.parent}` : '- Root coordination issue'}\n${bullets(issue.dependsOn.map((key) => `Blocked by: ${key}`), 'No blocking issues')}`,
    `## Implementation boundaries\n\n### Include\n\n${bullets(issue.boundaries.include)}\n\n### Exclude\n\n${bullets(issue.boundaries.exclude)}`,
    `## Acceptance criteria\n\n${checks(issue.acceptanceCriteria)}`,
    `## Verification\n\n${bullets(issue.verification, 'Manual review')}`,
  ];
  const generated = `${sections.join('\n\n')}\n`;
  const bodyHash = createHash('sha256').update(generated).digest('hex');
  return `${generated}\n${renderMarker({ planId: plan.planId, key: issue.key, bodyHash, baseSha: plan.generatedFrom.baseSha })}`;
}
