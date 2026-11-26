<script setup lang="ts">
import { ServerIcon } from '@modrinth/assets'
import { defineMessages, useVIntl } from '@modrinth/ui'

import DomainImg from '@/components/ymcl/DomainImg.vue'
import type { DomainServerRow } from '@/composables/useDomainServers'

/**
 * 瑶光天工 sub-server switcher: every sub-server (survival, modded, …) is a
 * card with its own modpack, so choosing one decides what the launch dock
 * installs, updates or starts.
 */
defineProps<{
	servers: DomainServerRow[]
	selectedId: string
	disabled?: boolean
	/** Stacked list (used inside the server chip's popover). */
	vertical?: boolean
}>()
const emit = defineEmits<{ select: [serverId: string] }>()
const { formatMessage } = useVIntl()
const messages = defineMessages({
	label: { id: 'app.ymcl.yaoguang.servers.label', defaultMessage: 'Choose a server' },
	players: { id: 'app.ymcl.yaoguang.servers.players', defaultMessage: '{count} online' },
	offline: { id: 'app.ymcl.yaoguang.servers.offline', defaultMessage: 'Offline' },
	update: { id: 'app.ymcl.yaoguang.servers.update', defaultMessage: 'Update' },
	installed: { id: 'app.ymcl.yaoguang.servers.installed', defaultMessage: 'Installed' },
	noPack: { id: 'app.ymcl.yaoguang.servers.no-pack', defaultMessage: 'No pack' },
	pack: { id: 'app.ymcl.yaoguang.servers.pack', defaultMessage: 'Pack {version}' },
})

function statusLine(row: DomainServerRow): string {
	const parts: string[] = []
	if (row.status === 'offline') parts.push(formatMessage(messages.offline))
	else if (row.onlinePlayers != null)
		parts.push(formatMessage(messages.players, { count: row.onlinePlayers }))
	if (row.hasPack && row.targetVersion)
		parts.push(formatMessage(messages.pack, { version: row.targetVersion }))
	return parts.join(' · ')
}
</script>

<template>
	<div
		class="yg-servers"
		:class="{ 'yg-servers--vertical': vertical }"
		role="radiogroup" :aria-label="formatMessage(messages.label)">
		<button
			v-for="row in servers"
			:key="row.serverId"
			type="button"
			role="radio"
			:aria-checked="row.serverId === selectedId"
			:disabled="disabled"
			class="yg-server"
			@click="emit('select', row.serverId)"
		>
			<DomainImg
				:src="row.favicon"
				alt=""
				class="size-9 shrink-0 rounded-lg object-cover [image-rendering:pixelated]"
			>
				<template #fallback>
					<span class="grid size-9 shrink-0 place-items-center rounded-lg bg-white/10">
						<ServerIcon class="size-4 text-white/70" />
					</span>
				</template>
			</DomainImg>
			<span class="flex min-w-0 flex-1 flex-col gap-1 text-left">
				<span class="flex min-w-0 items-center gap-1.5">
					<span
						v-if="row.status !== 'unknown'"
						class="size-1.5 shrink-0 rounded-full"
						:class="row.status === 'online' ? 'bg-green' : 'bg-red'"
					/>
					<span class="truncate text-sm font-semibold" :title="row.name">{{ row.name }}</span>
				</span>
				<span class="truncate text-xs text-white/60">{{ statusLine(row) }}</span>
			</span>
			<span v-if="row.hasUpdate" class="yg-server-badge yg-server-badge--update">{{
				formatMessage(messages.update)
			}}</span>
			<span v-else-if="row.install" class="yg-server-badge">{{
				formatMessage(messages.installed)
			}}</span>
			<span v-else-if="!row.hasPack" class="yg-server-badge">{{
				formatMessage(messages.noPack)
			}}</span>
		</button>
	</div>
</template>

<style scoped>
.yg-servers {
	@apply flex gap-2 overflow-x-auto pb-1;
	scrollbar-width: none;
}
.yg-servers--vertical {
	@apply max-h-72 flex-col overflow-y-auto overflow-x-hidden pb-0;
}
.yg-servers--vertical .yg-server {
	@apply min-w-0 max-w-none flex-none;
}
.yg-server {
	@apply flex min-w-[11.5rem] max-w-[15rem] flex-1 cursor-pointer items-center gap-2.5 rounded-xl border border-solid px-3 py-2.5 text-white backdrop-blur-md transition-colors disabled:cursor-not-allowed disabled:opacity-60;
	border-color: rgb(232 199 125 / 18%);
	background: rgb(11 21 23 / 55%);
}
.yg-server:hover:not(:disabled) {
	border-color: rgb(232 199 125 / 45%);
}
.yg-server[aria-checked='true'] {
	border-color: rgb(232 199 125 / 75%);
	background: linear-gradient(135deg, rgb(45 102 99 / 75%), rgb(11 21 23 / 70%));
	box-shadow:
		inset 0 1px 0 rgb(255 250 240 / 12%),
		0 0 18px rgb(232 199 125 / 18%);
}
.yg-server:focus-visible {
	@apply outline outline-2 outline-offset-2 outline-white;
}
.yg-server-badge {
	@apply shrink-0 rounded-full px-2 py-0.5 text-[0.6875rem] font-medium text-white/70;
	background: rgb(255 255 255 / 8%);
}
.yg-server-badge--update {
	color: #0b1517;
	background: #e8c77d;
}
</style>
