import { digest } from './canonicalize.mjs';
import { resolveReferences } from './docs.mjs';
import { topologicalIssues } from './graph.mjs';
import { renderIssueBody } from './issue-body.mjs';

export function renderPlan(plan, docs, projects) {
  const approvedDigest = digest(plan);
  const issues = topologicalIssues(plan.issues).map((issue) => {
    const { references, warnings } = resolveReferences(issue, docs, projects, { coordination: issue.kind === 'parent' });
    return { key: issue.key, kind: issue.kind, title: issue.title, operation: 'create', references, warnings, body: renderIssueBody(plan, issue, references) };
  });
  return { schemaVersion: 1, planId: plan.planId, repository: plan.repository, approvedDigest, issues };
}

export function renderPreviewMarkdown(preview) {
  const issues = preview.issues.map((issue) => `### ${issue.title}\n\nOperation: **${issue.operation}**\n\n${issue.body}`).join('\n\n---\n\n');
  return `# Issue plan: ${preview.planId}\n\nRepository: ${preview.repository}\n\nDigest: \`${preview.approvedDigest}\`\n\n${issues}\n`;
}
