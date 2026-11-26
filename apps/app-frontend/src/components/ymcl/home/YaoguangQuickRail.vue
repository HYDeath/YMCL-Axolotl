<script setup lang="ts">
import { defineMessages, useVIntl } from '@modrinth/ui'
import { computed } from 'vue'
import { RouterLink } from 'vue-router'

import { splitDataSourceId } from '@/helpers/ymcl-home'
import { dataSourceNavIcon, domainPageRoute } from '@/helpers/ymcl-domain'
import { useYmclStore } from '@/store/ymcl'

/** Shortcut rail in the 瑶光天工 home header: one button per published domain page. */
const store = useYmclStore()
const { formatMessage } = useVIntl()
const messages = defineMessages({
	label: { id: 'app.ymcl.yaoguang.rail.label', defaultMessage: 'Shortcuts' },
})
const links = computed(() =>
	(store.manifest?.pages ?? []).slice(0, 6).map((page) => ({
		id: page.id,
		title: page.title || page.id,
		to: domainPageRoute(page.id),
		icon: dataSourceNavIcon(
			page.data_source ? splitDataSourceId(page.data_source)?.sourceCode : null,
			page.renderer,
		),
	})),
)
</script>

<template>
	<nav v-if="links.length" class="yg-rail" :aria-label="formatMessage(messages.label)">
		<RouterLink
			v-for="link in links"
			:key="link.id"
			:to="link.to"
			class="yg-rail-link"
			:aria-label="link.title"
			:title="link.title"
		>
			<component :is="link.icon" class="size-5" />
			<span class="yg-rail-tip" aria-hidden="true">{{ link.title }}</span>
		</RouterLink>
	</nav>
</template>

<style scoped>
.yg-rail {
	@apply flex gap-1 rounded-full p-1 backdrop-blur-md;
	border: 1px solid rgb(232 199 125 / 20%);
	background: rgb(11 21 23 / 50%);
}
.yg-rail-link {
	@apply relative grid size-9 place-items-center rounded-full text-white/80 transition-colors hover:text-white focus-visible:outline focus-visible:outline-2 focus-visible:outline-white;
}
.yg-rail-link:hover {
	color: #e8c77d;
	background: rgb(45 102 99 / 60%);
}
.yg-rail-tip {
	@apply pointer-events-none absolute left-1/2 top-full z-10 mt-2 -translate-x-1/2 whitespace-nowrap rounded-md px-2 py-1 text-xs opacity-0 transition-opacity;
	background: rgb(11 21 23 / 85%);
}
.yg-rail-link:hover .yg-rail-tip,
.yg-rail-link:focus-visible .yg-rail-tip {
	@apply opacity-100;
}
</style>
