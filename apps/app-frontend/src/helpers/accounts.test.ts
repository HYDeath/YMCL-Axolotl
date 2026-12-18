import assert from 'node:assert/strict'
import test from 'node:test'

import { accountsForDomain, rolesWithoutAccount } from './accounts.ts'

const roots = {
	first: ['https://first.example/authlib-injector', 'https://first.example/yggdrasil'],
	second: ['https://second.example/yggdrasil'],
}
const accounts = [
	{ id: 'microsoft', account_type: 'microsoft' },
	{ id: 'offline', account_type: 'offline' },
	{
		id: 'first-a',
		account_type: 'yggdrasil',
		yggdrasil: { api_root: 'https://first.example/authlib-injector/' },
	},
	{
		id: 'first-b',
		account_type: 'yggdrasil',
		yggdrasil: { api_root: 'https://first.example/yggdrasil' },
	},
	{
		id: 'second',
		account_type: 'yggdrasil',
		yggdrasil: { api_root: 'https://second.example/yggdrasil' },
	},
	{
		id: 'personal-ygg',
		account_type: 'yggdrasil',
		yggdrasil: { api_root: 'https://skins.example/yggdrasil' },
	},
]

test('switching domains scopes Minecraft profiles to that domain service', () => {
	assert.deepEqual(
		accountsForDomain(accounts, roots, 'first').map((account) => account.id),
		['microsoft', 'first-a', 'first-b'],
	)
	assert.deepEqual(
		accountsForDomain(accounts, roots, 'second').map((account) => account.id),
		['microsoft', 'second'],
	)
	assert.deepEqual(
		accountsForDomain(accounts, roots, 'unknown').map((account) => account.id),
		['microsoft'],
	)
	assert.equal(accounts.length, 6)
})

test('personal accounts exclude joined domain profiles and keep other account types', () => {
	assert.deepEqual(
		accountsForDomain(accounts, roots, null).map((account) => account.id),
		['microsoft', 'offline', 'personal-ygg'],
	)
})

test('domains never show offline or other services profiles', () => {
	const ids = accountsForDomain(accounts, roots, 'first').map((account) => account.id)
	assert.ok(!ids.includes('offline'))
	assert.ok(!ids.includes('personal-ygg'))
	assert.ok(!ids.includes('second'))
})

test('only site roles without a signed-in account are offered separately', () => {
	const roles = [
		{ id: '0011223344556677889900aabbccddee', name: 'Signed' },
		{ id: 'ffeeddccbbaa00998877665544332211', name: 'Other' },
	]
	const signedIn = [
		{ account_type: 'yggdrasil', profile: { id: '00112233-4455-6677-8899-00AABBCCDDEE' } },
		{ account_type: 'microsoft', profile: { id: 'ffeeddccbbaa00998877665544332211' } },
	]
	assert.deepEqual(
		rolesWithoutAccount(roles, signedIn).map((role) => role.name),
		['Other'],
	)
})
