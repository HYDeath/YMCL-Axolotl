import { ref } from 'vue'

/** The site is asked about one account at most this often. */
export const LOOKUP_GAP_MS = 10_000
/** The site answers ten lookups a minute per address; all accounts share fewer. */
export const LOOKUPS_PER_MINUTE = 8
/** A settled answer is looked up again only once it is this old. */
export const SETTLED_FOR_MS = 5 * 60_000
/** For how long after opening the website a return to the launcher looks again. */
export const WEBSITE_VISIT_MS = 10 * 60_000

export interface OfficialLinkTarget {
	domainId: string
	accountId: string
}

export interface OfficialLinkState<L> {
	/** The last answer, kept while a newer one is being looked up. */
	link: L | null
	error: string | null
	checking: boolean
}

interface OfficialLinkOptions<L> {
	lookup: (target: OfficialLinkTarget) => Promise<L>
	/** Whether the player has nothing left to do about this answer. */
	isSettled: (link: L) => boolean
	describeError: (error: unknown) => string
	/** A clock in milliseconds that never runs backwards. */
	now?: () => number
	wait?: (milliseconds: number) => Promise<void>
}

interface PendingLookup<L> {
	result: Promise<L | null>
	/** Whether the player asked for it and should hear of a failure. */
	reportError: boolean
}

/**
 * Remembers which site role each Microsoft account belongs to, and looks again
 * when the player may have changed that on the website.
 */
export function useOfficialLinks<L>({
	lookup,
	isSettled,
	describeError,
	now = () => performance.now(),
	wait = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds)),
}: OfficialLinkOptions<L>) {
	const states = ref(new Map<string, OfficialLinkState<L>>())
	const pending = new Map<string, PendingLookup<L>>()
	const askedAt = new Map<string, number>()
	/** When the latest lookups were or will be sent, in ascending order. */
	let lookupTimes: number[] = []
	let websiteOpenedAt = Number.NEGATIVE_INFINITY

	function keyOf({ domainId, accountId }: OfficialLinkTarget) {
		return `${domainId}\n${accountId}`
	}

	function stateOf(target: OfficialLinkTarget) {
		return states.value.get(keyOf(target)) as OfficialLinkState<L> | undefined
	}

	function setState(target: OfficialLinkTarget, state: OfficialLinkState<L>) {
		states.value = new Map(states.value as Map<string, OfficialLinkState<L>>).set(
			keyOf(target),
			state,
		)
	}

	function age(target: OfficialLinkTarget) {
		return now() - (askedAt.get(keyOf(target)) ?? Number.NEGATIVE_INFINITY)
	}

	/** Books the next moment the site may be asked about an account. */
	function reserveLookup(key: string) {
		const oldestOfFull = lookupTimes.at(-LOOKUPS_PER_MINUTE) ?? Number.NEGATIVE_INFINITY
		const lastOfAccount = askedAt.get(key) ?? Number.NEGATIVE_INFINITY
		const time = Math.max(now(), oldestOfFull + 60_000, lastOfAccount + LOOKUP_GAP_MS)
		askedAt.set(key, time)
		lookupTimes = [...lookupTimes, time].sort((a, b) => a - b).slice(-LOOKUPS_PER_MINUTE)
		return time
	}

	/** Joins a running lookup, or asks as soon as the site may be asked again. */
	function ask(target: OfficialLinkTarget, reportError: boolean): Promise<L | null> {
		const key = keyOf(target)
		const running = pending.get(key)
		if (running) {
			running.reportError ||= reportError
			return running.result
		}

		const known = stateOf(target)
		setState(target, { link: known?.link ?? null, error: null, checking: true })
		const current: PendingLookup<L> = { reportError, result: Promise.resolve(null) }
		pending.set(key, current)
		current.result = (async () => {
			try {
				const early = reserveLookup(key) - now()
				if (early > 0) await wait(early)
				const link = await lookup(target)
				setState(target, { link, error: null, checking: false })
				return link
			} catch (error) {
				const link = known?.link ?? null
				const silent = link !== null && !current.reportError
				setState(target, {
					link,
					error: silent ? null : describeError(error),
					checking: false,
				})
				return null
			} finally {
				pending.delete(key)
			}
		})()
		return current.result
	}

	/** Looks an account up once; later calls only retry a failed lookup. */
	function load(target: OfficialLinkTarget) {
		if (!stateOf(target)?.link && age(target) >= LOOKUP_GAP_MS) void ask(target, false)
	}

	/** Looks again because the player asked to. */
	function recheck(target: OfficialLinkTarget) {
		return ask(target, true)
	}

	/** The answer right after signing in, reusing one that has just arrived. */
	async function latest(target: OfficialLinkTarget): Promise<L | null> {
		const link = stateOf(target)?.link
		if (link && !pending.has(keyOf(target)) && age(target) < LOOKUP_GAP_MS) return link
		return await ask(target, true)
	}

	function needsAction(target: OfficialLinkTarget) {
		const state = stateOf(target)
		return !state?.link || state.error !== null || !isSettled(state.link)
	}

	/** Looks again at every answer that may be outdated, e.g. when a dialog shows them. */
	function refresh(targets: OfficialLinkTarget[]) {
		for (const target of targets) {
			if (needsAction(target) || age(target) >= SETTLED_FOR_MS) void ask(target, false)
		}
	}

	function noteWebsiteOpened() {
		websiteOpenedAt = now()
	}

	/** Looks again once the player comes back from the website. */
	function onReturn(targets: OfficialLinkTarget[]) {
		if (now() - websiteOpenedAt > WEBSITE_VISIT_MS) return
		for (const target of targets) if (needsAction(target)) void ask(target, false)
	}

	return { stateOf, load, recheck, latest, refresh, noteWebsiteOpened, onReturn }
}
