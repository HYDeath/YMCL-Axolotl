import { createGlobalState, useLocalStorage } from '@vueuse/core'
import { onScopeDispose, type Ref, ref, watch } from 'vue'

import {
	DEFAULT_HOME_BACKGROUND,
	HOME_BACKGROUND_STORAGE_KEY,
	type HomeBackgroundPreference,
	parseHomeBackground,
} from './home-background.ts'

/** One shared, persisted preference, so settings changes reach the home page at once. */
export const useHomeBackgroundPreference = createGlobalState(() =>
	useLocalStorage<HomeBackgroundPreference>(
		HOME_BACKGROUND_STORAGE_KEY,
		{ ...DEFAULT_HOME_BACKGROUND },
		{
			serializer: { read: parseHomeBackground, write: (value) => JSON.stringify(value) },
			mergeDefaults: false,
		},
	),
)

export interface LoadedHomeMedia {
	kind: 'image' | 'video'
	name: string
	url: string
}

/**
 * Turns the chosen imported file into a playable URL. The previous URL stays
 * until the next one is ready, so switching never flashes the fallback; every
 * URL produced by `load` is handed to `release` once replaced or disposed.
 */
export function useHomeBackgroundMedia(
	media: Ref<{ kind: 'image' | 'video'; name: string } | null>,
	load: (media: { kind: 'image' | 'video'; name: string }) => Promise<string>,
	release: (url: string) => void,
	onError: (error: unknown) => void = () => {},
): Ref<LoadedHomeMedia | null> {
	const loaded = ref<LoadedHomeMedia | null>(null)
	const replace = (next: LoadedHomeMedia | null) => {
		const previous = loaded.value
		loaded.value = next
		if (previous) release(previous.url)
	}
	watch(
		() => (media.value ? `${media.value.kind}:${media.value.name}` : ''),
		async (key, _, onCleanup) => {
			let cancelled = false
			onCleanup(() => (cancelled = true))
			const target = media.value
			if (!key || !target) {
				replace(null)
				return
			}
			if (loaded.value?.name === target.name) return
			try {
				const url = await load(target)
				if (cancelled) {
					release(url)
					return
				}
				replace({ ...target, url })
			} catch (error) {
				if (cancelled) return
				replace(null)
				onError(error)
			}
		},
		{ immediate: true },
	)
	onScopeDispose(() => replace(null))
	return loaded
}
