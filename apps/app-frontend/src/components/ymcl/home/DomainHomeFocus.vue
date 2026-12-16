<script setup lang="ts">
import {
	ArrowUpRightIcon,
	ChevronLeftIcon,
	ChevronRightIcon,
	RefreshCwIcon,
	SpinnerIcon,
} from '@modrinth/assets'
import { defineMessages, useFormatDateTime, useVIntl } from '@modrinth/ui'
import { invoke } from '@tauri-apps/api/core'
import { useElementSize } from '@vueuse/core'
import { computed, onUnmounted, ref, watch } from 'vue'

import DomainRecordDetailModal from '@/components/ymcl/DomainRecordDetailModal.vue'
import {
	type NormalizedYmclEnvelope,
	normalizeYmclEnvelope,
	ymclRecordSummary,
	ymclRecordTitle,
} from '@/helpers/ymcl-envelope'
import { resolveDataCardSource, resolveDataSourceTitle } from '@/helpers/ymcl-home'
import { useYmclStore } from '@/store/ymcl'

const props = defineProps<{ sources: string[]; preview?: boolean }>()
const { formatMessage } = useVIntl()
const formatDate = useFormatDateTime({ dateStyle: 'medium' })
const store = useYmclStore()
const BATCH_SIZE = 8
const messages = defineMessages({
	title: { id: 'app.ymcl.landing.focus', defaultMessage: 'Domain highlights' },
	refresh: { id: 'app.ymcl.landing.focus-refresh', defaultMessage: 'Refresh highlights' },
	all: { id: 'app.ymcl.landing.focus-all', defaultMessage: 'All' },
	empty: { id: 'app.ymcl.landing.focus-empty', defaultMessage: 'No highlights yet.' },
	error: { id: 'app.ymcl.landing.focus-error', defaultMessage: 'Could not load highlights.' },
	retry: { id: 'app.ymcl.landing.retry', defaultMessage: 'Retry' },
	untitled: { id: 'app.ymcl.landing.untitled', defaultMessage: 'Untitled' },
	pinned: { id: 'app.ymcl.landing.focus-pinned', defaultMessage: 'Pinned' },
	previous: { id: 'app.ymcl.landing.focus-previous', defaultMessage: 'Previous highlights' },
	next: { id: 'app.ymcl.landing.focus-next', defaultMessage: 'Next highlights' },
	page: { id: 'app.ymcl.landing.focus-page', defaultMessage: 'Page {page}' },
})
type Source = { id: string; providerCode: string; sourceCode: string; title: string }
type SourceState = {
	envelope: NormalizedYmclEnvelope
	page: number
	more: boolean
	loading: boolean
	failed: boolean
}
const selected = ref('')
const states = ref<Record<string, SourceState>>({})
const active = ref<{
	record: Record<string, unknown>
	envelope: NormalizedYmclEnvelope
	title: string
} | null>(null)
const detail = ref<InstanceType<typeof DomainRecordDetailModal>>()
let generation = 0
const publicWebsiteSources = new Set(['activities', 'announcements', 'changelogs'])
const sources = computed<Source[]>(() =>
	[...new Set(props.sources)].flatMap((id) => {
		const declaration = store.manifest?.data_sources.find((source) => source.id === id)
		if (!declaration) return []
		const binding = resolveDataCardSource(id, [declaration])
		if (!binding) return []
		if (
			store.loginRequired &&
			(!store.isLauncherSite ||
				binding.providerCode !== 'website-content' ||
				!publicWebsiteSources.has(binding.sourceCode))
		) return []
		const page = store.manifest?.pages.find((page) => page.data_source === id)
		return [
			{
				...binding,
				id,
				title: resolveDataSourceTitle({
					id,
					declarationTitle: declaration.title ?? declaration.name ?? declaration.label,
					pageTitle: page?.title,
				}),
			},
		]
	}),
)
const list = ref<HTMLElement>()
const { height } = useElementSize(list)
const pageSize = computed(() => Math.max(1, Math.min(4, Math.floor(height.value / 70))))
const page = ref(1)
const visibleSources = computed(() =>
	sources.value.filter((item) => (!selected.value || item.id === selected.value) && states.value[item.id]),
)
const refreshing = ref(false)
const loading = computed(
	() => refreshing.value || visibleSources.value.some(({ id }) => states.value[id].loading),
)
/** Rows are shown only while no earlier content exists; refreshes keep what is on screen. */
const firstLoad = computed(
	() =>
		!refreshing.value && visibleSources.value.some(({ id }) => states.value[id].loading && states.value[id].page === 0),
)
const failed = computed(() => visibleSources.value.filter(({ id }) => states.value[id].failed))
const more = computed(() => visibleSources.value.filter(({ id }) => states.value[id].more))
const total = computed(() => {
	let count = 0
	for (const { id } of visibleSources.value) {
		const { envelope, more } = states.value[id]
		if (!more) count += envelope.records.length
		else if (envelope.total == null) return null
		else count += envelope.total
	}
	return Math.ceil(count / pageSize.value)
})
// Interleave equally ranked items from each feed. Stop at the first missing batch
// so fetching another page never reorders highlights the user has already read.
const items = computed(() => {
	const rows: { binding: Source; record: Record<string, unknown> }[] = []
	const limit = Math.min(...more.value.map(({ id }) => states.value[id].envelope.records.length))
	for (let i = 0; i < limit; i++) {
		const before = rows.length
		for (const binding of visibleSources.value) {
			const record = states.value[binding.id].envelope.records[i]
			if (record) rows.push({ binding, record })
		}
		if (before === rows.length) break
	}
	return rows
})
const end = computed(() => page.value * pageSize.value)
const pageItems = computed(() => items.value.slice(end.value - pageSize.value, end.value))

