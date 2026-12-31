// Takes the bones out of a rig that are too small to be seen to move, each held as a clip begins by the nearest bone above it that is kept.
import { Matrix3, Matrix4, Quaternion, Vector3 } from 'three';

const local = (n) => new Matrix4().compose(new Vector3(...n.getTranslation()), new Quaternion(...n.getRotation()), new Vector3(...n.getScale()));
const SET = { rotation: 'setRotation', translation: 'setTranslation', scale: 'setScale' };

/**
 * Folds the joints that `keeps` has no use for, by their names, out of the skins of `nodes`, which are all on the same bones, and leaves the rest standing as `clip` begins.
 * What hung on a folded joint loses its clips, or with `carries`, for joints that are still, has them told from the joint it hangs on now, and the skin is left as it was bound.
 */
export function fold(doc, nodes, clip, keeps, carries = false) {
	const rests = carries && placed(doc);
	for (const c of clip.listChannels()) c.getTargetNode()[SET[c.getTargetPath()]](c.getSampler().getOutput().getElement(0, []));
	const joints = nodes[0].getSkin().listJoints();
	if (nodes.some((n) => n.getSkin().listJoints().some((j, i) => j !== joints[i]))) throw new Error('not all on the same bones');
	const stands = placed(doc);
	const kept = joints.filter((j) => keeps(j.getName()));
	const holder = (j) => (kept.includes(j) ? j : holder(j.getParentNode()));
	const own = new Map(nodes.map((n) => [n, stands.get(n).clone().invert()]));
	const seen = new Set();
	for (const node of nodes) {
		const rest = node.getSkin().getInverseBindMatrices();
		const bind = (i) => new Matrix4().fromArray(rest.getElement(i, []));
		const moves = joints.map((j, i) => {
			if (!carries) return own.get(node).clone().multiply(stands.get(j)).multiply(bind(i));
			const to = holder(j);
			return to === j ? new Matrix4() : bind(joints.indexOf(to)).invert().multiply(stands.get(to).clone().invert()).multiply(stands.get(j)).multiply(bind(i));
		});
		for (const p of node.getMesh().listPrimitives()) {
			if (seen.has(p)) continue;
			seen.add(p);
			const [at, normal, bones, weights] = ['POSITION', 'NORMAL', 'JOINTS_0', 'WEIGHTS_0'].map((s) => p.getAttribute(s));
			for (let i = 0; i < at.getCount(); i++) {
				const [b, w] = [bones.getElement(i, []), weights.getElement(i, [])];
				const sum = new Matrix4().multiplyScalar(0);
				const on = new Map();
				b.forEach((j, k) => {
					if (!w[k]) return;
					moves[j].elements.forEach((v, e) => (sum.elements[e] += v * w[k]));
					const to = kept.indexOf(holder(joints[j]));
					on.set(to, (on.get(to) ?? 0) + w[k]);
				});
				at.setElement(i, new Vector3(...at.getElement(i, [])).applyMatrix4(sum).toArray());
				normal.setElement(i, new Vector3(...normal.getElement(i, [])).applyMatrix3(new Matrix3().getNormalMatrix(sum)).normalize().toArray());
				const all = [...on, [0, 0], [0, 0], [0, 0]].slice(0, 4);
				bones.setElement(i, all.map(([j]) => j));
				weights.setElement(i, all.map(([, v]) => v));
			}
		}
	}
	const skins = new Set(nodes.map((n) => n.getSkin()));
	// Those furthest out first, so that what hangs on them has come away before they go.
	for (const j of joints.filter((j) => !kept.includes(j)).reverse()) {
		const to = holder(j);
		for (const c of j.listChildren()) {
			to.addChild(puts(c, stands.get(to).clone().invert().multiply(stands.get(c))));
			if (carries) carry(doc, c, stands.get(to).clone().invert().multiply(stands.get(j)));
			else drop(doc, c);
		}
		drop(doc, j);
		for (const skin of skins) skin.removeJoint(j);
		j.dispose();
	}
	const binds = new Map(nodes.map((n) => [n, kept.flatMap((j) => (carries ? n.getSkin().getInverseBindMatrices().getElement(joints.indexOf(j), []) : own.get(n).clone().multiply(stands.get(j)).invert().toArray()))]));
	for (const node of nodes) {
		const rest = doc.createAccessor().setType('MAT4').setBuffer(doc.getRoot().listBuffers()[0]);
		node.getSkin().setInverseBindMatrices(rest.setArray(Float32Array.from(binds.get(node))));
	}
	// What is fitted to it is fitted as it rests, not as the clip begins.
	if (rests) for (const j of joints.filter((j) => kept.includes(j))) puts(j, (rests.get(j.getParentNode()) ?? new Matrix4()).clone().invert().multiply(rests.get(j)));
	return [joints.length, kept.length];
}

/** Where each node is in the world as it stands. */
function placed(doc) {
	const all = new Map();
	const walk = (n, over) => {
		const at = over.clone().multiply(local(n));
		all.set(n, at);
		n.listChildren().forEach((c) => walk(c, at));
	};
	doc.getRoot().listScenes()[0].listChildren().forEach((n) => walk(n, new Matrix4()));
	return all;
}

