<script setup lang="ts">
import AppearanceSettings from './AppearanceSettings.vue'
import HomeBackgroundSettings from './HomeBackgroundSettings.vue'
</script>

<template>
	<div class="flex flex-col gap-6">
		<AppearanceSettings scope="home-navigation" />
		<HomeBackgroundSettings />
	</div>
</template>