async function fetchBatch(binding: Source, page: number) {
	const raw = await invoke<unknown>('plugin:ymcl|ymcl_data_fetch', {
		providerCode: binding.providerCode,
		sourceCode: binding.sourceCode,
		query: new URLSearchParams({ page: String(page), pageSize: String(BATCH_SIZE) }).toString(),
	})
	return normalizeYmclEnvelope(
		raw,
		store.loginRequired ? [] : (store.manifest?.actions as { allow?: string[] })?.allow ?? [],
	)
}

function stateAfter(previous: NormalizedYmclEnvelope['records'], batch: NormalizedYmclEnvelope, page: number) {
	const records = [...previous, ...batch.records]
	return {
		envelope: { ...batch, records },
		page,
		more:
			batch.total == null
				? batch.records.length >= BATCH_SIZE
				: batch.records.length > 0 && records.length < batch.total,
		loading: false,
		failed: false,
	}
}

async function loadPage(binding: Source) {
	const state = states.value[binding.id]
	if (!state || state.loading) return
	const page = state.page + 1
	const context = generation
	state.loading = true
	state.failed = false
	try {
		const batch = await fetchBatch(binding, page)
		if (context !== generation) return
		Object.assign(state, stateAfter(state.envelope.records, batch, page))
	} catch {
		if (context === generation) {
			state.failed = true
			state.more = false
		}
	} finally {
		if (context === generation) state.loading = false
	}
}

function emptyState(): SourceState {
	return { envelope: normalizeYmclEnvelope(null), page: 0, more: true, loading: false, failed: false }
}

let loadedScope = ''
const scopeKey = () =>
	JSON.stringify([store.activeDomainId, store.session?.session.user_id ?? null, store.loginRequired])

/** Clears the panel; only for a different domain, account or source set. */
function resetAndLoad(scope: string) {
	generation++
	refreshing.value = false
	detail.value?.hide()
	active.value = null
	states.value = {}
	page.value = 1
	loadedScope = scope
	for (const binding of sources.value) states.value[binding.id] = emptyState()
	void Promise.allSettled(sources.value.map((binding) => loadPage(binding)))
}

