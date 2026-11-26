<script setup lang="ts">
import { ChevronRightIcon } from '@modrinth/assets'
import { defineMessages, useVIntl } from '@modrinth/ui'
import { computed, nextTick, ref } from 'vue'

import DomainRecordDetailModal from '@/components/ymcl/DomainRecordDetailModal.vue'
import { type YmclAction } from '@/helpers/ymcl-actions'
import { ymclRecordSummary, ymclRecordTitle } from '@/helpers/ymcl-envelope'

/**
 * changelog renderer: published changelog entries as a dated list of version and title; each
 * entry opens its full notes in the launcher-side detail modal.
 */
const props = defineProps<{
	envelope: {
		records?: Record<string, unknown>[]
		itemActions?: YmclAction[]
		allow?: string[]
	}
}>()
const emit = defineEmits<{ reload: [] }>()
const { formatMessage } = useVIntl()

const messages = defineMessages({
	empty: { id: 'app.ymcl.renderer.changelog-empty', defaultMessage: 'No changelogs yet' },
	pinned: { id: 'app.ymcl.renderer.changelog-pinned', defaultMessage: 'Pinned' },
	open: { id: 'app.ymcl.renderer.changelog-open', defaultMessage: 'View full changelog: {title}' },
})

const records = computed(() => props.envelope.records ?? [])
const detailModal = ref<InstanceType<typeof DomainRecordDetailModal> | null>(null)
const activeRecord = ref<Record<string, unknown> | null>(null)

function text(value: unknown) {
	return typeof value === 'string' ? value : value === null || value === undefined ? '' : String(value)
}

function headline(record: Record<string, unknown>) {
	const title = ymclRecordTitle(record)
	const version = text(record.version)
	return version && title.startsWith(version + ' ') ? title.slice(version.length + 1) : title
}

function open(record: Record<string, unknown>) {
	activeRecord.value = record
	void nextTick(() => detailModal.value?.show())
}
</script>

<template>
	<ol v-if="records.length" class="m-0 flex list-none flex-col gap-2 p-0">
		<li v-for="record in records" :key="text(record.id) || ymclRecordTitle(record)">
			<button
				type="button"
				class="group flex w-full cursor-pointer items-center gap-4 rounded-xl border border-solid border-surface-4 bg-surface-2 px-4 py-3 text-left transition-colors hover:bg-surface-3 focus-visible:outline focus-visible:outline-2 focus-visible:outline-brand"
				:aria-label="formatMessage(messages.open, { title: ymclRecordTitle(record) })"
				@click="open(record)"
			>
				<span
					v-if="text(record.version)"
					class="shrink-0 rounded-lg bg-brand-highlight px-2.5 py-1 text-sm font-bold tabular-nums text-brand"
					>{{ text(record.version) }}</span
				>
				<span class="flex min-w-0 flex-1 flex-col gap-0.5">
					<span class="flex min-w-0 items-center gap-2">
						<span class="truncate font-semibold text-contrast">{{ headline(record) }}</span>
						<span
							v-if="record.pinned === true"
							class="shrink-0 rounded-full bg-surface-4 px-2 py-0.5 text-xs text-secondary"
							>{{ formatMessage(messages.pinned) }}</span
						>
					</span>
					<span v-if="ymclRecordSummary(record)" class="truncate text-sm text-secondary">{{
						ymclRecordSummary(record)
					}}</span>
				</span>
				<time v-if="text(record.date)" class="shrink-0 text-sm tabular-nums text-secondary">{{
					text(record.date)
				}}</time>
				<ChevronRightIcon
					class="size-4 shrink-0 text-secondary transition-transform group-hover:translate-x-0.5"
				/>
			</button>
		</li>
	</ol>
	<div v-else class="rounded-xl bg-surface-2 p-6 text-center text-sm text-secondary">
		{{ formatMessage(messages.empty) }}
	</div>
	<DomainRecordDetailModal
		ref="detailModal"
		:record="activeRecord"
		:item-actions="envelope.itemActions ?? []"
		:allow="envelope.allow ?? []"
		@reload="emit('reload')"
	/>
</template>
