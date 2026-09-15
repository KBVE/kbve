export function validateGraph(issues) {
  const errors = [];
  const byKey = new Map();
  for (const issue of issues) {
    if (byKey.has(issue.key)) errors.push(`duplicate issue key: ${issue.key}`);
    byKey.set(issue.key, issue);
  }

  const parents = issues.filter((issue) => issue.kind === 'parent');
  if (parents.length !== 1) errors.push(`expected exactly one parent issue, found ${parents.length}`);
  const root = parents[0];
  if (root?.parent) errors.push(`parent issue ${root.key} cannot have a parent`);

  for (const issue of issues) {
    if (issue !== root && !issue.parent) errors.push(`issue ${issue.key} must name its parent`);
    if (issue.parent && !byKey.has(issue.parent)) errors.push(`issue ${issue.key} has unknown parent ${issue.parent}`);
    for (const dependency of issue.dependsOn ?? []) {
      if (!byKey.has(dependency)) errors.push(`issue ${issue.key} has unknown dependency ${dependency}`);
      if (dependency === issue.key) errors.push(`issue ${issue.key} cannot depend on itself`);
    }
  }

  const visiting = new Set();
  const visited = new Set();
  const visit = (key) => {
    if (visiting.has(key)) {
      errors.push(`dependency cycle includes ${key}`);
      return;
    }
    if (visited.has(key) || !byKey.has(key)) return;
    visiting.add(key);
    for (const dependency of byKey.get(key).dependsOn ?? []) visit(dependency);
    visiting.delete(key);
    visited.add(key);
  };
  for (const key of byKey.keys()) visit(key);
  return [...new Set(errors)];
}

export function topologicalIssues(issues) {
  const byKey = new Map(issues.map((issue) => [issue.key, issue]));
  const result = [];
  const visited = new Set();
  const visit = (issue) => {
    if (visited.has(issue.key)) return;
    visited.add(issue.key);
    for (const key of [...(issue.dependsOn ?? [])].sort()) visit(byKey.get(key));
    result.push(issue);
  };
  const parent = issues.find((issue) => issue.kind === 'parent');
  if (parent) visit(parent);
  for (const issue of [...issues].sort((a, b) => a.key.localeCompare(b.key))) visit(issue);
  return result;
}
