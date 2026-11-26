<script setup lang="ts">
import { ChevronUpIcon, ServerIcon } from '@modrinth/assets'
import { defineMessages, useVIntl } from '@modrinth/ui'
import { onClickOutside } from '@vueuse/core'
import { computed, ref, useId } from 'vue'

import DomainImg from '@/components/ymcl/DomainImg.vue'
import type { DomainServerRow } from '@/composables/useDomainServers'

import YaoguangServerTabs from './YaoguangServerTabs.vue'

/**
 * 瑶光天工 server card (bottom left of the home): the chosen sub-server with its
 * pack version and update badge. With more than one sub-server it opens an upward
 * list to switch; each sub-server has its own pack.
 */
const props = defineProps<{
	servers: DomainServerRow[]
	selectedId: string
	disabled?: boolean
}>()
const emit = defineEmits<{ select: [serverId: string] }>()
const { formatMessage } = useVIntl()
const messages = defineMessages({
	switch: { id: 'app.ymcl.yaoguang.chip.switch', defaultMessage: 'Switch server' },
	update: { id: 'app.ymcl.yaoguang.servers.update', defaultMessage: 'Update' },
	pack: { id: 'app.ymcl.yaoguang.servers.pack', defaultMessage: 'Pack {version}' },
	players: { id: 'app.ymcl.yaoguang.servers.players', defaultMessage: '{count} online' },
	offline: { id: 'app.ymcl.yaoguang.servers.offline', defaultMessage: 'Offline' },
})
const root = ref<HTMLElement>()
const open = ref(false)
const listId = useId()
const selected = computed(() => props.servers.find((row) => row.serverId === props.selectedId))
const switchable = computed(() => props.servers.length > 1)
const detail = computed(() => {
	const row = selected.value
	if (!row) return ''
	const parts: string[] = []
	if (row.hasPack && row.targetVersion)
		parts.push(formatMessage(messages.pack, { version: row.targetVersion }))
	if (row.status === 'offline') parts.push(formatMessage(messages.offline))
	else if (row.onlinePlayers != null)
		parts.push(formatMessage(messages.players, { count: row.onlinePlayers }))
	return parts.join(' · ')
})
onClickOutside(root, () => (open.value = false))

function choose(serverId: string) {
	emit('select', serverId)
	open.value = false
}
</script>

<template>
	<div v-if="selected" ref="root" class="relative min-w-0">
		<div
			v-if="open && switchable"
			:id="listId"
			class="yg-chip-pop absolute bottom-full left-0 mb-2 w-[min(20rem,80vw)] p-2"
		>
			<YaoguangServerTabs
				vertical
				:servers="servers"
				:selected-id="selectedId"
				:disabled="disabled"
				@select="choose"
			/>
		</div>
		<button
			type="button"
			class="yg-chip"
			:disabled="disabled || !switchable"
			:aria-expanded="switchable ? open : undefined"
			:aria-controls="switchable ? listId : undefined"
			:aria-label="switchable ? `${selected.name} · ${formatMessage(messages.switch)}` : undefined"
			@click="open = !open"
		>
			<DomainImg
				:src="selected.favicon"
				alt=""
				class="size-12 shrink-0 rounded-lg border border-solid border-white/10 object-cover [image-rendering:pixelated]"
			>
				<template #fallback>
					<span
						class="grid size-12 shrink-0 place-items-center rounded-lg border border-solid border-white/10 bg-white/10"
					>
						<ServerIcon class="size-6 text-white/75" />
					</span>
				</template>
			</DomainImg>
			<span class="flex min-w-0 flex-col gap-0.5 text-left">
				<span class="truncate text-lg font-semibold">{{ selected.name }}</span>
				<span class="flex min-w-0 items-center gap-2">
					<span class="truncate text-sm text-white/50">{{ detail }}</span>
					<span v-if="selected.hasUpdate" class="yg-chip-badge">{{
						formatMessage(messages.update)
					}}</span>
				</span>
			</span>
			<ChevronUpIcon
				v-if="switchable"
				class="ml-1 size-4 shrink-0 text-white/60 transition-transform motion-reduce:transition-none"
				:class="{ 'rotate-180': !open }"
			/>
		</button>
	</div>
</template>

<style scoped>
.yg-chip {
	@apply flex max-w-[28rem] cursor-pointer items-center gap-3 rounded-xl border border-solid border-white/10 bg-black/50 p-4 text-white shadow-lg transition-colors disabled:cursor-default;
}
.yg-chip:hover:not(:disabled) {
	@apply border-white/25 bg-black/60;
}
.yg-chip:focus-visible {
	@apply outline outline-2 outline-offset-2 outline-white;
}
.yg-chip-badge {
	@apply shrink-0 rounded-md border border-solid px-2 py-0.5 text-xs font-medium;
	color: #c084fc;
	border-color: rgb(168 85 247 / 30%);
	background: rgb(168 85 247 / 15%);
	box-shadow: 0 0 8px rgb(147 51 234 / 20%);
}
.yg-chip-pop {
	@apply rounded-xl border border-solid border-white/10 bg-black/70 shadow-lg backdrop-blur-xl;
}
</style>
