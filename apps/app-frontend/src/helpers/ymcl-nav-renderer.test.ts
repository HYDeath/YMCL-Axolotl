import assert from 'node:assert/strict'
import test from 'node:test'

import { normalizeRendererId } from './ymcl-nav.ts'

test('changelog pages resolve to the built-in changelog renderer', () => {
	assert.equal(normalizeRendererId('changelog'), 'changelog')
	assert.equal(normalizeRendererId('changelogs'), 'changelog')
	assert.equal(normalizeRendererId('article-list'), 'article-list')
})
