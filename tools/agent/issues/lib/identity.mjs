const markerPattern = /<!-- kbve-agent\n([\s\S]*?)\n-->/g;

export function renderMarker({ planId, key, bodyHash, baseSha }) {
  return `<!-- kbve-agent\nschema: 1\nplan: ${planId}\nkey: ${key}\nbody-sha256: ${bodyHash}\nbase-sha: ${baseSha}\n-->`;
}

export function parseMarker(body) {
  const matches = [...body.matchAll(markerPattern)];
  if (matches.length !== 1) throw new Error(`expected one kbve-agent marker, found ${matches.length}`);
  const fields = Object.fromEntries(matches[0][1].split(/\r?\n/).map((line) => {
    const index = line.indexOf(':');
    if (index < 1) throw new Error('malformed kbve-agent marker');
    return [line.slice(0, index).trim(), line.slice(index + 1).trim()];
  }));
  for (const name of ['schema', 'plan', 'key', 'body-sha256', 'base-sha']) {
    if (!fields[name]) throw new Error(`marker is missing ${name}`);
  }
  return fields;
}
