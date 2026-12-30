import { bindOnLoad } from './binder';
import { bindArgo } from './argoBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-argo]', (root) => bindArgo(root));
