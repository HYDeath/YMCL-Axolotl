<template>
	<div aria-label="YMCL" class="flex h-full items-center gap-2 font-extrabold text-contrast">
		<img aria-hidden="true" class="aspect-square h-full object-contain" :src="axolotlVisual" />
		<span v-if="!iconOnly" class="hidden text-sm tracking-wide xl:inline">YMCL</span>
		<span
			v-if="!iconOnly && subtitle"
			class="max-w-[12rem] truncate text-sm font-semibold text-secondary"
			:title="subtitle"
			>· {{ subtitle }}</span
		>
	</div>
</template>

<script setup lang="ts">
import axolotlVisual from '@modrinth/assets/branding/axolotl.png'

defineProps<{
	iconOnly?: boolean
	/** Server name shown after the launcher name (瑶光天工 domains). */
	subtitle?: string
}>()
</script>
