// Folds the bones of `horse.glb` that no clip moves it by into those they hang on: `horse.mjs` ends with it.
import { statSync } from 'node:fs';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { prune } from '@gltf-transform/functions';
import { fold, still } from './fold.mjs';

const FILE = process.argv[2] ?? join(import.meta.dirname, '../public/models/horse.glb');
/** How far a bone may move its skin and not be missed, in metres. Its lips want 2 mm, and are seen as it eats. */
const LEAST = 0.0005;
/** Still ones that the game asks for: its reins lie over the nose, and what strikes it is told by shapes fitted between bones, which without these would take in the air about them. */
const ASKED = /^(c_nose_0[123]_x|c_tail_06_x|c_ear_02_[lr]|c_skull_0[123]_x|c_lips_(top|bot)_x|c_teeth_top_[xlr]|c_teeth_bot_x)$/;
const doc = await new NodeIO().read(FILE);
const root = doc.getRoot();
const skinned = root.listNodes().filter((n) => n.getSkin());
const idle = root.listAnimations().find((a) => a.getName() === 'Idle');
const names = still(doc, skinned, idle, LEAST);
console.log('bones', fold(doc, skinned, idle, (name) => ASKED.test(name) || !names.has(name), true).join(' to '));
await doc.transform(prune({ keepLeaves: true }));
await new NodeIO().write(FILE, doc);
console.log(`${FILE}: ${(statSync(FILE).size / 1024).toFixed(0)} KB`);
