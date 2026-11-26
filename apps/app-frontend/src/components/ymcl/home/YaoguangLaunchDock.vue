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
					class="relative flex items-center gap-2 text-lg font-bold tracking-[0.12em] [&_svg]:size-5"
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
.yg-dock {
	--yg-tone-from: #f6dc9c;
	--yg-tone-to: #c99a45;
	--yg-tone-ink: #2a2112;
	--yg-tone-glow: rgb(201 154 69 / 40%);
}
.yg-dock[data-action='update'] {
	--yg-tone-from: #4fa597;
	--yg-tone-to: #2d6663;
	--yg-tone-ink: #f2fbf9;
	--yg-tone-glow: rgb(45 102 99 / 50%);
}
.yg-dock[data-action='download'] {
	--yg-tone-from: #7d86f2;
	--yg-tone-to: #4b4fbf;
	--yg-tone-ink: #f5f6ff;
	--yg-tone-glow: rgb(91 99 220 / 45%);
}
.yg-dock[data-action='retry'] {
	--yg-tone-from: #f2ad63;
	--yg-tone-to: #d0752e;
	--yg-tone-ink: #2b1606;
	--yg-tone-glow: rgb(208 117 46 / 40%);
}
.yg-dock-main {
	border-color: rgb(255 255 255 / 35%);
	background: linear-gradient(180deg, var(--yg-tone-from), var(--yg-tone-to));
	color: var(--yg-tone-ink);
	box-shadow:
		0 10px 28px var(--yg-tone-glow),
		inset 0 1px 0 rgb(255 255 255 / 45%);
}
.yg-dock-main:hover:not(:disabled) {
	filter: brightness(1.06);
}
.yg-dock-main:disabled {
	filter: saturate(0.45) brightness(0.8);
}
.yg-dock[data-busy] .yg-dock-main {
	cursor: progress;
	filter: none;
	border-color: rgb(232 199 125 / 35%);
	background: rgb(12 14 36 / 80%);
	color: #fff;
	box-shadow: 0 10px 28px rgb(0 0 0 / 35%);
	backdrop-filter: blur(12px);
}
.yg-dock[data-waiting] .yg-dock-main {
	border-color: rgb(240 160 75 / 60%);
}
.yg-dock-fill {
	background: linear-gradient(90deg, var(--yg-tone-to), var(--yg-tone-from));
	opacity: 0.85;
	transition: transform 400ms ease;
}
.yg-dock-fill[data-indeterminate] {
	width: 35%;
	animation: yg-indeterminate 1.4s ease-in-out infinite;
}
.yg-dock-caption {
	color: rgb(255 255 255 / 70%);
	text-shadow: 0 1px 6px rgb(0 0 0 / 60%);
}
.yg-dock-secondary :deep(> *) {
	@apply grid size-[3.25rem] place-items-center rounded-full border border-solid border-white/20 text-white/85 backdrop-blur-md transition-colors hover:text-white;
	background-color: rgb(12 14 36 / 65%);
}
.yg-dock-secondary :deep(> *:hover) {
	border-color: rgb(232 199 125 / 55%);
	color: #e8c77d;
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
	.yg-dock-fill[data-indeterminate] {
		animation: none;
	}
	.yg-dock-fill {
		transition: none;
	}
}
</style>
