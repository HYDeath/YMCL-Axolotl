import type { Ref } from 'vue'

import type { OfficialLinkTarget } from './use-official-links'

interface SignedInAccountOptions<Account, Link> {
	/** Set only while the account is being selected. */
	busy: Ref<boolean>
	select: (account: Account) => Promise<void>
	/** The site to ask about the account, or `null` where there is none. */
	siteFor: (account: Account) => { target: OfficialLinkTarget; name: string } | null
	lookup: (target: OfficialLinkTarget) => Promise<Link | null>
	/** Whether the player still sees this account on this site. */
	isCurrent: (target: OfficialLinkTarget) => boolean
	announce: (link: Link, siteName: string) => void
}

/**
 * Selects a freshly signed-in account, then tells the player what the site
 * knows about it. The site's answer may take a minute, so nothing waits for it.
 */
export function useSignedInAccount<Account, Link>({
	busy,
	select,
	siteFor,
	lookup,
	isCurrent,
	announce,
}: SignedInAccountOptions<Account, Link>) {
	async function announceLink(account: Account) {
		const site = siteFor(account)
		if (!site) return
		const link = await lookup(site.target)
		if (link && isCurrent(site.target)) announce(link, site.name)
	}

	/** Resolves once the account is selected. */
	async function add(account: Account) {
		busy.value = true
		try {
			await select(account)
		} finally {
			busy.value = false
		}
		announceLink(account).catch((error) => {
			console.error('Failed to report the site role of a new account:', error)
		})
	}

	return { add }
}
