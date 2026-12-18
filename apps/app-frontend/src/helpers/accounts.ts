export type MinecraftAccountSortable = {
	account_type?: string
	profile?: {
		id?: string
		name?: string
	}
}

/**
 * A domain sees its own service's profiles plus Microsoft (official) accounts,
 * which play on any server; personal mode excludes joined domains' profiles.
 * Offline and other services' profiles never show inside a domain.
 */
export function accountsForDomain<
	T extends {
		account_type?: string
		yggdrasil?: { api_root: string } | null
	},
>(
	accounts: readonly T[],
	domainRoots: Readonly<Record<string, readonly string[]>>,
	domainId: string | null,
): T[] {
	return accounts.filter((account) => {
		const apiRoot =
			account.account_type === 'yggdrasil'
				? account.yggdrasil?.api_root.replace(/\/+$/, '')
				: undefined
		if (domainId !== null) {
			if (account.account_type === 'microsoft') return true
			return !!apiRoot && !!domainRoots[domainId]?.includes(apiRoot)
		}
		return !apiRoot || !Object.values(domainRoots).some((roots) => roots.includes(apiRoot))
	})
}

/** Site roles that have no signed-in account yet, ignoring UUID dashes and case. */
export function rolesWithoutAccount<R extends { id: string }>(
	roles: readonly R[],
	accounts: readonly { account_type?: string; profile?: { id?: string } }[],
): R[] {
	const normalize = (id: string | undefined) => id?.replaceAll('-', '').toLowerCase()
	const known = new Set(
		accounts
			.filter((account) => account.account_type === 'yggdrasil')
			.map((account) => normalize(account.profile?.id)),
	)
	return roles.filter((role) => !known.has(normalize(role.id)))
}

const ACCOUNT_TYPE_ORDER: Record<string, number> = {
	microsoft: 0,
	yggdrasil: 1,
	offline: 2,
}

export function compareMinecraftAccounts(
	left: MinecraftAccountSortable,
	right: MinecraftAccountSortable,
): number {
	const nameCmp = (left.profile?.name ?? '').localeCompare(right.profile?.name ?? '')
	if (nameCmp !== 0) return nameCmp

	const typeCmp =
		(ACCOUNT_TYPE_ORDER[left.account_type ?? ''] ?? 3) -
		(ACCOUNT_TYPE_ORDER[right.account_type ?? ''] ?? 3)
	if (typeCmp !== 0) return typeCmp

	const leftId = left.profile?.id ?? ''
	const rightId = right.profile?.id ?? ''
	return leftId < rightId ? -1 : leftId > rightId ? 1 : 0
}

export function sortMinecraftAccounts<T extends MinecraftAccountSortable>(
	accounts: readonly T[],
): T[] {
	return [...accounts].sort(compareMinecraftAccounts)
}
