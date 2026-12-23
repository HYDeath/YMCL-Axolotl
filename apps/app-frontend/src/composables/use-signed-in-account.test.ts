import assert from 'node:assert/strict'
import test from 'node:test'

import { ref } from 'vue'

import { useSignedInAccount } from './use-signed-in-account.ts'

function setup({ selectFails = false } = {}) {
	const site = { id: 'xuanji', name: '璇玑之境' }
	const accounts = ['steve']
	const busy = ref(false)
	const busyWhileSelecting: boolean[] = []
	const announced: string[] = []
	let answer = (_link: string | null) => {}
	let lookups = 0
	const { add } = useSignedInAccount<string, string>({
		busy,
		select: async () => {
			busyWhileSelecting.push(busy.value)
			if (selectFails) throw new Error('not stored')
		},
		siteFor: (accountId) => ({ target: { domainId: site.id, accountId }, name: site.name }),
		lookup: () => {
			lookups++
			return new Promise((resolve) => (answer = resolve))
		},
		isCurrent: ({ domainId, accountId }) => domainId === site.id && accounts.includes(accountId),
		announce: (link, siteName) => announced.push(`${link} on ${siteName}`),
	})
	return {
		add,
		site,
		accounts,
		busy,
		busyWhileSelecting,
		announced,
		answer: async (link: string | null) => {
			answer(link)
			await new Promise((resolve) => setTimeout(resolve))
		},
		lookupCount: () => lookups,
	}
}

test('the other sign-ins are usable while the site has not answered', async () => {
	const { add, busy, busyWhileSelecting, announced, answer, lookupCount } = setup()
	await add('steve')
	assert.deepEqual(busyWhileSelecting, [true])
	assert.equal(busy.value, false)
	assert.equal(lookupCount(), 1)
	assert.deepEqual(announced, [])

	await answer('not linked')
	assert.deepEqual(announced, ['not linked on 璇玑之境'])
})

test('an answer that arrives after switching sites is not announced', async () => {
	const { add, site, announced, answer } = setup()
	await add('steve')
	Object.assign(site, { id: 'other', name: 'Other site' })
	await answer('not linked')
	assert.deepEqual(announced, [])
})

test('a renamed site is announced by the name it was asked under', async () => {
	const { add, site, announced, answer } = setup()
	await add('steve')
	site.name = 'Renamed'
	await answer('not linked')
	assert.deepEqual(announced, ['not linked on 璇玑之境'])
})

test('nothing is announced for a removed account or a failed lookup', async () => {
	const { add, accounts, announced, answer } = setup()
	await add('steve')
	await answer(null)
	await add('steve')
	accounts.length = 0
	await answer('not linked')
	assert.deepEqual(announced, [])
})

test('an account that cannot be selected reports its error and asks no site', async () => {
	const { add, busy, lookupCount } = setup({ selectFails: true })
	await assert.rejects(add('steve'), /not stored/)
	assert.equal(busy.value, false)
	assert.equal(lookupCount(), 0)
})
