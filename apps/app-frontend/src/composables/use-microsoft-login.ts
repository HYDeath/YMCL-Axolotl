import { ref } from 'vue'

/**
 * - `window`: the sign-in window is open.
 * - `browser`: waiting for the user to sign in with their browser.
 * - `finishing`: the sign-in was approved and is being exchanged.
 */
export type MicrosoftLoginPhase = 'idle' | 'window' | 'browser' | 'finishing'

export interface MicrosoftLoginPhaseEvent {
	attemptId: number
	phase: 'browser' | 'finishing'
}

interface MicrosoftLoginBackend<T> {
	/**
	 * Resolves to `null` when the sign-in was closed, cancelled or continues with
	 * a code. `useBrowser` is set when the user asked for the browser.
	 */
	start: (attemptId: number, useBrowser: boolean) => Promise<T | null>
	/** Resolves to `false` when there was nothing left to cancel. */
	cancel: () => Promise<boolean>
}

/**
 * Tracks the one Microsoft sign-in in progress. Every sign-in has its own
 * attempt ID, so one that returns late cannot reset the state of its successor.
 */
export function useMicrosoftLogin<T>(backend: MicrosoftLoginBackend<T>) {
	const phase = ref<MicrosoftLoginPhase>('idle')
	const cancelling = ref(false)
	let currentAttempt = 0

	async function run(useBrowser: boolean): Promise<T | null> {
		const attemptId = ++currentAttempt
		phase.value = 'window'
		try {
			return await backend.start(attemptId, useBrowser)
		} catch (error) {
			if (attemptId !== currentAttempt) return null
			throw error
		} finally {
			if (attemptId === currentAttempt) phase.value = 'idle'
		}
	}

	/** Returns whether a new sign-in may start. */
	async function cancel(): Promise<boolean> {
		if (phase.value === 'idle') return true
		if (cancelling.value) return false
		const attemptId = currentAttempt
		cancelling.value = true
		try {
			const cancelled = await backend.cancel()
			if (cancelled && attemptId === currentAttempt) {
				currentAttempt++
				phase.value = 'idle'
			}
			return cancelled
		} finally {
			cancelling.value = false
		}
	}

	/** Starts a sign-in, replacing one that is waiting for the browser. */
	async function start(useBrowser = false): Promise<T | null> {
		if (phase.value === 'window' || phase.value === 'finishing') return null
		if (!(await cancel())) return null
		return await run(useBrowser)
	}

	function onPhase(event: MicrosoftLoginPhaseEvent) {
		if (event.attemptId === currentAttempt && phase.value !== 'idle') phase.value = event.phase
	}

	return { phase, cancelling, start, cancel, onPhase }
}
