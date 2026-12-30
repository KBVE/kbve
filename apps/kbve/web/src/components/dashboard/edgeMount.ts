import { bindOnLoad } from './binder';
import { bindEdge } from './edgeBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-edge]', (root) => bindEdge(root));
