<script setup lang="ts">
/**
 * 瑶光天工 launch dock: one primary action whose surface doubles as the update and install
 * progress indicator. Presentational only; the parent owns launch and update logic.
 */
import { defineMessages, useFormatBytes, useVIntl } from '@modrinth/ui'
import { computed, onBeforeUnmount, ref, watch } from 'vue'

import {
	estimateRate,
	pushRateSample,
	type RateSample,
	remainingSeconds,
} from './yaoguang-dock-rate'

export type YaoguangDockAction = 'launch' | 'update' | 'download' | 'retry'

const props = withDefaults(
	defineProps<{
		label: string
		action: YaoguangDockAction
		busy?: boolean
		phase?: string
		detail?: string | null
		fraction?: number | null
		bytesCurrent?: number | null
		bytesTotal?: number | null
		waiting?: boolean
		disabled?: boolean
		caption?: string | null
	}>(),
	{
		busy: false,
		phase: '',
		detail: null,
		fraction: null,
		bytesCurrent: null,
		bytesTotal: null,
		waiting: false,
		disabled: false,
		caption: null,
	},
)

const emit = defineEmits<{ (event: 'activate'): void }>()

const { formatMessage } = useVIntl()
const formatBytes = useFormatBytes()

const messages = defineMessages({
	speed: { id: 'app.ymcl.yaoguang.dock.speed', defaultMessage: '{speed}/s' },
	etaSeconds: { id: 'app.ymcl.yaoguang.dock.eta-seconds', defaultMessage: '{count}s left' },
	etaMinutes: { id: 'app.ymcl.yaoguang.dock.eta-minutes', defaultMessage: '{count} min left' },
	etaHours: { id: 'app.ymcl.yaoguang.dock.eta-hours', defaultMessage: '{count} h left' },
})

const percent = computed(() =>
	props.fraction === null ? null : Math.round(Math.max(0, Math.min(1, props.fraction)) * 100),
)
const usesBytes = computed(() => (props.bytesTotal ?? 0) > 0 && props.bytesCurrent !== null)

const samples = ref<RateSample[]>([])
function sample() {
	const value = usesBytes.value ? props.bytesCurrent : props.fraction
	samples.value =
		props.busy && value !== null ? pushRateSample(samples.value, performance.now(), value) : []
}
const timer = setInterval(sample, 1000)
watch(() => [props.fraction, props.bytesCurrent, props.busy], sample)
onBeforeUnmount(() => clearInterval(timer))

const rate = computed(() => estimateRate(samples.value))
const speedText = computed(() =>
	rate.value !== null && usesBytes.value
		? formatMessage(messages.speed, { speed: formatBytes(rate.value) })
		: null,
)
const etaText = computed(() => {
	const seconds = usesBytes.value
		? remainingSeconds(rate.value, props.bytesCurrent, props.bytesTotal)
		: remainingSeconds(rate.value, props.fraction, 1)
	if (seconds === null) return null
	if (seconds < 60) return formatMessage(messages.etaSeconds, { count: Math.max(1, Math.round(seconds)) })
	if (seconds < 3600) return formatMessage(messages.etaMinutes, { count: Math.round(seconds / 60) })
	return formatMessage(messages.etaHours, { count: Number((seconds / 3600).toFixed(1)) })
})
</script>

<template>
	<div
		class="yg-dock flex w-full min-w-0 flex-col items-stretch gap-3 sm:w-[min(28rem,100%)]"
		:data-action="action"
		:data-busy="busy || undefined"
	>
		<Transition name="yg-dock-status">
			<div
				v-if="busy"
				class="yg-dock-panel rounded-2xl border border-solid px-4 py-3 backdrop-blur-xl"
				role="status"
				aria-live="polite"
			>
				<div class="flex items-baseline justify-between gap-4">
					<span class="flex min-w-0 items-center gap-2 text-sm font-semibold tracking-wide">
						<span
							class="yg-dock-pulse size-2 shrink-0 rounded-full"
							:data-waiting="waiting || undefined"
							aria-hidden="true"
						/>
						<span class="truncate">{{ phase }}</span>
					</span>
					<span
						v-if="percent !== null && !waiting"
						class="yg-dock-gold text-2xl font-bold leading-none tabular-nums"
						>{{ percent }}<small class="ml-0.5 text-sm font-semibold opacity-80">%</small></span
					>
				</div>
				<div
					v-if="detail || speedText || etaText"
					class="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs tabular-nums text-white/60"
				>
					<span v-if="detail">{{ detail }}</span>
					<span v-if="speedText">{{ speedText }}</span>
					<span v-if="etaText">{{ etaText }}</span>
				</div>
			</div>
		</Transition>

		<div class="flex items-stretch justify-end gap-2.5">
			<div class="yg-dock-secondary flex items-stretch gap-2.5"><slot name="secondary" /></div>
			<button
				type="button"
				class="yg-dock-main relative flex min-h-[3.75rem] min-w-[15rem] flex-1 cursor-pointer flex-col items-center justify-center gap-0.5 overflow-hidden rounded-2xl border border-solid px-8 py-3 transition active:translate-y-px disabled:cursor-not-allowed focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-[3px] focus-visible:outline-white"
				:disabled="disabled"
				:aria-busy="busy || undefined"
				@click="emit('activate')"
			>
				<span class="flex items-center gap-2 text-xl font-extrabold tracking-[0.18em] [&_svg]:size-5">
					<slot name="icon" />{{ label }}
				</span>
				<span v-if="caption && !busy" class="text-xs font-semibold tracking-wide opacity-70">{{
					caption
				}}</span>
				<span
					v-if="busy && !waiting"
					class="absolute inset-x-0 bottom-0 h-1 bg-black/20"
					aria-hidden="true"
				>
					<span
						class="yg-dock-fill absolute inset-0 origin-left"
						:data-indeterminate="percent === null || undefined"
						:style="percent === null ? undefined : { transform: `scaleX(${percent / 100})` }"
					/>
				</span>
			</button>
		</div>
	</div>
