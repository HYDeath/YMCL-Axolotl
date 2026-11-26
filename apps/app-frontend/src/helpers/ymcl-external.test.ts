import assert from 'node:assert/strict'
import { test } from 'node:test'

import { externalProviderKind, externalProviderLabel } from './ymcl-external.ts'

test('generic protocol types fall back to the provider code', () => {
	assert.equal(externalProviderKind('qq-oauth', 'oauth2'), 'qq')
	assert.equal(externalProviderKind('microsoft', 'oauth2'), 'microsoft')
	assert.equal(externalProviderKind('cas', 'oauth2'), 'other')
})

test('specific platform types win over the code', () => {
	assert.equal(externalProviderKind('social', 'qq'), 'qq')
	assert.equal(externalProviderKind('social', 'wx'), 'wechat')
	assert.equal(externalProviderKind('social', 'msa'), 'microsoft')
})

test('codes only match whole segments', () => {
	assert.equal(externalProviderKind('qqbot-bridge'), 'other')
	assert.equal(externalProviderKind('login.qq'), 'qq')
	assert.equal(externalProviderKind('msa'), 'microsoft')
})

test('labels use the brand for known platforms and the name otherwise', () => {
	assert.equal(externalProviderLabel('qq-oauth', 'oauth2', 'QQ 互联'), 'QQ')
	assert.equal(externalProviderLabel('microsoft', 'oauth2', '微软账号'), 'Microsoft')
	assert.equal(externalProviderLabel('cas', 'oauth2', '校园统一认证'), '校园统一认证')
	assert.equal(externalProviderLabel('cas', null, ''), 'cas')
})
