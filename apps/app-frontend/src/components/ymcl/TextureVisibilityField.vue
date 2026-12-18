<script setup lang="ts">
import { Chips, defineMessages, useVIntl } from '@modrinth/ui'

import type { TextureVisibility } from '@/helpers/domain-wardrobe'

const props = defineProps<{
	/** False while the domain cannot publish textures; only private is offered then. */
	canPublish: boolean
}>()

const visibility = defineModel<TextureVisibility>({ required: true })

const { formatMessage } = useVIntl()

const messages = defineMessages({
	label: {
		id: 'app.skins.domain.visibility.label',
		defaultMessage: 'Who can find it',
	},
	private: {
		id: 'app.skins.domain.visibility.private',
		defaultMessage: 'Private',
	},
	public: {
		id: 'app.skins.domain.visibility.public',
		defaultMessage: 'Public',
	},
	privateHint: {
		id: 'app.skins.domain.visibility.private-hint',
		defaultMessage:
			'Only you can find and use it in the skin library. Other players still see it in game while you wear it.',
	},
	publicHint: {
		id: 'app.skins.domain.visibility.public-hint',
		defaultMessage:
			'Other players can see it in the skin library, add it to their wardrobe and wear it.',
	},
	unavailable: {
		id: 'app.skins.domain.visibility.unavailable',
		defaultMessage: 'This domain does not support public skins yet, so it is saved as private.',
	},
})

function label(item: TextureVisibility): string {
	return formatMessage(item === 'public' ? messages.public : messages.private)
}
</script>

<template>
	<div class="flex flex-col gap-2">
		<span class="text-sm font-semibold text-primary">{{ formatMessage(messages.label) }}</span>
		<Chips
			v-model="visibility"
			:items="['private', 'public'] as TextureVisibility[]"
			:format-label="label"
			:aria-label="formatMessage(messages.label)"
			:disabled-items="props.canPublish ? [] : ['public']"
			:disabled-tooltip="formatMessage(messages.unavailable)"
		/>
		<p class="m-0 text-sm" :class="visibility === 'public' ? 'text-orange' : 'text-secondary'">
			{{ formatMessage(visibility === 'public' ? messages.publicHint : messages.privateHint) }}
		</p>
		<p v-if="!props.canPublish" class="m-0 text-sm text-secondary">
			{{ formatMessage(messages.unavailable) }}
		</p>
	</div>
</template>
