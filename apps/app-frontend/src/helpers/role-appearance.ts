import { arrayBufferToBase64 } from '@modrinth/utils'
import { reactive } from 'vue'

import { normalize_skin_texture, type SkinModel } from '@/helpers/skins'
import { ymcl } from '@/helpers/ymcl'

type Appearance = { texture: string; variant: SkinModel }
const appearances = reactive(new Map<string, Appearance>())
const requests = new Map<string, Promise<void>>()
const keyFor = (domain: string, name: string) =>
	'ymcl:role:v1:' + JSON.stringify([domain, name.toLowerCase()])

export function roleAppearance(domain: string, name: string) {
	const key = keyFor(domain, name)
	const current = appearances.get(key)
	if (current) return current
	try {
		const cached = JSON.parse(localStorage.getItem(key) ?? 'null')
		if (
			typeof cached?.texture === 'string' &&
			cached.texture.startsWith('data:image/png;base64,') &&
			['SLIM', 'CLASSIC', 'UNKNOWN'].includes(cached.variant)
		)
			return cached as Appearance
	} catch {
		/* Storage may be unavailable. */
	}
	return undefined
}

// Only cache the public, resolved skin PNG. No login tokens, wardrobe items or URLs.
export function refreshRole(
	domain: string,
	name: string,
	fallback?: { url: string; variant?: SkinModel },
) {
	const key = keyFor(domain, name)
	const pending = requests.get(key)
	if (pending) return pending
	const request = (async () => {
		const role = await ymcl.skinRole(domain, name).catch(() => null)
		const source = role ?? fallback
		if (!source?.url) return
		const png = await normalize_skin_texture(source.url, true)
		const value = {
			texture: 'data:image/png;base64,' + arrayBufferToBase64(png),
			variant: source.variant ?? ('UNKNOWN' as SkinModel),
		}
		appearances.set(key, value)
		try {
			if (value.texture.length < 350000) localStorage.setItem(key, JSON.stringify(value))
		} catch {
			/* In-memory preview still works. */
		}
	})()
		.catch(() => {})
		.finally(() => requests.delete(key))
	requests.set(key, request)
	return request
}
