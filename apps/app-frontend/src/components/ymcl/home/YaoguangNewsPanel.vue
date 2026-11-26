<script setup lang="ts">
import { ChevronRightIcon, RefreshCwIcon } from '@modrinth/assets'
import { defineMessages, useVIntl } from '@modrinth/ui'
import { invoke } from '@tauri-apps/api/core'
import { computed, onUnmounted, ref, watch } from 'vue'
import { RouterLink } from 'vue-router'

import DomainRecordDetailModal from '@/components/ymcl/DomainRecordDetailModal.vue'
import { domainPageRoute } from '@/helpers/ymcl-domain'
import { type NormalizedYmclEnvelope, normalizeYmclEnvelope, ymclRecordTitle } from '@/helpers/ymcl-envelope'
import { resolveDataCardSource, resolveDataSourceTitle } from '@/helpers/ymcl-home'
import { useYmclStore } from '@/store/ymcl'

/**
 * 瑶光天工 news board: one tab per highlight source (activities, announcements,
 * changelogs, …), compact rows with tag, title and date, a "more" link to the
 * source's full page. Sources come from the admin's home settings.
 */
const props = defineProps<{ sources: string[]; preview?: boolean }>()
const store = useYmclStore()
const { formatMessage } = useVIntl()
const ROWS = 5
const messages = defineMessages({
	label: { id: 'app.ymcl.yaoguang.news.label', defaultMessage: 'News' },
	more: { id: 'app.ymcl.yaoguang.news.more', defaultMessage: 'More' },
	empty: { id: 'app.ymcl.yaoguang.news.empty', defaultMessage: 'Nothing here yet.' },
	error: { id: 'app.ymcl.yaoguang.news.error', defaultMessage: 'Could not load.' },
	retry: { id: 'app.ymcl.yaoguang.news.retry', defaultMessage: 'Retry' },
	pinned: { id: 'app.ymcl.yaoguang.news.pinned', defaultMessage: 'Pinned' },
	untitled: { id: 'app.ymcl.yaoguang.news.untitled', defaultMessage: 'Untitled' },
})

type Source = { id: string; providerCode: string; sourceCode: string; title: string; page?: string }
type State = { envelope: NormalizedYmclEnvelope; loading: boolean; failed: boolean }

const sources = computed<Source[]>(() =>
	[...new Set(props.sources)].flatMap((id) => {
		const declaration = store.manifest?.data_sources.find((source) => source.id === id)
		if (!declaration) return []
		const binding = resolveDataCardSource(id, [declaration])
		if (!binding) return []
		const page = store.manifest?.pages.find((item) => item.data_source === id)
		return [
			{
				...binding,
				id,
				page: page?.id,
				title: resolveDataSourceTitle({
					id,
					declarationTitle: declaration.title ?? declaration.name ?? declaration.label,
					pageTitle: page?.title,
				}),
			},
		]
	}),
)
const states = ref<Record<string, State>>({})
const chosen = ref('')
const current = computed(() => {
	const list = sources.value
	const picked = list.find((item) => item.id === chosen.value)
	if (picked) return picked
	return (
		list.find((item) => (states.value[item.id]?.envelope.records.length ?? 0) > 0) ?? list[0] ?? null
	)
})
const currentState = computed(() => (current.value ? states.value[current.value.id] : undefined))
const rows = computed(() => currentState.value?.envelope.records.slice(0, ROWS) ?? [])
const active = ref<{ record: Record<string, unknown>; envelope: NormalizedYmclEnvelope } | null>(
	null,
)
const detail = ref<InstanceType<typeof DomainRecordDetailModal>>()
let generation = 0

async function load(source: Source) {
	const context = generation
	const state = states.value[source.id]
	state.loading = true
	state.failed = false
	try {
		const raw = await invoke<unknown>('plugin:ymcl|ymcl_data_fetch', {
			providerCode: source.providerCode,
			sourceCode: source.sourceCode,
			query: new URLSearchParams({ page: '1', pageSize: String(ROWS) }).toString(),
		})
		if (context !== generation) return
		state.envelope = normalizeYmclEnvelope(
			raw,
			(store.manifest?.actions as { allow?: string[] })?.allow ?? [],
		)
	} catch {
		if (context === generation) state.failed = true
	} finally {
		if (context === generation) state.loading = false
	}
}

function reload() {
	generation++
	states.value = {}
	if (store.isPersonal || store.loadingManifest) return
	for (const source of sources.value) {
		states.value[source.id] = {
			envelope: normalizeYmclEnvelope(null),
			loading: false,
			failed: false,
		}
	}
	void Promise.allSettled(sources.value.map(load))
}

watch(
	[
		() => JSON.stringify(sources.value),
		() => store.activeDomainId,
		() => store.session,
		() => store.dataEpoch,
		() => store.loadingManifest,
	],
	reload,
	{ immediate: true },
)
onUnmounted(() => {
	generation++
})

function recordDate(record: Record<string, unknown>) {
	const value = record.publishedAt ?? record.published_at ?? record.date
	if (typeof value !== 'string' && typeof value !== 'number') return ''
	const timestamp =
		typeof value === 'number' || /^\d+$/.test(value) ? Number(value) : Date.parse(value)
	const date = new Date(timestamp)
	if (!Number.isFinite(timestamp) || timestamp <= 0 || Number.isNaN(date.getTime())) return ''
	return `${String(date.getMonth() + 1).padStart(2, '0')}/${String(date.getDate()).padStart(2, '0')}`
}

