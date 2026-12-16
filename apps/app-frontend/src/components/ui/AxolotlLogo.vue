<template>
	<div :aria-label="launcherName" class="flex h-full items-center gap-2 font-extrabold text-contrast">
		<img alt="" class="aspect-square h-full object-contain" src="@/assets/xuanji.png" />
		<span v-if="!iconOnly" class="whitespace-nowrap text-sm tracking-widest">{{ launcherName }}</span>
	</div>
</template>

<script setup lang="ts">
import { launcherName } from '@/launcher-brand'

defineProps<{
	iconOnly?: boolean
}>()
</script>
