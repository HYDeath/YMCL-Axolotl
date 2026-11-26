import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { ref, type Ref, toValue, watch, type MaybeRefOrGetter } from 'vue'

/** Session memo so remounts and page switches never ask the backend twice for one URL. */
const resolved = new Map<string, Promise<string | null>>()

function localUrl(remote: string): Promise<string | null> {
	let pending = resolved.get(remote)
	if (!pending) {
		pending = invoke<string>('plugin:ymcl|ymcl_media_cache', { url: remote })
			.then((path) => convertFileSrc(path))
			.catch(() => null)
		resolved.set(remote, pending)
	}
	return pending
}

/**
 * Displayable URL for a domain home image or video, served from the local
 * media cache: downloaded once, then read from disk on later visits so the
 * home does not stream the same media again. Until the local copy is ready
 * the value stays null; when caching fails (too large, unsupported, offline
 * cache miss) it falls back to the remote URL.
 */
export function useCachedMedia(remote: MaybeRefOrGetter<string | null | undefined>): Ref<string | null> {
	const display = ref<string | null>(null)
	let request = 0
	watch(
		() => toValue(remote),
		async (url) => {
			const current = ++request
			display.value = null
			if (!url) return
			if (!/^https?:\/\//i.test(url)) {
				display.value = url
				return
			}
			const local = await localUrl(url)
			if (current === request) display.value = local ?? url
		},
		{ immediate: true },
	)
	return display
}
