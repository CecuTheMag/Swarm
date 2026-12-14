import { expect, it } from 'vitest';
import { markdown } from './markdown';

it('renders code, lists and emphasis, and nothing the model writes as markup', () => {
	expect(markdown('Готово.\n\n```python\ndef f():\n    return 1 < 2\n```')).toBe(
		'<p>Готово.</p><pre data-lang="python"><code>def f():\n    return 1 &lt; 2</code></pre>'
	);
	expect(markdown('- `a.py`\n- **b**')).toBe('<ul><li><code>a.py</code></li><li><b>b</b></li></ul>');
	expect(markdown('1. one\n2. two')).toBe('<ol><li>one</li><li>two</li></ol>');
	expect(markdown('1. one\n```\nx\n```\n2. two')).toBe(
		'<ol><li>one</li></ol><pre><code>x</code></pre><ol start="2"><li>two</li></ol>'
	);
	expect(markdown('<img src=x onerror=alert(1)>')).toBe(
		'<p>&lt;img src=x onerror=alert(1)&gt;</p>'
	);
	expect(markdown('```\n<script>\n```')).toBe('<pre><code>&lt;script&gt;</code></pre>');
});
