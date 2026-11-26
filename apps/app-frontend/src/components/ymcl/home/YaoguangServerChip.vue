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
	/** Static card (before sign-in): logo, title and hint; clicking emits `activate`. */
	placeholder?: { title: string; subtitle: string; logo?: string | null } | null
}>()
const emit = defineEmits<{ select: [serverId: string]; activate: [] }>()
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
	<button
		v-if="placeholder"
		type="button"
		class="yg-chip"
		:disabled="disabled"
		@click="emit('activate')"
	>
		<DomainImg :src="placeholder.logo" alt="" class="size-10 shrink-0 rounded-xl object-contain">
			<template #fallback>
				<span class="grid size-10 shrink-0 place-items-center rounded-xl bg-white/10">
					<ServerIcon class="size-5 text-white/75" />
				</span>
			</template>
		</DomainImg>
		<span class="flex min-w-0 flex-col gap-0.5 text-left">
			<span class="truncate text-sm font-semibold">{{ placeholder.title }}</span>
			<span class="truncate text-xs text-white/60">{{ placeholder.subtitle }}</span>
		</span>
	</button>
	<div v-else-if="selected" ref="root" class="relative min-w-0">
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
				class="size-10 shrink-0 rounded-xl object-cover [image-rendering:pixelated]"
			>
				<template #fallback>
					<span class="grid size-10 shrink-0 place-items-center rounded-xl bg-white/10">
						<ServerIcon class="size-5 text-white/75" />
					</span>
				</template>
			</DomainImg>
			<span class="flex min-w-0 flex-col gap-0.5 text-left">
				<span class="flex min-w-0 items-center gap-2">
					<span class="truncate text-sm font-semibold">{{ selected.name }}</span>
					<span v-if="selected.hasUpdate" class="yg-chip-badge">{{
						formatMessage(messages.update)
					}}</span>
				</span>
				<span class="truncate text-xs text-white/60">{{ detail }}</span>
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
	@apply flex max-w-[20rem] cursor-pointer items-center gap-3 rounded-2xl border border-solid py-2 pl-2 pr-4 text-white backdrop-blur-md transition-colors disabled:cursor-default;
	border-color: rgb(255 255 255 / 14%);
	background: rgb(12 14 36 / 68%);
}
.yg-chip:hover:not(:disabled) {
	border-color: rgb(232 199 125 / 50%);
}
.yg-chip:focus-visible {
	@apply outline outline-2 outline-offset-2 outline-white;
}
.yg-chip-badge {
	@apply shrink-0 rounded-full px-2 py-0.5 text-[0.6875rem] font-semibold;
	color: #0b1517;
	background: #e8c77d;
}
.yg-chip-pop {
	@apply rounded-2xl border border-solid backdrop-blur-xl;
	border-color: rgb(232 199 125 / 25%);
	background: rgb(12 14 36 / 88%);
	box-shadow: 0 16px 40px rgb(0 0 0 / 45%);
}
</style>
