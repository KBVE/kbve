import { bindOnLoad } from './binder';
import { bindForgejo } from './forgejoBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-forgejo]', (root) => bindForgejo(root));