</template>

<style scoped>
.yg-dock {
	--yg-jade: #2d6663;
	--yg-jade-hi: #3f8a84;
	--yg-gold: #e8c77d;
	--yg-gold-deep: #c49a4a;
}
.yg-dock-panel {
	border-color: rgb(232 199 125 / 22%);
	background: linear-gradient(180deg, rgb(16 32 34 / 78%), rgb(8 18 20 / 72%));
	box-shadow: 0 12px 32px rgb(0 0 0 / 35%);
}
.yg-dock-gold {
	color: var(--yg-gold);
}
.yg-dock-pulse {
	background: var(--yg-gold);
	animation: yg-pulse 1.6s ease-out infinite;
}
.yg-dock-pulse[data-waiting] {
	background: #f0a04b;
}
.yg-dock-secondary :deep(> *) {
	@apply grid w-[3.75rem] place-items-center rounded-2xl border border-solid border-white/15 text-white/80 backdrop-blur-md transition-colors hover:bg-white/10 hover:text-white;
	background-color: rgb(8 18 20 / 72%);
}
.yg-dock-main {
	border-color: rgb(255 236 190 / 55%);
	background:
		radial-gradient(120% 140% at 50% -20%, rgb(255 246 214 / 55%), transparent 55%),
		linear-gradient(180deg, #f2d48e, var(--yg-gold-deep));
	color: #2a2112;
	box-shadow:
		0 10px 28px rgb(196 154 74 / 35%),
		inset 0 1px 0 rgb(255 255 255 / 55%);
}
.yg-dock-main:hover:not(:disabled) {
	filter: brightness(1.05);
}
.yg-dock-main:disabled {
	filter: saturate(0.4) brightness(0.8);
}
.yg-dock[data-busy] .yg-dock-main {
	cursor: progress;
}
.yg-dock[data-action='update'] .yg-dock-main,
.yg-dock[data-action='download'] .yg-dock-main {
	border-color: rgb(160 220 212 / 45%);
	background:
		radial-gradient(120% 140% at 50% -20%, rgb(200 245 238 / 35%), transparent 55%),
		linear-gradient(180deg, var(--yg-jade-hi), var(--yg-jade));
	color: #f4fbfa;
	box-shadow:
		0 10px 28px rgb(45 102 99 / 45%),
		inset 0 1px 0 rgb(255 255 255 / 25%);
}
.yg-dock-fill {
	background: linear-gradient(90deg, #fff3cf, #fff);
	box-shadow: 0 0 12px rgb(255 243 207 / 80%);
	transition: transform 400ms ease;
}
.yg-dock-fill[data-indeterminate] {
	width: 35%;
	animation: yg-indeterminate 1.4s ease-in-out infinite;
}
.yg-dock-status-enter-active,
.yg-dock-status-leave-active {
	transition:
		opacity 200ms ease,
		transform 200ms ease;
}
.yg-dock-status-enter-from,
.yg-dock-status-leave-to {
	opacity: 0;
	transform: translateY(6px);
}
@keyframes yg-pulse {
	0% {
		box-shadow: 0 0 0 0 rgb(232 199 125 / 60%);
	}
	70%,
	100% {
		box-shadow: 0 0 0 0.45rem rgb(232 199 125 / 0%);
	}
}
@keyframes yg-indeterminate {
	0% {
		transform: translateX(-110%);
	}
	100% {
		transform: translateX(310%);
	}
}
@media (prefers-reduced-motion: reduce) {
	.yg-dock-pulse,
	.yg-dock-fill[data-indeterminate] {
		animation: none;
	}
	.yg-dock-fill {
		transition: none;
	}
}
</style>
