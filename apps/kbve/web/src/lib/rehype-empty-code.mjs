import { visit } from 'unist-util-visit';

/**
 * Gives an empty code block an empty text node: rehype-expressive-code reads
 * the first child's type unchecked. Drop when it checks.
 *
 * @type {import('unified').Plugin}
 */
export default function rehypeEmptyCode() {
	return (tree) => {
		visit(tree, 'element', (node, _index, parent) => {
			if (node.tagName !== 'code' || parent?.tagName !== 'pre') return;
			if (!node.children.length) node.children.push({ type: 'text', value: '' });
		});
	};
}
