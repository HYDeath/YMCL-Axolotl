import { domainHomeErrorKind } from './domain-home-error.ts'

/** The last server the player entered from the home page, kept so an outage of the site does not stop the game. */
export interface LastJoin {
	serverId: string
	serverName: string
	instanceId: string
	address: string
}

type JoinStorage = Pick<Storage, 'getItem' | 'setItem'>

export function lastJoinKey(domainId: string, userId: string | null) {
	return `ymcl.last-join.${domainId}.${userId ?? ''}`
}

export function readLastJoin(
	storage: Pick<JoinStorage, 'getItem'>,
	domainId: string,
	userId: string | null,
): LastJoin | null {
	try {
		const stored = JSON.parse(storage.getItem(lastJoinKey(domainId, userId)) ?? 'null')
		const valid = (['serverId', 'serverName', 'instanceId', 'address'] as const).every(
			(key) => typeof stored?.[key] === 'string' && stored[key],
		)
		return valid ? stored : null
	} catch {
		return null
	}
}

export function writeLastJoin(
	storage: Pick<JoinStorage, 'setItem'>,
	domainId: string,
	userId: string | null,
	join: LastJoin,
) {
	try {
		storage.setItem(lastJoinKey(domainId, userId), JSON.stringify(join))
	} catch {
		// Storage can be unavailable; the next outage then offers no direct launch.
	}
}

/** Whether a failure means the site could not answer, rather than that it refused. */
export function isSiteOutage(message: string) {
	const kind = domainHomeErrorKind(message)
	return kind === 'errorNetwork' || (kind === 'errorGeneric' && /\bHTTP 5\d\d\b/i.test(message))
}
