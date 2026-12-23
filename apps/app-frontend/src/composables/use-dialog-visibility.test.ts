import assert from 'node:assert/strict'
import test from 'node:test'

import { type DeviceLoginOutcome, useDeviceLogin } from './use-device-login.ts'
import { useDialogVisibility } from './use-dialog-visibility.ts'

const CLOSING_MS = 30

/** Closes like the shared dialog: at once for the user, removed a moment later. */
function setupDialog() {
	const state = { open: false }
	const dialog = useDialogVisibility({
		show: () => (state.open = true),
		hide: () => void close(),
	})
	let onHide = dialog.onHide

	async function close() {
		onHide()
		await new Promise((resolve) => setTimeout(resolve, CLOSING_MS))
		state.open = false
		dialog.onAfterHide()
	}

	return {
		state,
		dialog,
		close,
		alsoOnHide: (action: () => void) =>
			(onHide = () => {
				dialog.onHide()
				action()
			}),
	}
}

async function afterClosing() {
	await new Promise((resolve) => setTimeout(resolve, CLOSING_MS * 3))
}

test('a dialog reopened while it is closing stays open', async () => {
	const { state, dialog, close } = setupDialog()
	await dialog.show()
	void close()
	const reopened = dialog.show()
	void dialog.show()
	await reopened
	await afterClosing()
	assert.equal(state.open, true)
})

test('hiding a dialog twice closes it once', async () => {
	const { state, dialog } = setupDialog()
	await dialog.show()
	dialog.hide()
	dialog.hide()
	await dialog.show()
	await afterClosing()
	assert.equal(state.open, true)
})

test('an earlier sign-in that ends late leaves the reopened dialog alone', async () => {
	const { state, dialog, close, alsoOnHide } = setupDialog()
	const attempts: ((outcome: DeviceLoginOutcome<string>) => void)[] = []
	let cancels = 0
	const login = useDeviceLogin<string>({
		signIn: () => new Promise((resolve) => attempts.push(resolve)),
		cancel: async () => {
			cancels++
			return false
		},
		copy: async () => {},
		open: async () => {},
		dismiss: dialog.hide,
	})
	alsoOnHide(() => void login.cancel())
	const signIn = async () => {
		await login.cancel()
		await dialog.show()
		return login.start()
	}

	const first = signIn()
	await afterClosing()
	void close()
	const second = signIn()
	await afterClosing()
	assert.equal(attempts.length, 2)
	assert.equal(cancels, 2)

	attempts[0]({ status: 'signed_in', credentials: 'first' })
	assert.equal(await first, 'first')
	await afterClosing()
	assert.equal(state.open, true)
	assert.equal(login.phase.value, 'starting')
	assert.equal(cancels, 2, 'the new sign-in keeps waiting')

	attempts[1]({ status: 'signed_in', credentials: 'second' })
	assert.equal(await second, 'second')
	await afterClosing()
	assert.equal(state.open, false)
})
