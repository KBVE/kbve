import { bindOnLoad } from './binder';
import { bindRows } from './rowsBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-rows]', (root) => bindRows(root));