/**
 * Re-pulls the first page of every feed in the background and swaps it in
 * only when it differs, so the panel never blanks while refreshing.
 */
async function revalidate() {
	const context = ++generation
	refreshing.value = true
	const bindings = sources.value
	const results = await Promise.allSettled(bindings.map((binding) => fetchBatch(binding, 1)))
	if (context !== generation) return
	refreshing.value = false
	const next: Record<string, SourceState> = {}
	bindings.forEach((binding, index) => {
		const previous = states.value[binding.id]
		const result = results[index]
		if (result.status === 'rejected') {
			next[binding.id] = previous ?? { ...emptyState(), more: false, failed: true }
			return
		}
		const fresh = stateAfter([], result.value, 1)
		const unchanged =
			previous &&
			JSON.stringify(previous.envelope.records.slice(0, fresh.envelope.records.length)) ===
				JSON.stringify(fresh.envelope.records) &&
			previous.envelope.total === fresh.envelope.total
		next[binding.id] = unchanged ? { ...previous, loading: false, failed: false } : fresh
	})
	states.value = next
	if (total.value && page.value > total.value) page.value = total.value
}

function reload() {
	if (!sources.value.some((item) => item.id === selected.value)) selected.value = ''
	if (store.isPersonal) {
		generation++
		states.value = {}
		loadedScope = ''
		return
	}
	if (store.loadingManifest) return
	const scope = scopeKey()
	const sameSources = sources.value.every((binding) => states.value[binding.id])
	const hasContent = Object.values(states.value).some((state) => state.page > 0)
	if (scope !== loadedScope || !sameSources || !hasContent) resetAndLoad(scope)
	else void revalidate()
}

watch(
	[
		() => JSON.stringify(sources.value),
		() => store.activeDomainId,
		() => store.session?.session.user_id,
		() => store.dataEpoch,
		() => store.loginRequired,
		() => store.loadingManifest,
	],
	reload,
	{ immediate: true },
)
onUnmounted(() => {
	generation++
})

watch(selected, () => { page.value = 1 })
watch(pageSize, (size, previous) => {
	page.value = Math.floor(((page.value - 1) * previous) / size) + 1
})
watch([items, end, loading], () => {
	if (loading.value || end.value < items.value.length || !more.value.length) return
	const shortest = Math.min(...more.value.map(({ id }) => states.value[id].envelope.records.length))
	for (const source of more.value) {
		if (states.value[source.id].envelope.records.length === shortest) void loadPage(source)
	}
})
function recordDate(record: Record<string, unknown>) {
	const value = record.publishedAt ?? record.published_at ?? record.date
	if (typeof value !== 'string' && typeof value !== 'number') return ''
	const timestamp =
		typeof value === 'number' || /^\d+$/.test(value) ? Number(value) : Date.parse(value)
	return Number.isFinite(timestamp) && timestamp > 0 && !Number.isNaN(new Date(timestamp).getTime())
		? formatDate(timestamp)
		: ''
}
function open(record: Record<string, unknown>, binding: Source) {
	if (props.preview) return
	active.value = { record, envelope: states.value[binding.id].envelope, title: binding.title }
	detail.value?.show()
}
</script>

