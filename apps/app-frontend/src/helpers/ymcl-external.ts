/**
 * Third-party sign-in providers as relayed by the domain (`/v1/auth/external/providers`).
 * Hosts report a platform type per provider; generic protocol types such as `oauth2`
 * say nothing about the brand, so the provider code decides then.
 */

export type ExternalProviderKind = 'qq' | 'microsoft' | 'wechat' | 'other'

const PLATFORM_TYPES: Record<string, Exclude<ExternalProviderKind, 'other'>> = {
	qq: 'qq',
	wx: 'wechat',
	wechat: 'wechat',
	microsoft: 'microsoft',
	msa: 'microsoft',
}

const PLATFORM_LABELS: Record<Exclude<ExternalProviderKind, 'other'>, string> = {
	qq: 'QQ',
	wechat: '微信',
	microsoft: 'Microsoft',
}

/** Brand of a provider button, from its platform type when specific, else from its code. */
export function externalProviderKind(code: string, type?: string | null): ExternalProviderKind {
	const byType = type ? PLATFORM_TYPES[type.toLowerCase()] : undefined
	if (byType) return byType
	const normalized = code.toLowerCase()
	if (/(^|[-_.])qq([-_.]|$)/.test(normalized)) return 'qq'
	if (normalized.includes('microsoft') || /(^|[-_.])msa([-_.]|$)/.test(normalized))
		return 'microsoft'
	if (normalized.includes('wechat') || /(^|[-_.])wx([-_.]|$)/.test(normalized)) return 'wechat'
	return 'other'
}

/** Button label: the brand for known platforms, else the provider's own name. */
export function externalProviderLabel(
	code: string,
	type: string | null | undefined,
	name: string | null | undefined,
): string {
	const kind = externalProviderKind(code, type)
	if (kind !== 'other') return PLATFORM_LABELS[kind]
	return name?.trim() || code
}
