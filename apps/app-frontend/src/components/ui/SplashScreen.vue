<template>
	<Transition name="splash-fade" @after-leave="onAfterLeave">
		<div v-if="!doneLoading" class="fixed inset-0 z-[10000] dark">
			<div
				class="absolute h-screen w-full flex flex-col justify-center items-center gap-4 z-[9998]"
				data-tauri-drag-region
			>
				<img class="app-logo" src="@/assets/xuanji.png" alt="" />
				<h1 data-tauri-drag-region>{{ launcherName }}</h1>
				<ProgressBar class="splash-progress" :progress="Math.min(loadingProgress, 100)" />
				<span v-if="message" class="text-white">{{ message }}</span>
			</div>
			<div class="gradient-bg" data-tauri-drag-region></div>
		</div>
	</Transition>
</template>

<script setup>
import { defineMessages, injectLoadingState, useVIntl } from '@modrinth/ui'
import { ref, watch } from 'vue'

import ProgressBar from '@/components/ui/ProgressBar.vue'
import { loading_listener } from '@/helpers/events.js'
import { launcherName } from '@/launcher-brand'

const doneLoading = ref(false)
const loadingProgress = ref(0)
const message = ref()

const MIN_DISPLAY_MS = 500
const mountedAt = Date.now()

const loading = injectLoadingState()
const { formatMessage } = useVIntl()

const messages = defineMessages({
	updatingAppDirectory: {
		id: 'app.splash.updating-app-directory',
		defaultMessage: 'Updating app directory...',
	},
	checkingForUpdates: {
		id: 'app.splash.checking-for-updates',
		defaultMessage: 'Checking for updates...',
	},
})

function onAfterLeave() {
	loading.setEnabled(true)
}

watch(
	[loading.barEnabled, loading.pending],
	([barEnabled, pending]) => {
		if (barEnabled) {
			return
		}

		if (pending) {
			loadingProgress.value = 0
			fakeLoadingIncrease()
			return
		}

		const elapsed = Date.now() - mountedAt
		const delay = Math.max(0, MIN_DISPLAY_MS - elapsed)

		setTimeout(() => {
			if (loading.pending.value) {
				return
			}
			doneLoading.value = true
		}, delay)
	},
	{ immediate: true },
)

function fakeLoadingIncrease() {
	if (loadingProgress.value < 95) {
		setTimeout(() => {
			loadingProgress.value += 2
			fakeLoadingIncrease()
		}, 5)
	}
}

loading_listener(async (e) => {
	if (e.event.type === 'directory_move') {
		loadingProgress.value = 100 * (e.fraction ?? 1)
		message.value = formatMessage(messages.updatingAppDirectory)
	} else if (e.event.type === 'checking_for_updates') {
		loadingProgress.value = 100 * (e.fraction ?? 1)
		message.value = formatMessage(messages.checkingForUpdates)
	}
})
</script>

<style scoped lang="scss">
.splash-fade-leave-active {
	transition: opacity 0.3s ease-in-out;
}

.splash-fade-leave-to {
	opacity: 0;
}

.app-logo {
	width: clamp(8rem, 24vh, 14rem);
	object-fit: contain;
	filter: drop-shadow(0 4px 18px #0a151c);
	pointer-events: none;
}

h1 {
	margin: 0 0 1rem;
	padding-left: 0.24em;
	font-family: 'STKaiti', 'KaiTi', 'Songti SC', 'SimSun', serif;
	font-size: clamp(2.25rem, 6vh, 3.75rem);
	letter-spacing: 0.24em;
	color: #fff0c9;
	text-shadow: 0 3px 16px #09101b;
}

.splash-progress {
	--color-brand: #efd093;
	background: rgb(255 245 220 / 20%);
	max-width: 16rem;
	height: 3px;
}

.gradient-bg {
	position: absolute;
	height: 100vh;
	width: 100vw;
	background:
		radial-gradient(ellipse at center, rgb(6 18 33 / 80%), rgb(9 19 34 / 46%)),
		#111d2b url('@/assets/loading/tiangong.webp') center / cover no-repeat;
	z-index: 9997;
}
</style>
