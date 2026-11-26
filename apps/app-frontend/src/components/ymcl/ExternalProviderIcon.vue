<script setup lang="ts">
import { LogInIcon } from '@modrinth/assets'
import { computed } from 'vue'

import type { ExternalProviderKind } from '@/helpers/ymcl-external'

/**
 * Brand mark for a third-party sign-in button. Hosts usually send an icon-font
 * name (e.g. `i-ri:qq-line`) the launcher cannot render, so known brands use
 * built-in marks; a real image URL from the host is shown as is.
 * The QQ mark is Remix Icon "qq-fill" (Apache License 2.0).
 */
const props = defineProps<{ kind: ExternalProviderKind; icon?: string | null }>()
const imageUrl = computed(() => {
	const value = props.icon?.trim() ?? ''
	return /^(https?:\/\/|data:image\/)/i.test(value) ? value : null
})
</script>

<template>
	<svg
		v-if="kind === 'microsoft'"
		viewBox="0 0 21 21"
		class="size-[1.125em] shrink-0"
		aria-hidden="true"
	>
		<rect x="1" y="1" width="9" height="9" fill="#f25022" />
		<rect x="11" y="1" width="9" height="9" fill="#7fba00" />
		<rect x="1" y="11" width="9" height="9" fill="#00a4ef" />
		<rect x="11" y="11" width="9" height="9" fill="#ffb900" />
	</svg>
	<svg
		v-else-if="kind === 'qq'"
		viewBox="0 0 24 24"
		class="size-[1.25em] shrink-0"
		fill="currentColor"
		aria-hidden="true"
	>
		<path
			d="M19.913 14.529a31.977 31.977 0 0 0-.675-1.886l-.91-2.246c0-.026.012-.468.012-.696C18.34 5.86 16.507 2 12 2S5.66 5.86 5.66 9.7c0 .229.011.671.012.697l-.91 2.246a31.03 31.03 0 0 0-.675 1.886c-.86 2.737-.581 3.87-.369 3.895.455.054 1.771-2.07 1.771-2.07 0 1.229.637 2.833 2.013 3.981-.515.157-1.146.399-1.552.695-.365.267-.319.54-.253.65.289.481 4.955.307 6.303.157 1.347.15 6.014.324 6.302-.158.066-.11.112-.382-.252-.649-.406-.296-1.038-.538-1.552-.696 1.375-1.15 2.012-2.753 2.012-3.982 0 0 1.316 2.124 1.771 2.07.212-.025.49-1.158-.37-3.894"
		/>
	</svg>
	<img
		v-else-if="imageUrl"
		:src="imageUrl"
		alt=""
		class="size-[1.25em] shrink-0 object-contain"
	/>
	<LogInIcon v-else class="size-[1.125em] shrink-0" />
</template>