function puts(node, m) {
	const [t, r, s] = [new Vector3(), new Quaternion(), new Vector3()];
	m.decompose(t, r, s);
	return node.setTranslation(t.toArray()).setRotation(r.toArray()).setScale(s.toArray());
}

function drop(doc, node) {
	for (const clip of doc.getRoot().listAnimations())
		for (const c of clip.listChannels())
			if (c.getTargetNode() === node) {
				const s = c.getSampler();
				c.dispose();
				s.dispose();
			}
}

/** Has the clips of `node` told from where `by` puts what they were told from. */
function carry(doc, node, by) {
	const [t, r, s] = [new Vector3(), new Quaternion(), new Vector3()];
	by.decompose(t, r, s);
	for (const clip of doc.getRoot().listAnimations())
		for (const c of clip.listChannels()) {
			if (c.getTargetNode() !== node) continue;
			const turns = c.getTargetPath() === 'rotation';
			const was = c.getSampler().getOutput();
			const values = Array.from({ length: was.getCount() }, (_, i) => {
				const v = was.getElement(i, []);
				return turns ? r.clone().multiply(new Quaternion(...v)).normalize().toArray() : new Vector3(...v).applyMatrix4(by).toArray();
			}).flat();
			const now = doc.createAccessor().setType(was.getType()).setBuffer(was.getBuffer()).setNormalized(turns);
			c.getSampler().setOutput(now.setArray(turns ? Int16Array.from(values, (v) => Math.round(v * 32767)) : Float32Array.from(values)));
		}
}

/** The joints of `nodes`' skins, by name, that no clip moves what is on them or below them by as much as `least`, in metres, from where `clip` has it as it begins. */
export function still(doc, nodes, clip, least) {
	const root = doc.getRoot();
	const order = [];
	const walk = (n) => (order.push(n), n.listChildren().forEach(walk));
	root.listScenes()[0].listChildren().forEach(walk);
	const over = new Map(order.flatMap((n) => n.listChildren().map((c) => [c, n])));
	const pose = (of, t) => {
		const set = new Map();
		for (const c of of.listChannels()) set.set(c.getTargetNode(), { ...set.get(c.getTargetNode()), [c.getTargetPath()]: sample(c, t) });
		return new Map(
			order.map((n) => {
				const { translation = n.getTranslation(), rotation = n.getRotation(), scale = n.getScale() } = set.get(n) ?? {};
				return [n, new Matrix4().compose(new Vector3(...translation), new Quaternion(...rotation).normalize(), new Vector3(...scale))];
			}),
		);
	};
	const posed = (own) => {
		const at = new Map();
		for (const n of order) at.set(n, over.has(n) ? at.get(over.get(n)).clone().multiply(own.get(n)) : own.get(n));
		return at;
	};
	const joints = nodes[0].getSkin().listJoints();
	const on = new Map(joints.map((j) => [j, []]));
	for (const node of nodes) {
		const rest = node.getSkin().getInverseBindMatrices();
		for (const p of node.getMesh().listPrimitives()) {
			const [at, bones, weights] = ['POSITION', 'JOINTS_0', 'WEIGHTS_0'].map((s) => p.getAttribute(s));
			for (let i = 0; i < at.getCount(); i++) {
				const w = weights.getElement(i, []);
				bones.getElement(i, []).forEach((j, k) => w[k] && on.get(joints[j]).push([new Vector3(...at.getElement(i, [])).applyMatrix4(new Matrix4().fromArray(rest.getElement(j, []))), w[k]]));
			}
		}
	}
	const below = (n) => [n, ...n.listChildren().flatMap(below)];
	const under = new Map(joints.map((j) => [j, below(j).filter((n) => on.get(n)?.length)]));
	const begins = pose(clip, 0);
	const all = new Set(joints.filter((j) => over.has(j) && joints.includes(over.get(j))));
	for (const c of root.listAnimations()) {
		const end = Math.max(...c.listSamplers().map((s) => s.getInput().getMax([])[0]));
		const looks = Math.ceil(end * 6) + 1;
		for (let i = 0; i < looks; i++) {
			const own = pose(c, (end * i) / Math.max(1, looks - 1));
			const at = posed(own);
			for (const j of all) {
				const off = at.get(over.get(j)).clone().multiply(begins.get(j)).multiply(at.get(j).clone().invert());
				if (under.get(j).some((n) => on.get(n).some(([v, w]) => {
					const is = v.clone().applyMatrix4(at.get(n));
					return is.distanceTo(is.clone().applyMatrix4(off)) * w > least;
				}))) all.delete(j);
			}
		}
	}
	return new Set([...all].map((j) => j.getName()));
}

/** What `channel` sets at `t`, as the game has it between two keys. */
function sample(channel, t) {
	const [times, out] = [channel.getSampler().getInput().getArray(), channel.getSampler().getOutput()];
	const i = times.findLastIndex((v) => v <= t);
	if (i < 0 || i === times.length - 1) return out.getElement(Math.max(i, 0), []);
	const [a, b] = [out.getElement(i, []), out.getElement(i + 1, [])];
	const f = (t - times[i]) / (times[i + 1] - times[i]);
	if (channel.getTargetPath() === 'rotation') return new Quaternion(...a).slerp(new Quaternion(...b), f).toArray();
	return a.map((v, k) => v + (b[k] - v) * f);
}
