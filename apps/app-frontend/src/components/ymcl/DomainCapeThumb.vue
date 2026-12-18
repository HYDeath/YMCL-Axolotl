<script setup lang="ts">
defineProps<{ src: string; alt: string }>()
</script>

<template>
	<div class="cape-thumb">
		<img :src="src" :alt="alt" />
	</div>
</template>

<style lang="scss" scoped>
/* 缩放偏移整张 64×32 披风纹理，只露出 (1,1) 起 10×16 的正面区域 */
.cape-thumb {
	position: absolute;
	inset: 0;
	margin: auto;
	height: 78%;
	aspect-ratio: 10 / 16;
	overflow: hidden;

	img {
		position: absolute;
		width: calc(64 / 10 * 100%);
		height: calc(32 / 16 * 100%);
		left: calc(1 / 10 * -100%);
		top: calc(1 / 16 * -100%);
		image-rendering: pixelated;
		/* 放大 1% 并以正面区域中心为原点，抵消取整导致相邻区域渗色 */
		scale: 1.01;
		transform-origin: calc(5 / 64 * 100%) calc(8 / 32 * 100%);
	}
}
</style>
