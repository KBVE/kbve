import { bindOnLoad } from './binder';
import { bindInventory } from './inventoryBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-inventory]', (root) => bindInventory(root));
