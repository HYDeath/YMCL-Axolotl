/** The selector value for automatic line choice. */
export const AUTO_LINE = ''

type ReadableStorage = Pick<Storage, 'getItem'>
type WritableStorage = Pick<Storage, 'setItem' | 'removeItem'>

export function linePreferenceKey(domainId: string, serverId: string) {
	return `ymcl.server-line.${domainId}.${serverId}`
}

/**
 * The line the player pinned for a server, or {@link AUTO_LINE}. A pinned
 * line the server no longer offers counts as automatic.
 */
export function readLinePreference(
	storage: ReadableStorage,
	domainId: string,
	serverId: string,
	lines: readonly { id: string }[],
): string {
	let stored: string | null = null
	try {
		stored = storage.getItem(linePreferenceKey(domainId, serverId))
	} catch {
		return AUTO_LINE
	}
	return stored && lines.some((line) => line.id === stored) ? stored : AUTO_LINE
}

export function writeLinePreference(
	storage: WritableStorage,
	domainId: string,
	serverId: string,
	lineId: string,
) {
	const key = linePreferenceKey(domainId, serverId)
	try {
		if (lineId === AUTO_LINE) storage.removeItem(key)
		else storage.setItem(key, lineId)
	} catch {
		// Storage can be unavailable; the choice then lasts for this view only.
	}
}

/**
 * The address to launch against: the direct-connect loopback when the domain
 * offers one, else the chosen line, else the server's plain address.
 */
export function joinAddress(
	launchAddress: string | null | undefined,
	chosenLine: string | null | undefined,
	fallback: string | null | undefined,
): string | undefined {
	return launchAddress?.trim() || chosenLine?.trim() || fallback?.trim() || undefined
}
