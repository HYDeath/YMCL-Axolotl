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
		class="yg-dock flex min-w-0 flex-col items-end gap-1.5"
		:data-action="action"
		:data-busy="busy || undefined"
		:data-waiting="waiting || undefined"
	>
		<div class="flex items-center gap-2.5">
			<div class="yg-dock-secondary flex items-center gap-2.5"><slot name="secondary" /></div>
			<button
				type="button"
				class="yg-dock-main relative flex h-[3.25rem] min-w-[14rem] cursor-pointer items-center justify-center overflow-hidden rounded-full border border-solid px-7 transition active:translate-y-px disabled:cursor-not-allowed focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-[3px] focus-visible:outline-white"
				:disabled="disabled"
				:aria-busy="busy || undefined"
				@click="emit('activate')"
			>
				<span
					v-if="busy && !waiting"
					class="yg-dock-fill absolute inset-0 origin-left"
					:data-indeterminate="percent === null || undefined"
					:style="percent === null ? undefined : { transform: `scaleX(${percent / 100})` }"
					aria-hidden="true"
				/>
				<span
					class="relative z-[1] flex items-center gap-3 text-lg font-semibold tracking-wide [&_svg]:size-5"
					:role="busy ? 'status' : undefined"
					:aria-live="busy ? 'polite' : undefined"
				>
					<slot name="icon" /><template v-if="busy">{{ phase || label }}</template
					><template v-else>{{ label }}</template>
					<span v-if="busy && percent !== null && !waiting" class="tabular-nums tracking-normal"
						>{{ percent }}%</span
					>
				</span>
			</button>
		</div>
		<p
			v-if="busy ? detail || speedText || etaText : caption"
			class="yg-dock-caption m-0 flex max-w-full flex-wrap justify-end gap-x-3 truncate pr-4 text-xs tabular-nums"
		>
			<template v-if="busy">
				<span v-if="detail">{{ detail }}</span>
				<span v-if="speedText">{{ speedText }}</span>
				<span v-if="etaText">{{ etaText }}</span>
			</template>
			<span v-else>{{ caption }}</span>
		</p>
	</div>
</template>

<style scoped>
/* Colours, shimmer and button shapes follow TwintailLauncher's GameButton / ActionBar (GPL-3.0). */
.yg-dock {
	--yg-tone: #9333ea;
	--yg-tone-hover: #7e22ce;
	--yg-tone-border: #a855f7;
	--yg-tone-shadow: rgb(88 28 135 / 35%);
}
.yg-dock[data-action='update'] {
	--yg-tone: #16a34a;
	--yg-tone-hover: #15803d;
	--yg-tone-border: #22c55e;
	--yg-tone-shadow: rgb(20 83 45 / 35%);
}
.yg-dock[data-action='download'] {
	--yg-tone: #2563eb;
	--yg-tone-hover: #1d4ed8;
	--yg-tone-border: #3b82f6;
	--yg-tone-shadow: rgb(30 58 138 / 35%);
}
.yg-dock[data-action='retry'] {
	--yg-tone: #d97706;
	--yg-tone-hover: #b45309;
	--yg-tone-border: #f59e0b;
	--yg-tone-shadow: rgb(120 53 15 / 35%);
}
.yg-dock-main {
	min-width: 15rem;
	border-color: var(--yg-tone-border);
	background: var(--yg-tone);
	color: #fff;
	box-shadow: 0 10px 15px -3px var(--yg-tone-shadow), 0 4px 6px -4px var(--yg-tone-shadow);
	transition:
		background-color 300ms ease-out,
		box-shadow 300ms ease-out,
		transform 300ms ease-out;
}
.yg-dock-main:hover:not(:disabled) {
	background: var(--yg-tone-hover);
}
.yg-dock-main:disabled {
	filter: brightness(0.75);
}
.yg-dock-main::after {
	content: '';
	position: absolute;
	inset: 0;
	pointer-events: none;
	transform: translateX(-100%);
	background: linear-gradient(90deg, transparent, rgb(255 255 255 / 20%), transparent);
	animation: yg-shimmer 2s infinite;
}
.yg-dock[data-busy] .yg-dock-main {
	cursor: progress;
	filter: none;
	border-color: rgb(255 255 255 / 15%);
	background: rgb(0 0 0 / 55%);
	box-shadow: 0 10px 15px -3px rgb(0 0 0 / 30%);
	backdrop-filter: blur(12px);
}
.yg-dock[data-busy] .yg-dock-main::after,
.yg-dock-main:disabled::after {
	animation: none;
	opacity: 0;
}
.yg-dock[data-waiting] .yg-dock-main {
	border-color: #f59e0b;
}
.yg-dock-fill {
	background: var(--yg-tone);
	transition: transform 400ms ease;
}
.yg-dock-fill[data-indeterminate] {
	width: 35%;
	animation: yg-indeterminate 1.4s ease-in-out infinite;
}
.yg-dock-caption {
	color: rgb(255 255 255 / 85%);
	text-shadow: 0 1px 3px rgb(0 0 0 / 80%);
}
.yg-dock-secondary :deep(> *) {
	@apply grid size-[3.25rem] place-items-center rounded-full border border-solid border-white/20 text-white transition-colors;
	background-color: var(--yg-tone);
	box-shadow: 0 10px 15px -3px var(--yg-tone-shadow);
}
.yg-dock-secondary :deep(> *:hover) {
	background-color: var(--yg-tone-hover);
}
.yg-dock[data-busy] .yg-dock-secondary :deep(> *) {
	background-color: rgb(0 0 0 / 55%);
}
@keyframes yg-shimmer {
	100% {
		transform: translateX(100%);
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
	.yg-dock-main::after,
	.yg-dock-fill[data-indeterminate] {
		animation: none;
	}
	.yg-dock-fill {
		transition: none;
	}
}
</style>
