import assert from 'node:assert/strict'
import test from 'node:test'

import {
	type DeviceLoginEvent,
	type DeviceLoginOutcome,
	useDeviceLogin,
} from './use-device-login.ts'

const CODE: DeviceLoginEvent = {
	type: 'code',
	user_code: 'ABCD1234',
	verification_uri: 'https://www.microsoft.com/link',
}

function setup({ copyFails = false } = {}) {
	const attempts: {
		emit: (event: DeviceLoginEvent) => void
		resolve: (outcome: DeviceLoginOutcome<string>) => void
		reject: (error: Error) => void
	}[] = []
	const actions: string[] = []
	let cancelResult = false
	const login = useDeviceLogin<string>({
		signIn: (emit) =>
			new Promise((resolve, reject) => {
				attempts.push({ emit, resolve, reject })
			}),
		cancel: async () => {
			actions.push('cancel')
			return cancelResult
		},
		copy: async (code) => {
			if (copyFails) throw new Error('clipboard unavailable')
			actions.push(`copy ${code}`)
		},
		open: async (url) => {
			actions.push(`open ${url}`)
		},
		dismiss: () => actions.push('dismiss'),
	})
	actions.length = 0
	cancelResult = true
	return {
		login,
		attempts,
		actions,
		setCancelResult: (value: boolean) => (cancelResult = value),
	}
}

async function settle() {
	await new Promise((resolve) => setTimeout(resolve))
}

test('opening the page copies the code first and says so', async () => {
	const { login, attempts, actions } = setup()
	void login.start()
	assert.equal(login.phase.value, 'starting')
	await settle()
	attempts[0].emit(CODE)
	assert.equal(login.phase.value, 'waiting')
	assert.equal(login.copied.value, null)

	await login.openVerification()
	assert.deepEqual(actions, ['copy ABCD1234', 'open https://www.microsoft.com/link'])
	assert.equal(login.copied.value, true)
})

test('a failed copy still opens the page and leaves the code on screen', async () => {
	const { login, attempts, actions } = setup({ copyFails: true })
	void login.start()
	await settle()
	attempts[0].emit(CODE)

	await login.openVerification()
	assert.deepEqual(actions, ['open https://www.microsoft.com/link'])
	assert.equal(login.copied.value, false)
	assert.equal(login.code.value?.user_code, 'ABCD1234')
	assert.equal(login.phase.value, 'waiting')
})

test('an approval shows that the sign-in is being finished', async () => {
	const { login, attempts } = setup()
	const result = login.start()
	await settle()
	attempts[0].emit(CODE)
	attempts[0].emit({ type: 'approved' })
	assert.equal(login.phase.value, 'finishing')
	attempts[0].resolve({ status: 'signed_in', credentials: 'account' })
	assert.equal(await result, 'account')
	assert.equal(login.phase.value, 'idle')
})

test('a late result of a cancelled sign-in does not sign in', async () => {
	const { login, attempts } = setup()
	const result = login.start()
	await settle()
	attempts[0].emit(CODE)
	await login.cancel()
	assert.equal(login.phase.value, 'idle')

	attempts[0].emit({ type: 'approved' })
	assert.equal(login.phase.value, 'idle')
	attempts[0].resolve({ status: 'signed_in', credentials: 'late' })
	assert.equal(await result, null)
})

test('an account the backend has already stored is still reported', async () => {
	const { login, attempts, actions, setCancelResult } = setup()
	const result = login.start()
	await settle()
	attempts[0].emit(CODE)
	setCancelResult(false)
	await login.cancel()
	attempts[0].resolve({ status: 'signed_in', credentials: 'account' })
	assert.equal(await result, 'account')
	assert.deepEqual(actions, ['cancel'], 'the dialog was closed by the player')
	assert.equal(login.phase.value, 'idle')
})

test('a new attempt ignores everything the previous one still sends', async () => {
	const { login, attempts } = setup()
	const first = login.start()
	await settle()
	attempts[0].emit(CODE)
	void login.cancel()
	void login.start()
	await settle()
	assert.equal(attempts.length, 2)

	attempts[0].emit({ type: 'approved' })
	attempts[0].resolve({ status: 'cancelled' })
	assert.equal(await first, null)
	assert.equal(login.phase.value, 'starting')
	attempts[1].emit(CODE)
	assert.equal(login.phase.value, 'waiting')
})

test('closing before the request is sent does not ask for a code', async () => {
	const { login, attempts } = setup()
	const result = login.start()
	void login.cancel()
	assert.equal(await result, null)
	await settle()
	assert.equal(attempts.length, 0)
	assert.equal(login.phase.value, 'idle')
})

test('a reloaded interface ends the sign-in it left behind before starting one', async () => {
	const actions: string[] = []
	let cancelled = () => {}
	const login = useDeviceLogin<string>({
		signIn: async () => {
			actions.push('sign in')
			return { status: 'signed_in', credentials: 'account' }
		},
		cancel: () => {
			actions.push('cancel')
			return new Promise((resolve) => (cancelled = () => resolve(true)))
		},
		copy: async () => {},
		open: async () => {},
		dismiss: () => actions.push('dismiss'),
	})
	const result = login.start()
	await settle()
	assert.deepEqual(actions, ['cancel'])
	cancelled()
	assert.equal(await result, 'account')
	assert.deepEqual(actions, ['cancel', 'sign in', 'dismiss'])
})

test('an expired or declined code explains itself and can be replaced', async () => {
	const { login, attempts, actions } = setup()
	for (const status of ['expired', 'declined'] as const) {
		const result = login.start()
		await settle()
		const attempt = attempts[attempts.length - 1]
		attempt.emit(CODE)
		attempt.resolve({ status })
		assert.equal(await result, null)
		assert.equal(login.phase.value, 'failed')
		assert.equal(login.failure.value, status)
		assert.equal(login.code.value, null)
	}
	assert.deepEqual(actions, [], 'the dialog stays open')
})

test('only an approved sign-in reports its error', async (context) => {
	context.mock.method(console, 'error', () => {})
	const { login, attempts } = setup()
	const unreachable = login.start()
	await settle()
	attempts[0].reject(new Error('offline'))
	assert.equal(await unreachable, null)
	assert.equal(login.failure.value, 'error')

	const unfinished = login.start()
	await settle()
	attempts[1].emit(CODE)
	attempts[1].emit({ type: 'approved' })
	attempts[1].reject(new Error('no Xbox profile'))
	await assert.rejects(unfinished, /no Xbox profile/)
	assert.equal(login.phase.value, 'idle')
})
