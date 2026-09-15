import { execFileSync } from 'node:child_process';
import { parseMarker } from './identity.mjs';

function section(body, heading) {
  const escaped = heading.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return body.match(new RegExp(`^## ${escaped}\\n\\n([\\s\\S]*?)(?=^## |^<!-- kbve-agent|(?![\\s\\S]))`, 'm'))?.[1].trim() ?? '';
}

function bullets(value, prefix = '- ') {
  return value.split(/\r?\n/).filter((line) => line.startsWith(prefix)).map((line) => line.slice(prefix.length).trim());
}

export function parseIssueContract(issue) {
  if (!Number.isInteger(issue.number) || !issue.url || !issue.title || !issue.body) throw new Error('issue response is incomplete');
  const marker = parseMarker(issue.body.replaceAll('\r\n', '\n'));
  const moon = bullets(section(issue.body, 'Moon scope'));
  const criteria = bullets(section(issue.body, 'Acceptance criteria'), '- [ ] ');
  const verification = bullets(section(issue.body, 'Verification')).filter((item) => item !== 'Manual review');
  const projects = moon.filter((item) => item.startsWith('Project: ')).map((item) => item.slice(9));
  const tasks = moon.filter((item) => item.startsWith('Task: ')).map((item) => item.slice(6));
  if (!issue.parent) throw new Error(`issue #${issue.number} is a coordination parent, not an actionable child`);
  if (!criteria.length) throw new Error(`issue #${issue.number} has no unchecked acceptance criteria`);
  for (const command of verification) {
    if (!/^moon run [A-Za-z0-9_.-]+:[A-Za-z0-9_.-]+$/.test(command)) throw new Error(`unsupported verification command: ${command}`);
  }
  return {
    schemaVersion: Number(marker.schema), planId: marker.plan, key: marker.key,
    issue: { number: issue.number, url: issue.url, title: issue.title, state: issue.state, parent: issue.parent },
    projects, tasks, acceptanceCriteria: criteria, verification,
    blockers: issue.blockedBy ?? [], pullRequests: issue.closedByPullRequestsReferences ?? [],
  };
}

export function worktreePlan(contract, kind = 'trunk') {
  if (!['atomic', 'trunk'].includes(kind)) throw new Error('worktree kind must be atomic or trunk');
  if (contract.issue.state !== 'OPEN') throw new Error(`issue #${contract.issue.number} is not open`);
  const openBlockers = contract.blockers.filter((issue) => issue.state !== 'CLOSED');
  if (openBlockers.length) throw new Error(`issue #${contract.issue.number} is blocked by ${openBlockers.map((issue) => `#${issue.number}`).join(', ')}`);
  const slug = contract.key.replace(/[^a-z0-9-]/g, '-').replace(/-+/g, '-').slice(0, 24).replace(/-$/, '');
  const task = `issue-${contract.issue.number}-${slug}`;
  return {
    repository: 'KBVE/kbve', base: 'origin/dev', issue: contract.issue.number, kind, task,
    command: kind === 'atomic' ? ['./kbve.sh', '-atomic', task] : ['./kbve.sh', '-worktree', task],
  };
}

export function runVerification(contract, { run = execFileSync } = {}) {
  const results = [];
  for (const command of contract.verification) {
    const target = command.slice('moon run '.length);
    try {
      run('moon', ['run', target], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
      results.push({ command, target, status: 'passed' });
    } catch (error) {
      results.push({ command, target, status: 'failed', exitCode: error.status ?? 1, error: error.stderr?.trim() || error.message });
    }
  }
  return {
    schemaVersion: 1, issue: contract.issue.number,
    result: results.every((item) => item.status === 'passed') ? 'passed' : 'failed', results,
    unverifiedCriteria: contract.acceptanceCriteria,
  };
}

export function renderPrMetadata({ contract, title, summary, verification, doclinks = '', partial = false, acceptanceReviewed = false }) {
  if (!title || !summary) throw new Error('title and summary are required');
  if (verification.issue !== contract.issue.number) throw new Error('verification receipt belongs to another issue');
  if (!partial && verification.result !== 'passed') throw new Error('cannot close an issue with failed verification');
  if (!partial && verification.unverifiedCriteria?.length && !acceptanceReviewed) {
    throw new Error('acceptance criteria must be reviewed before closing the issue');
  }
  if (doclinks.trim()) {
    if (!doclinks.trim().startsWith('## Docs')) throw new Error('documentation links must use the generated Docs block');
    const urls = [...doclinks.matchAll(/\]\((https?:\/\/[^)]+)\)/g)].map((match) => match[1]);
    if (!urls.length || urls.some((url) => !url.startsWith('https://kbve.com/'))) {
      throw new Error('documentation links must point to live kbve.com pages');
    }
  }
  const evidence = verification.results.length
    ? verification.results.map((item) => `- \`${item.command}\` — ${item.status}`).join('\n')
    : '- No automated Moon tasks were declared; manual acceptance review is required.';
  const keyword = partial ? 'Refs' : 'Closes';
  const body = `## Summary\n\n- ${summary}\n\n## Verification\n\n${evidence}\n\n${keyword} #${contract.issue.number}${doclinks ? `\n\n${doclinks.trim()}` : ''}`;
  return { base: 'dev', title, body, closeMode: keyword.toLowerCase(), issue: contract.issue.number };
}
