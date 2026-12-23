import assert from 'node:assert/strict'
import test from 'node:test'

import { useMicrosoftLogin } from './use-microsoft-login.ts'

function setup() {
	const attempts: {
		id: number
		useBrowser: boolean
		resolve: (account: string | null) => void
		reject: (error: Error) => void
	}[] = []
	let cancelResult = true
	const login = useMicrosoftLogin<string>({
		start: (id, useBrowser) =>
			new Promise((resolve, reject) => {
				attempts.push({ id, useBrowser, resolve, reject })
			}),
		cancel: async () => cancelResult,
	})
	return {
		login,
		attempts,
		setCancelResult: (value: boolean) => (cancelResult = value),
	}
}

async function settle() {
	await new Promise((resolve) => setTimeout(resolve))
}

test('closing the sign-in window returns to idle', async () => {
	const { login, attempts } = setup()
	const result = login.start()
	await settle()
	assert.equal(login.phase.value, 'window')
	attempts[0].resolve(null)
	assert.equal(await result, null)
	assert.equal(login.phase.value, 'idle')
})

test('cancelling a browser sign-in returns to idle before the backend call settles', async () => {
	const { login, attempts } = setup()
	void login.start()
	await settle()
	login.onPhase({ attemptId: attempts[0].id, phase: 'browser' })
	assert.equal(login.phase.value, 'browser')
	assert.equal(await login.cancel(), true)
	assert.equal(login.phase.value, 'idle')
})

test('reopening replaces the browser sign-in and ignores its late return and events', async () => {
	const { login, attempts } = setup()
	const first = login.start()
	await settle()
	login.onPhase({ attemptId: attempts[0].id, phase: 'browser' })
	const second = login.start()
	await settle()
	assert.equal(attempts.length, 2)

	login.onPhase({ attemptId: attempts[0].id, phase: 'browser' })
	attempts[0].resolve(null)
	assert.equal(await first, null)
	assert.equal(login.phase.value, 'window')

	login.onPhase({ attemptId: attempts[1].id, phase: 'finishing' })
	attempts[1].resolve('account')
	assert.equal(await second, 'account')
	assert.equal(login.phase.value, 'idle')
})

test('a replaced sign-in does not report its late error', async () => {
	const { login, attempts } = setup()
	const first = login.start()
	await settle()
	login.onPhase({ attemptId: attempts[0].id, phase: 'browser' })
	await login.cancel()
	attempts[0].reject(new Error('late'))
	assert.equal(await first, null)
})

test('an approved sign-in is not replaced when it can no longer be cancelled', async () => {
	const { login, attempts, setCancelResult } = setup()
	const first = login.start()
	await settle()
	login.onPhase({ attemptId: attempts[0].id, phase: 'browser' })
	setCancelResult(false)
	assert.equal(await login.start(), null)
	assert.equal(attempts.length, 1)
	attempts[0].resolve('account')
	assert.equal(await first, 'account')
	assert.equal(login.phase.value, 'idle')
})

test('a failed sign-in reports its error and returns to idle', async () => {
	const { login, attempts } = setup()
	const result = login.start()
	await settle()
	attempts[0].reject(new Error('failed'))
	await assert.rejects(result, /failed/)
	assert.equal(login.phase.value, 'idle')
})

test('only a sign-in started for the browser asks the backend for it', async () => {
	const { login, attempts } = setup()
	void login.start()
	await settle()
	login.onPhase({ attemptId: attempts[0].id, phase: 'browser' })
	void login.start(true)
	await settle()
	assert.deepEqual(
		attempts.map(({ useBrowser }) => useBrowser),
		[false, true],
	)
})
