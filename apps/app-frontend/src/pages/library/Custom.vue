<script setup lang="ts">
import type { GameInstance } from '@/helpers/types'
import GridDisplay from '@/components/GridDisplay.vue'

defineProps<{ instances: GameInstance[] }>()
</script>
<template>
	<GridDisplay
		v-if="instances && instances.length > 0"
		label="Instances"
		:instances="instances.filter((i) => !i.link)"
	/>
</template>