<template>
	<aside
		class="focus-panel flex min-h-0 min-w-0 max-h-full flex-col overflow-hidden rounded-[var(--radius-xl)] border border-white/15 bg-black/40 text-white backdrop-blur-xl"
		:aria-label="formatMessage(messages.title)"
	>
		<div class="flex shrink-0 items-center justify-between gap-4">
			<h2 class="m-0 text-sm font-semibold text-white">{{ formatMessage(messages.title) }}</h2>
			<SpinnerIcon v-if="loading" class="h-4 w-4 animate-spin" aria-hidden="true" />
			<button
				v-else
				type="button"
				class="border-0 bg-transparent p-0 text-white/60 hover:text-white"
				:aria-label="formatMessage(messages.refresh)"
				@click="reload"
			>
				<RefreshCwIcon class="h-4 w-4" />
			</button>
		</div>
		<div v-if="sources.length > 1" class="mt-2 flex shrink-0 flex-wrap gap-1">
			<button type="button" class="focus-tab" :aria-pressed="!selected" @click="selected = ''">
				{{ formatMessage(messages.all) }}
			</button>
			<button
				v-for="item in sources"
				:key="item.id"
				type="button"
				class="focus-tab"
				:aria-pressed="item.id === selected"
				@click="selected = item.id"
			>
				{{ item.title }}
			</button>
		</div>
		<section ref="list" class="mt-1 grid min-h-0 flex-1 auto-rows-fr" :aria-busy="loading">
			<p v-if="!pageItems.length && !firstLoad && !refreshing && !failed.length" class="m-0 self-center text-center text-sm text-white/70">
				{{ formatMessage(messages.empty) }}
			</p>
			<button
				v-for="({ binding, record }, index) in pageItems"
				:key="`${page}:${binding.id}:${index}`"
				type="button"
				class="group flex w-full min-w-0 flex-col justify-center gap-1 border-0 border-b border-solid border-white/10 bg-transparent px-0 text-left text-white last:border-0"
				:disabled="preview"
				@click="open(record, binding)"
			>
				<span class="flex w-full items-center gap-2 text-[0.6875rem] text-white/65">
					<span v-if="!selected" class="truncate text-[#ffe2a3]">{{ binding.title }}</span>
					<span v-if="record.pinned === true">{{ formatMessage(messages.pinned) }}</span>
					<span class="ml-auto">{{ recordDate(record) }}</span>
				</span>
				<span class="flex w-full items-center justify-between gap-2 text-sm font-semibold">
					<span class="truncate group-hover:underline" :title="ymclRecordTitle(record)">
						{{ ymclRecordTitle(record) || formatMessage(messages.untitled) }}
					</span>
					<ArrowUpRightIcon v-if="!preview" class="h-4 w-4 shrink-0 text-white/50" />
				</span>
				<span v-if="height / pageSize >= 68 && ymclRecordSummary(record)" class="w-full truncate text-xs text-white/65">
					{{ ymclRecordSummary(record) }}
				</span>
			</button>
		</section>
		<nav class="mt-1 flex shrink-0 items-center justify-between gap-2 text-xs text-white/75">
			<button type="button" class="focus-tab" :disabled="page <= 1" :aria-label="formatMessage(messages.previous)" @click="page--">
				<ChevronLeftIcon class="h-4 w-4" />
			</button>
			<button v-if="failed.length" type="button" class="focus-tab" :title="formatMessage(messages.error)" @click="reload">
				{{ formatMessage(messages.retry) }}
			</button>
			<span v-else-if="pageItems.length" aria-live="polite" class="tabular-nums">
				{{ total ? `${page} / ${total}` : formatMessage(messages.page, { page }) }}
			</span>
			<button type="button" class="focus-tab" :disabled="items.length <= end" :aria-label="formatMessage(messages.next)" @click="page++">
				<ChevronRightIcon class="h-4 w-4" />
			</button>
		</nav>
		<DomainRecordDetailModal
			ref="detail"
			:record="active?.record ?? null"
			:item-actions="active?.envelope.itemActions"
			:allow="active?.envelope.allow"
			:page-title="active?.title"
			@reload="reload"
		/>
	</aside>
</template>

<style scoped>
.focus-panel {
	box-sizing: border-box;
	height: 28rem;
	padding: clamp(0.65rem, 1.75vh, 1.25rem);
}
.focus-tab {
	@apply rounded-full border border-white/15 bg-transparent px-2 py-1 text-xs text-white/65 transition-colors hover:bg-white/10 disabled:cursor-default disabled:opacity-40;
}
.focus-tab[aria-pressed='true'] {
	@apply bg-white/15 text-white;
}
</style>
