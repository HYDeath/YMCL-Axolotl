import { ref } from 'vue'

export interface DeviceLoginCode {
	user_code: string
	verification_uri: string
}

export type DeviceLoginEvent = ({ type: 'code' } & DeviceLoginCode) | { type: 'approved' }

export type DeviceLoginOutcome<T> =
	{ status: 'signed_in'; credentials: T } | { status: 'expired' | 'declined' | 'cancelled' }

/**
 * - `starting`: asking Microsoft for a code.
 * - `waiting`: the code is shown until the user approves it on the web page.
 * - `finishing`: the user has approved it and the account is being read.
 * - `failed`: see `failure`; a new code may be requested.
 */
export type DeviceLoginPhase = 'idle' | 'starting' | 'waiting' | 'finishing' | 'failed'

export type DeviceLoginFailure = 'expired' | 'declined' | 'error'

interface DeviceLoginBackend<T> {
	signIn: (onEvent: (event: DeviceLoginEvent) => void) => Promise<DeviceLoginOutcome<T>>
	/** Resolves to `false` when there was nothing left to cancel. */
	cancel: () => Promise<boolean>
	copy: (code: string) => Promise<void>
	open: (url: string) => Promise<void>
	/** Closes the dialog. Only the sign-in it shows does so, at the moment it ends. */
	dismiss: () => void
}

/**
 * Drives a sign-in with a code the user pastes into Microsoft's page. The
 * backend does the waiting; this only follows it, one attempt at a time.
 */
export function useDeviceLogin<T>(backend: DeviceLoginBackend<T>) {
	const phase = ref<DeviceLoginPhase>('idle')
	const failure = ref<DeviceLoginFailure | null>(null)
	const code = ref<DeviceLoginCode | null>(null)
	/** Whether the last copy worked, or `null` before the first one. */
	const copied = ref<boolean | null>(null)
	let lastAttempt = 0
	let shownAttempt = 0
	let cancelledAttempt = 0
	/** A reloaded interface no longer shows the sign-in it left behind, so that one ends here. */
	let cancelling = requestCancel()

	async function requestCancel() {
		try {
			return await backend.cancel()
		} catch (error) {
			console.error('Failed to cancel the Microsoft code sign-in:', error)
			return false
		}
	}

	function reset(next: DeviceLoginPhase) {
		phase.value = next
		failure.value = null
		code.value = null
		copied.value = null
		if (next === 'idle') shownAttempt = 0
	}

	function fail(reason: DeviceLoginFailure) {
		reset('failed')
		failure.value = reason
	}

	function onEvent(event: DeviceLoginEvent) {
		if (event.type === 'approved') {
			phase.value = 'finishing'
			return
		}
		code.value = { user_code: event.user_code, verification_uri: event.verification_uri }
		phase.value = 'waiting'
	}

	function finish() {
		reset('idle')
		backend.dismiss()
	}

	/**
	 * Resolves to the account, or to `null` when the sign-in was cancelled or
	 * failed in a way `failure` explains. Throws when an approved sign-in could
	 * not be finished.
	 */
	async function start(): Promise<T | null> {
		const attempt = ++lastAttempt
		const shown = () => attempt === shownAttempt
		shownAttempt = attempt
		reset('starting')
		await cancelling
		if (!shown()) return null
		try {
			const outcome = await backend.signIn((event) => {
				if (shown()) onEvent(event)
			})
			if (outcome.status === 'signed_in') {
				if (attempt === cancelledAttempt) return null
				if (shown()) finish()
				return outcome.credentials
			}
			if (!shown()) return null
			if (outcome.status === 'cancelled') finish()
			else fail(outcome.status)
			return null
		} catch (error) {
			if (!shown()) return null
			if (phase.value === 'finishing') {
				finish()
				throw error
			}
			console.error('Microsoft code sign-in failed:', error)
			fail('error')
			return null
		}
	}

	/** Abandons the sign-in. Approving its code later no longer signs in. */
	async function cancel() {
		const attempt = shownAttempt
		const running = phase.value !== 'idle' && phase.value !== 'failed'
		reset('idle')
		if (!running) return
		cancelling = requestCancel()
		if (await cancelling) cancelledAttempt = Math.max(cancelledAttempt, attempt)
	}

	async function copyCode() {
		if (!code.value) return
		try {
			await backend.copy(code.value.user_code)
			copied.value = true
		} catch {
			copied.value = false
		}
	}

	/** Copies first: once the browser is in front, the clipboard is out of reach. */
	async function openVerification() {
		const url = code.value?.verification_uri
		if (!url) return
		await copyCode()
		await backend.open(url)
	}

	return { phase, failure, code, copied, start, cancel, copyCode, openVerification }
}
