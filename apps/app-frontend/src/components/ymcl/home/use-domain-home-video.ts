import { onScopeDispose, type Ref, ref, watch } from 'vue'

/**
 * Wait for a persistent copy before playback; a failed cache must not prevent
 * streaming. `release` is called for every URL produced by `cache` once it is
 * replaced, arrives too late or the scope ends (e.g. to revoke blob URLs).
 */
export function useDomainHomeVideo(
	source: Ref<string | null>,
	cache: (url: string) => Promise<string>,
	release: (url: string) => void = () => {},
): Ref<string | null> {
	const playback = ref<string | null>(null)
	let owned: string | null = null
	const releaseOwned = () => {
		if (owned) release(owned)
		owned = null
	}
	watch(
		source,
		async (url, _, onCleanup) => {
			let cancelled = false
			onCleanup(() => (cancelled = true))
			releaseOwned()
			playback.value = null
			if (!url) return
			if (!/^https?:\/\//i.test(url)) {
				playback.value = url
				return
			}
			try {
				const local = await cache(url)
				if (cancelled) {
					release(local)
					return
				}
				owned = local
				playback.value = local
			} catch {
				if (!cancelled) playback.value = url
			}
		},
		{ immediate: true, flush: 'sync' },
	)
	onScopeDispose(releaseOwned)
	return playback
}
