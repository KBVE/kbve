import { bindOnLoad } from './binder';
import { bindRunners } from './runnersBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-runners]', (root) => bindRunners(root));
