/**
 * Opens and closes a dialog whose closing animation ends by removing it. A
 * dialog reopened during that animation would be removed along with it, so
 * `show` waits for the animation first.
 */
export function useDialogVisibility(dialog: { show: () => void; hide: () => void }) {
	let shown = false
	let closed = Promise.resolve()
	let finishClosing = () => {}

	async function show() {
		let awaited
		do {
			awaited = closed
			await awaited
		} while (awaited !== closed)
		if (shown) return
		shown = true
		dialog.show()
	}

	/** Does nothing for a dialog that is closed or closing already. */
	function hide() {
		if (shown) dialog.hide()
	}

	/** To be called when the dialog starts closing, whoever closed it. */
	function onHide() {
		shown = false
		closed = new Promise((resolve) => (finishClosing = resolve))
	}

	/** To be called when the dialog has been removed. */
	function onAfterHide() {
		finishClosing()
	}

	return { show, hide, onHide, onAfterHide }
}
