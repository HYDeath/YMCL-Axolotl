import assert from 'node:assert/strict'
import test from 'node:test'

import {
	LOOKUP_GAP_MS,
	LOOKUPS_PER_MINUTE,
	SETTLED_FOR_MS,
	useOfficialLinks,
	WEBSITE_VISIT_MS,
} from './use-official-links.ts'

type Link = 'linked' | 'not_linked'
const account = { domainId: 'site', accountId: 'steve' }

function setup() {
	let time = 1_000_000
	const lookups: number[] = []
	const waiting: { until: number; resolve: () => void }[] = []
	const answers: (Link | Error)[] = []
	const links = useOfficialLinks<Link>({
		lookup: async () => {
			lookups.push(time)
			const answer = answers.shift() ?? 'not_linked'
			if (answer instanceof Error) throw answer
			return answer
		},
		isSettled: (link) => link === 'linked',
		describeError: (error) => (error as Error).message,
		now: () => time,
		wait: (milliseconds) =>
			new Promise((resolve) => waiting.push({ until: time + milliseconds, resolve })),
	})

	/** Lets every pending lookup happen, moving the clock from one wait to the next. */
	async function settle() {
		await new Promise((resolve) => setTimeout(resolve))
		while (waiting.length) {
			waiting.sort((a, b) => a.until - b.until)
			const next = waiting.shift()!
			time = Math.max(time, next.until)
			next.resolve()
			await new Promise((resolve) => setTimeout(resolve))
		}
	}

	return { links, lookups, answers, settle, pass: (milliseconds: number) => (time += milliseconds) }
}

test('reopening the dialog finds an account that has been set up meanwhile', async () => {
	const { links, lookups, answers, pass, settle } = setup()
	links.load(account)
	await settle()
	assert.equal(links.stateOf(account)?.link, 'not_linked')

	links.load(account)
	await settle()
	assert.equal(lookups.length, 1)

	answers.push('linked')
	pass(LOOKUP_GAP_MS)
	links.refresh([account])
	assert.deepEqual(links.stateOf(account), { link: 'not_linked', error: null, checking: true })
	await settle()
	assert.deepEqual(links.stateOf(account), { link: 'linked', error: null, checking: false })
})

test('a settled answer is only looked up again once it is old', async () => {
	const { links, lookups, answers, pass, settle } = setup()
	answers.push('linked')
	links.load(account)
	await settle()

	pass(SETTLED_FOR_MS - 1)
	links.refresh([account])
	await settle()
	assert.equal(lookups.length, 1)
	pass(1)
	links.refresh([account])
	await settle()
	assert.equal(lookups.length, 2)
})

test('coming back from the website looks again until the account is set up', async () => {
	const { links, lookups, answers, pass, settle } = setup()
	links.load(account)
	await settle()
	pass(LOOKUP_GAP_MS)
	links.onReturn([account])
	await settle()
	assert.equal(lookups.length, 1, 'the website was not opened')

	links.noteWebsiteOpened()
	links.onReturn([account])
	await settle()
	assert.equal(lookups.length, 2)

	answers.push('linked')
	links.onReturn([account])
	await settle()
	assert.equal(links.stateOf(account)?.link, 'linked')
	links.onReturn([account])
	await settle()
	assert.equal(lookups.length, 3)
})

test('returning long after the website visit does not ask the site', async () => {
	const { links, lookups, pass, settle } = setup()
	links.noteWebsiteOpened()
	pass(WEBSITE_VISIT_MS + 1)
	links.onReturn([account])
	await settle()
	assert.equal(lookups.length, 0)
})

test('impatient clicks share lookups that keep their distance', async () => {
	const { links, lookups, settle } = setup()
	links.load(account)
	await settle()
	for (let round = 0; round < 3; round++) {
		void links.recheck(account)
		void links.recheck(account)
		links.refresh([account])
		await settle()
	}
	assert.equal(lookups.length, 4)
	for (let index = 1; index < lookups.length; index++)
		assert.ok(lookups[index] - lookups[index - 1] >= LOOKUP_GAP_MS)
})

test('several accounts together stay within what the site allows', async () => {
	const { links, lookups, settle } = setup()
	const targets = ['steve', 'alex', 'efe'].map((accountId) => ({ domainId: 'site', accountId }))
	for (let round = 0; round < 8; round++) {
		links.refresh(targets)
		for (const target of targets) void links.recheck(target)
		await settle()
	}
	assert.equal(lookups.length, 24)
	for (const start of lookups) {
		const minute = lookups.filter((time) => time >= start && time < start + 60_000)
		assert.ok(minute.length <= LOOKUPS_PER_MINUTE, `${minute.length} lookups in a minute`)
	}
})

test('a settled answer whose recheck failed is looked up again', async () => {
	const { links, answers, pass, settle } = setup()
	answers.push('linked')
	links.load(account)
	await settle()
	pass(LOOKUP_GAP_MS)
	answers.push(new Error('busy'))
	await links.latest(account)
	assert.deepEqual(links.stateOf(account), { link: 'linked', error: 'busy', checking: false })

	answers.push('linked')
	links.refresh([account])
	await settle()
	assert.deepEqual(links.stateOf(account), { link: 'linked', error: null, checking: false })
})

test('a failed check keeps the last answer and only speaks up when asked', async () => {
	const { links, answers, pass, settle } = setup()
	links.load(account)
	await settle()

	pass(LOOKUP_GAP_MS)
	answers.push(new Error('busy'))
	links.refresh([account])
	await settle()
	assert.deepEqual(links.stateOf(account), { link: 'not_linked', error: null, checking: false })

	answers.push(new Error('busy'))
	const recheck = links.recheck(account)
	await settle()
	assert.equal(await recheck, null)
	assert.deepEqual(links.stateOf(account), {
		link: 'not_linked',
		error: 'busy',
		checking: false,
	})
})

test('a failed first lookup is shown and can be retried', async () => {
	const { links, lookups, answers, pass, settle } = setup()
	answers.push(new Error('offline'))
	links.load(account)
	await settle()
	assert.deepEqual(links.stateOf(account), { link: null, error: 'offline', checking: false })

	links.load(account)
	await settle()
	assert.equal(lookups.length, 1)
	pass(LOOKUP_GAP_MS)
	links.load(account)
	await settle()
	assert.deepEqual(links.stateOf(account), { link: 'not_linked', error: null, checking: false })
})

test('signing in reuses an answer that has just arrived', async () => {
	const { links, lookups, pass } = setup()
	links.load(account)
	assert.equal(await links.latest(account), 'not_linked')
	assert.equal(await links.latest(account), 'not_linked')
	assert.equal(lookups.length, 1)

	pass(LOOKUP_GAP_MS)
	await links.latest(account)
	assert.equal(lookups.length, 2)
})

test('setting the system clock back does not hold up a lookup', async (context) => {
	const waits: number[] = []
	let systemTime = Date.now()
	context.mock.method(Date, 'now', () => systemTime)
	const links = useOfficialLinks<Link>({
		lookup: async () => 'not_linked',
		isSettled: () => false,
		describeError: String,
		wait: async (milliseconds) => void waits.push(milliseconds),
	})
	await links.recheck(account)
	systemTime -= 60 * 60_000
	await links.recheck(account)
	assert.equal(waits.length, 1)
	assert.ok(waits[0] <= LOOKUP_GAP_MS, `waited ${waits[0]} ms`)
	assert.equal(links.stateOf(account)?.checking, false)
})
