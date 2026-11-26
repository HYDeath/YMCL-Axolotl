<script setup lang="ts">
import { CalendarIcon, ClockIcon } from '@modrinth/assets'
import { defineMessages, useFormatDateTime, useVIntl } from '@modrinth/ui'
import { computed } from 'vue'

import { playTimeParts, type YaoguangPlayStats } from './yaoguang-home'

/** Twintail-style stats panel (play time | last played) for the chosen sub-server's pack. */
const props = defineProps<{ stats: YaoguangPlayStats | null }>()
const { formatMessage } = useVIntl()
const formatDate = useFormatDateTime({ dateStyle: 'medium' })
const messages = defineMessages({
	playTime: { id: 'app.ymcl.yaoguang.stats.play-time', defaultMessage: 'Play time' },
	lastPlayed: { id: 'app.ymcl.yaoguang.stats.last-played', defaultMessage: 'Last played' },
	minutes: { id: 'app.ymcl.yaoguang.stats.minutes', defaultMessage: '{count} min' },
	hours: { id: 'app.ymcl.yaoguang.stats.hours', defaultMessage: '{count} h' },
	never: { id: 'app.ymcl.yaoguang.stats.never', defaultMessage: 'Never' },
	none: { id: 'app.ymcl.yaoguang.stats.none', defaultMessage: '—' },
})
const playTime = computed(() => {
	const seconds = props.stats?.playSeconds
	if (seconds == null) return formatMessage(messages.none)
	const parts = playTimeParts(seconds)
	return formatMessage(parts.unit === 'hours' ? messages.hours : messages.minutes, {
		count: parts.value,
	})
})
const lastPlayed = computed(() => {
	if (props.stats?.playSeconds == null) return formatMessage(messages.none)
	const date = props.stats.lastPlayed
	return date && !Number.isNaN(date.getTime()) ? formatDate(date) : formatMessage(messages.never)
})
</script>

<template>
	<div class="yg-stats">
		<div class="yg-stat">
			<ClockIcon class="size-5 shrink-0 text-white/70" />
			<span class="flex min-w-0 flex-col">
				<span class="yg-stat-label">{{ formatMessage(messages.playTime) }}</span>
				<span class="yg-stat-value">{{ playTime }}</span>
			</span>
		</div>
		<span class="yg-stat-divider" aria-hidden="true" />
		<div class="yg-stat">
			<CalendarIcon class="size-5 shrink-0 text-white/70" />
			<span class="flex min-w-0 flex-col">
				<span class="yg-stat-label">{{ formatMessage(messages.lastPlayed) }}</span>
				<span class="yg-stat-value">{{ lastPlayed }}</span>
			</span>
		</div>
	</div>
</template>

<style scoped>
.yg-stats {
	@apply flex items-stretch rounded-2xl border border-solid px-1 backdrop-blur-md;
	border-color: rgb(255 255 255 / 14%);
	background: rgb(12 14 36 / 62%);
}
.yg-stat {
	@apply flex items-center gap-2.5 px-3 py-2;
}
.yg-stat-label {
	@apply text-[0.625rem] font-semibold uppercase tracking-[0.12em] text-white/55;
}
.yg-stat-value {
	@apply truncate text-sm font-bold text-white;
}
.yg-stat-divider {
	@apply my-2 w-px bg-white/15;
}
</style>
