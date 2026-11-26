<template>
	<div
		:aria-label="brandName || 'YMCL'"
		class="flex h-full items-center gap-2 font-extrabold text-contrast"
	>
		<template v-if="brandName">
			<DomainImg :src="brandLogo" alt="" class="aspect-square h-full object-contain"
				><template #fallback
					><img aria-hidden="true" class="aspect-square h-full object-contain" :src="yaoguangLogo"
				/></template>
			</DomainImg>
			<span v-if="!iconOnly" class="max-w-[14rem] truncate text-sm tracking-wide" :title="brandName">{{
				brandName
			}}</span>
		</template>
		<template v-else>
			<img aria-hidden="true" class="aspect-square h-full object-contain" :src="axolotlVisual" />
			<span v-if="!iconOnly" class="hidden text-sm tracking-wide xl:inline">YMCL</span>
		</template>
	</div>
</template>

<script setup lang="ts">
import axolotlVisual from '@modrinth/assets/branding/axolotl.png'

import yaoguangLogo from '@/assets/yaoguang/logo.png'
import DomainImg from '@/components/ymcl/DomainImg.vue'

defineProps<{
	iconOnly?: boolean
	/** 瑶光天工 domains: the server's name replaces the launcher name. */
	brandName?: string
	/** Server logo from the domain settings; the bundled 瑶光天工 logo is the fallback. */
	brandLogo?: string | null
}>()
</script>
