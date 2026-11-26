import assert from 'node:assert/strict'
import { test } from 'node:test'

import { isYaoguangDomain, matchesYaoguangDomain, parseYaoguangOrigins } from './yaoguang-domain.ts'

const rules = parseYaoguangOrigins('https://www.yaoguang.example, mc.yaoguang.example\nbad_host!, ftp://x')

test('parses origins and bare hosts, dropping malformed entries', () => {
	assert.deepEqual(rules, [
		{ origin: 'https://www.yaoguang.example', host: 'www.yaoguang.example' },
		{ origin: null, host: 'mc.yaoguang.example' },
	])
	assert.deepEqual(parseYaoguangOrigins(undefined), [])
})

test('matches a full origin exactly, including scheme and port', () => {
	assert.equal(matchesYaoguangDomain({ origin: 'https://www.yaoguang.example/' }, rules), true)
	assert.equal(matchesYaoguangDomain({ origin: 'http://www.yaoguang.example' }, rules), false)
	assert.equal(matchesYaoguangDomain({ origin: 'https://www.yaoguang.example:8443' }, rules), false)
})

test('matches a bare host on any scheme or port', () => {
	assert.equal(matchesYaoguangDomain({ origin: 'http://MC.yaoguang.example:18000' }, rules), true)
	assert.equal(matchesYaoguangDomain({ origin: 'https://evil.mc.yaoguang.example' }, rules), false)
})

test('other domains, the personal domain and missing origins use the stock home', () => {
	assert.equal(matchesYaoguangDomain({ origin: 'https://other.example' }, rules), false)
	assert.equal(
		matchesYaoguangDomain({ origin: 'https://www.yaoguang.example', is_personal: true }, rules),
		false,
	)
	assert.equal(matchesYaoguangDomain({ origin: null }, rules), false)
	assert.equal(matchesYaoguangDomain(null, rules), false)
	assert.equal(matchesYaoguangDomain({ origin: 'not a url' }, rules), false)
})

test('nothing matches when no allowlist is configured', () => {
	assert.equal(matchesYaoguangDomain({ origin: 'https://www.yaoguang.example' }, []), false)
	assert.equal(isYaoguangDomain({ origin: 'https://www.yaoguang.example' }), false)
})
