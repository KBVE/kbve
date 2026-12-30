import { bindOnLoad } from './binder';
import { bindWorkflows } from './workflowsBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-workflows]', (root) => bindWorkflows(root));