function tagColor(record: Record<string, unknown>) {
	const value = record.tagColor ?? record.tag_color
	return typeof value === 'string' && /^#[0-9a-f]{6}$/i.test(value) ? value : null
}

function open(record: Record<string, unknown>) {
	if (props.preview || !currentState.value) return
	active.value = { record, envelope: currentState.value.envelope }
	detail.value?.show()
}
</script>

<template>
	<section v-if="sources.length" class="yg-news" :aria-label="formatMessage(messages.label)">
		<header class="flex items-center gap-1">
			<div class="flex min-w-0 flex-1 gap-1" role="tablist">
				<button
					v-for="source in sources"
					:key="source.id"
					type="button"
					role="tab"
					class="yg-news-tab"
					:aria-selected="current?.id === source.id"
					@click="chosen = source.id"
				>
					{{ source.title }}
				</button>
			</div>
			<RouterLink
				v-if="current?.page && !preview"
				:to="domainPageRoute(current.page)"
				class="flex shrink-0 items-center gap-0.5 text-xs text-white/60 hover:text-white"
				>{{ formatMessage(messages.more) }}<ChevronRightIcon class="size-3.5"
			/></RouterLink>
		</header>
		<div class="mt-2 min-h-0 flex-1 overflow-y-auto overscroll-contain" role="tabpanel">
			<p
				v-if="currentState?.failed"
				class="m-0 flex items-center gap-3 py-6 text-xs text-white/70"
				role="status"
			>
				{{ formatMessage(messages.error) }}
				<button
					type="button"
					class="inline-flex items-center gap-1 border-0 bg-transparent p-0 text-white"
					@click="current && load(current)"
				>
					<RefreshCwIcon class="size-3" />{{ formatMessage(messages.retry) }}
				</button>
			</p>
			<div
				v-else-if="currentState?.loading && !rows.length"
				class="flex flex-col gap-3 py-4"
				aria-hidden="true"
			>
				<span class="h-3 rounded bg-white/10" /><span class="h-3 w-3/4 rounded bg-white/10" />
				<span class="h-3 w-5/6 rounded bg-white/10" />
			</div>
			<p v-else-if="!rows.length" class="m-0 py-6 text-xs text-white/60">
				{{ formatMessage(messages.empty) }}
			</p>
			<ul v-else class="m-0 list-none p-0">
				<li v-for="(record, index) in rows" :key="index">
					<button
						type="button"
						class="yg-news-row"
						:disabled="preview"
						@click="open(record)"
					>
						<span
							class="yg-news-tag"
							:class="{ 'yg-news-tag--pinned': record.pinned === true }"
							:style="tagColor(record) ? { '--yg-tag': tagColor(record) } : undefined"
							>{{ record.pinned === true ? formatMessage(messages.pinned) : current?.title }}</span
						>
						<span class="min-w-0 flex-1 truncate">{{
							ymclRecordTitle(record) || formatMessage(messages.untitled)
						}}</span>
						<span class="shrink-0 tabular-nums text-white/50">{{ recordDate(record) }}</span>
					</button>
				</li>
			</ul>
		</div>
		<DomainRecordDetailModal
			ref="detail"
			:record="active?.record ?? null"
			:item-actions="active?.envelope.itemActions"
			:allow="active?.envelope.allow"
			:page-title="current?.title"
			@reload="reload"
		/>
	</section>
</template>

<style scoped>
.yg-news {
	@apply flex min-h-0 flex-col rounded-2xl p-4 text-white backdrop-blur-xl;
	border: 1px solid rgb(232 199 125 / 22%);
	background: linear-gradient(160deg, rgb(20 22 52 / 72%), rgb(8 10 30 / 78%));
	box-shadow: inset 0 1px 0 rgb(255 250 240 / 8%);
}
.yg-news-tab {
	@apply relative cursor-pointer border-0 bg-transparent px-2.5 pb-2 pt-1 text-sm text-white/60 transition-colors hover:text-white;
}
.yg-news-tab[aria-selected='true'] {
	@apply font-semibold text-white;
}
.yg-news-tab[aria-selected='true']::after {
	content: '';
	@apply absolute inset-x-2.5 bottom-0 h-0.5 rounded-full;
	background: linear-gradient(90deg, transparent, #e8c77d, transparent);
}
.yg-news-row {
	@apply flex w-full min-w-0 cursor-pointer items-center gap-2.5 rounded-lg border-0 bg-transparent px-2 py-2 text-left text-sm text-white/90 transition-colors disabled:cursor-default;
}
.yg-news-row:hover:not(:disabled) {
	background: rgb(232 199 125 / 10%);
	color: #fff;
}
.yg-news-tag {
	@apply shrink-0 rounded px-1.5 py-0.5 text-[0.6875rem] font-medium;
	color: var(--yg-tag, #e8c77d);
	border: 1px solid color-mix(in srgb, var(--yg-tag, #e8c77d) 55%, transparent);
}
.yg-news-tag--pinned {
	color: #0b1517;
	background: #e8c77d;
	border-color: #e8c77d;
}
</style>
