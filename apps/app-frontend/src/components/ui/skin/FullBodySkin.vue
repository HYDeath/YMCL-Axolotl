<script setup lang="ts">
import { useTemplateRef, watchEffect } from 'vue'

import steve from '@/assets/skins/steve.png?inline'

const props = defineProps<{ texture?: string; variant?: string; name: string }>()
const canvas = useTemplateRef<HTMLCanvasElement>('body')
watchEffect((cleanup) => {
	const target = canvas.value
	if (!target) return
	const image = new Image()
	const arm = props.variant === 'SLIM' ? 3 : 4
	const ctx = target.getContext('2d')
	if (!ctx) return
	ctx.clearRect(0, 0, target.width, target.height)
	cleanup(() => {
		image.onload = null
	})
	image.onload = () => {
		const scale = image.width / 64
		if (!scale || image.height !== image.width) return
		target.width = 16 * scale
		target.height = 32 * scale
		ctx.imageSmoothingEnabled = false
		// Normalization expands legacy skins. Composite the hat, jacket, sleeves and pants.
		function face(sx: number, sy: number, width: number, height: number, x: number, y: number) {
			ctx?.drawImage(
				image,
				sx * scale,
				sy * scale,
				width * scale,
				height * scale,
				x * scale,
				y * scale,
				width * scale,
				height * scale,
			)
		}
		for (const outer of [false, true]) {
			face(outer ? 40 : 8, 8, 8, 8, 4, 0)
			face(20, outer ? 36 : 20, 8, 12, 4, 8)
			face(44, outer ? 36 : 20, arm, 12, 4 - arm, 8)
			face(outer ? 52 : 36, 52, arm, 12, 12, 8)
			face(4, outer ? 36 : 20, 4, 12, 4, 20)
			face(outer ? 4 : 20, 52, 4, 12, 8, 20)
		}
	}
	image.src = props.texture || steve
})
</script>

<template>
	<canvas
		ref="body"
		width="16"
		height="32"
		role="img"
		:aria-label="name"
		class="shrink-0"
		style="image-rendering: pixelated; aspect-ratio: 1/2"
	/>
</template>
