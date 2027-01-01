// The static-analysis lane. Other tasks have workflows with the credentials
// or tools they need. check-links builds the site to validate real output.
const CI_TASKS = new Set([
    'lint',
    'test',
    'typecheck',
    'check',
    'format',
    'check-links',
    'check-core',
    'check-wasm',
    'server-clippy',
    'server-test',
    'zone-test',
    'zone-clippy',
]);

export function ciTask(project, id) {
    // The historical check is live; its offline counterpart belongs in CI.
    if (project === 'release-watch' && id === 'check') return false;
    if (project === 'release-watch' && id === 'check-offline') return true;
    return CI_TASKS.has(id);
}
