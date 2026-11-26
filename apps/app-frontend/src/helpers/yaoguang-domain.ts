/**
 * 瑶光天工 exclusive home: the bespoke landing (jade/gold theme, launch dock
 * with update progress) only applies to the server's own domains. Every other
 * domain and the personal domain keep the stock YMCL home.
 *
 * Origins come from the build-time `VITE_YMCL_YAOGUANG_ORIGINS` list
 * (comma or whitespace separated). Each entry is a full origin
 * (`https://www.example.com`, matched on scheme, host and port) or a bare host
 * (`example.com`, matched on host on any scheme or port).
 */

/**
 * Highlights shown on the 瑶光天工 home when the administrator has not chosen
 * any: the website's lottery activities, announcements and changelogs, i.e.
 * the items in the website header. Only sources the manifest declares are used.
 */
export const YAOGUANG_DEFAULT_FOCUS_SOURCES: readonly string[] = [
	'website-content.activities',
	'website-content.announcements',
	'website-content.changelogs',
]

export interface YaoguangDomainCandidate {
	origin?: string | null
	is_personal?: boolean
}

interface OriginRule {
	origin: string | null
	host: string
}

function parseRule(entry: string): OriginRule | null {
	const value = entry.trim().toLowerCase().replace(/\/+$/, '')
	if (!value) return null
	if (/^https?:\/\//.test(value)) {
		try {
			const url = new URL(value)
			return { origin: url.origin, host: url.hostname }
		} catch {
			return null
		}
	}
	if (!/^[a-z0-9.-]+$/.test(value) && !/^\[[0-9a-f:]+\]$/.test(value)) return null
	return { origin: null, host: value }
}

/** Parses the configured allowlist; malformed entries are ignored. */
export function parseYaoguangOrigins(raw: unknown): OriginRule[] {
	if (typeof raw !== 'string') return []
	return raw
		.split(/[\s,]+/)
		.map(parseRule)
		.filter((rule): rule is OriginRule => rule !== null)
}

/** True when the domain is a non-personal domain whose origin is on the allowlist. */
export function matchesYaoguangDomain(
	domain: YaoguangDomainCandidate | null | undefined,
	rules: readonly OriginRule[],
): boolean {
	if (!domain || domain.is_personal || !domain.origin || rules.length === 0) return false
	let url: URL
	try {
		url = new URL(domain.origin)
	} catch {
		return false
	}
	if (!['http:', 'https:'].includes(url.protocol)) return false
	const origin = url.origin.toLowerCase()
	const host = url.hostname.toLowerCase()
	return rules.some((rule) => (rule.origin ? rule.origin === origin : rule.host === host))
}

const configuredRules = parseYaoguangOrigins(
	(import.meta as { env?: Record<string, unknown> }).env?.VITE_YMCL_YAOGUANG_ORIGINS,
)

/** Uses the build-time allowlist. */
export function isYaoguangDomain(domain: YaoguangDomainCandidate | null | undefined): boolean {
	return matchesYaoguangDomain(domain, configuredRules)
}
