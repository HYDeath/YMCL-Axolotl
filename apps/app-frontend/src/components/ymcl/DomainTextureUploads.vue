<script setup lang="ts">
import {
	EditIcon,
	GlobeIcon,
	LockIcon,
	PlusIcon,
	SaveIcon,
	SpinnerIcon,
	TrashIcon,
} from '@modrinth/assets'
import {
	ButtonStyled,
	commonMessages,
	ConfirmModal,
	defineMessages,
	injectNotificationManager,
	NewModal,
	StyledInput,
	useVIntl,
} from '@modrinth/ui'
import { ref, useTemplateRef } from 'vue'

import DomainCapeThumb from '@/components/ymcl/DomainCapeThumb.vue'
import TextureVisibilityField from '@/components/ymcl/TextureVisibilityField.vue'
import { isCapeEntry, type TextureVisibility } from '@/helpers/domain-wardrobe'
import { MAX_TEXTURE_NAME_LENGTH, normalizeTextureName } from '@/helpers/skin-upload-validation'
import { ymcl, ymclErrorMessage, type YmclUploadedTexture } from '@/helpers/ymcl'

const props = defineProps<{
	domainId: string
	uploads: YmclUploadedTexture[]
	loading: boolean
	canPublish: boolean
	/** Baked skin renders and cape textures, keyed by hash. */
	skinPreviews: Map<string, string>
	capeTextures: Map<string, string>
	collectingId: string | null
}>()

const emit = defineEmits<{
	(event: 'changed'): void
	(event: 'collect', upload: YmclUploadedTexture): void
}>()

const { formatMessage } = useVIntl()
const { addNotification } = injectNotificationManager()

const messages = defineMessages({
	empty: {
		id: 'app.skins.domain.uploads.empty',
		defaultMessage: 'You have not uploaded anything yet.',
	},
	details: {
		id: 'app.skins.domain.uploads.details',
		defaultMessage:
			'{kind, select, cape {Cape} slim {Slim skin} other {Classic skin}} · {uses, plural, =0 {not worn by anyone} one {worn by # character} other {worn by # characters}}',
	},
	publicBadge: {
		id: 'app.skins.domain.visibility.public',
		defaultMessage: 'Public',
	},
	privateBadge: {
		id: 'app.skins.domain.visibility.private',
		defaultMessage: 'Private',
	},
	collect: {
		id: 'app.skins.domain.collect-button',
		defaultMessage: 'Add to wardrobe',
	},
	editTitle: {
		id: 'app.skins.domain.uploads.edit-title',
		defaultMessage: 'Edit upload',
	},
	nameLabel: {
		id: 'app.skins.domain.upload.name-label',
		defaultMessage: 'Name',
	},
	nameRequired: {
		id: 'app.skins.domain.upload.name-required',
		defaultMessage: 'Enter a name.',
	},
	saved: {
		id: 'app.skins.domain.uploads.saved',
		defaultMessage: 'Upload updated.',
	},
	saveFailed: {
		id: 'app.skins.domain.uploads.save-failed',
		defaultMessage: 'Failed to save: {message}',
	},
	deleteTitle: {
		id: 'app.skins.domain.uploads.delete-title',
		defaultMessage: 'Delete "{name}"?',
	},
	deleteDescription: {
		id: 'app.skins.domain.uploads.delete-description',
		defaultMessage:
			'It is deleted from the skin library, your wardrobe and your characters, and cannot be restored. If other players use it, it is only taken out of the library and they keep it.',
	},
	deleted: {
		id: 'app.skins.domain.uploads.deleted',
		defaultMessage: 'Upload deleted.',
	},
	unpublished: {
		id: 'app.skins.domain.uploads.unpublished',
		defaultMessage:
			'Other players still use it, so it was taken out of the library and your wardrobe instead.',
	},
	deleteFailed: {
		id: 'app.skins.domain.uploads.delete-failed',
		defaultMessage: 'Failed to delete: {message}',
	},
})

const editModal = useTemplateRef<InstanceType<typeof NewModal>>('editModal')
const deleteModal = useTemplateRef<InstanceType<typeof ConfirmModal>>('deleteModal')
const target = ref<YmclUploadedTexture | null>(null)
const editName = ref('')
const editVisibility = ref<TextureVisibility>('private')
const editError = ref<string | null>(null)
const busy = ref(false)

function displayName(upload: YmclUploadedTexture): string {
	return upload.name || upload.hash
}

function detailKind(upload: YmclUploadedTexture): string {
	if (isCapeEntry(upload)) return 'cape'
	return upload.variant === 'SLIM' ? 'slim' : 'classic'
}

function openEdit(upload: YmclUploadedTexture) {
	target.value = upload
	editName.value = upload.name ?? ''
	editVisibility.value = upload.public ? 'public' : 'private'
	editError.value = null
	editModal.value?.show()
}

async function saveEdit() {
	const upload = target.value
	if (!upload || busy.value) return
	const name = normalizeTextureName(editName.value)
	if (!name) {
		editError.value = formatMessage(messages.nameRequired)
		return
	}
	busy.value = true
	editError.value = null
	try {
		await ymcl.skinUploadUpdate(
			props.domainId,
			upload.hash,
			name,
			props.canPublish && editVisibility.value === 'public',
		)
		addNotification({ type: 'success', title: formatMessage(messages.saved) })
		editModal.value?.hide()
		emit('changed')
	} catch (error) {
		console.error('[skin uploads]', error)
		editError.value = formatMessage(messages.saveFailed, { message: ymclErrorMessage(error) })
	} finally {
		busy.value = false
	}
}

function openDelete(upload: YmclUploadedTexture) {
	target.value = upload
	deleteModal.value?.show()
}

async function confirmDelete() {
	const upload = target.value
	if (!upload || busy.value) return
	busy.value = true
	try {
		const result = await ymcl.skinUploadDelete(props.domainId, upload.hash)
		addNotification({
			type: 'success',
			title: formatMessage(result.deleted ? messages.deleted : messages.unpublished),
		})
		emit('changed')
	} catch (error) {
		console.error('[skin uploads]', error)
		addNotification({
			type: 'error',
			title: formatMessage(messages.deleteFailed, { message: ymclErrorMessage(error) }),
		})
	} finally {
		busy.value = false
	}
}
</script>

<template>
	<div>
		<div v-if="props.loading && props.uploads.length === 0" class="flex justify-center p-6">
			<SpinnerIcon class="size-6 animate-spin text-secondary" />
		</div>
		<div
			v-else-if="props.uploads.length === 0"
			class="rounded-xl bg-surface-2 p-6 text-center text-secondary"
		>
			{{ formatMessage(messages.empty) }}
		</div>
		<ul v-else class="m-0 flex list-none flex-col gap-3 p-0">
			<li
				v-for="upload in props.uploads"
				:key="upload.hash"
				class="flex flex-wrap items-center gap-4 rounded-2xl bg-surface-2 p-3"
			>
				<div class="relative h-20 w-16 shrink-0 overflow-hidden rounded-xl bg-surface-3">
					<DomainCapeThumb
						v-if="isCapeEntry(upload) && props.capeTextures.get(upload.hash)"
						:src="props.capeTextures.get(upload.hash)!"
						:alt="displayName(upload)"
					/>
					<img
						v-else-if="props.skinPreviews.get(upload.hash)"
						:src="props.skinPreviews.get(upload.hash)"
						:alt="displayName(upload)"
						class="h-full w-full object-contain p-1"
					/>
				</div>
				<div class="flex min-w-32 flex-1 flex-col gap-1">
					<span class="truncate font-semibold text-contrast">{{ displayName(upload) }}</span>
					<span class="text-sm text-secondary">
						{{ formatMessage(messages.details, { kind: detailKind(upload), uses: upload.uses }) }}
					</span>
					<span
						class="flex items-center gap-1 text-sm"
						:class="upload.public ? 'text-orange' : 'text-secondary'"
					>
						<GlobeIcon v-if="upload.public" class="size-4" />
						<LockIcon v-else class="size-4" />
						{{ formatMessage(upload.public ? messages.publicBadge : messages.privateBadge) }}
					</span>
				</div>
				<div class="flex flex-wrap gap-2">
					<ButtonStyled>
						<button
							:disabled="props.collectingId !== null || busy"
							@click="emit('collect', upload)"
						>
							<SpinnerIcon v-if="props.collectingId === upload.hash" class="animate-spin" />
							<PlusIcon v-else />
							{{ formatMessage(messages.collect) }}
						</button>
					</ButtonStyled>
					<ButtonStyled>
						<button :disabled="busy" @click="openEdit(upload)">
							<EditIcon />
							{{ formatMessage(commonMessages.editButton) }}
						</button>
					</ButtonStyled>
					<ButtonStyled color="red">
						<button :disabled="busy" @click="openDelete(upload)">
							<TrashIcon />
							{{ formatMessage(commonMessages.deleteLabel) }}
						</button>
					</ButtonStyled>
				</div>
			</li>
		</ul>

		<NewModal
			ref="editModal"
			:header="formatMessage(messages.editTitle)"
			width="min(28rem, calc(95vw - 10rem))"
		>
			<form class="flex flex-col gap-4" @submit.prevent="saveEdit">
				<div class="flex flex-col gap-2">
					<label class="text-sm font-semibold text-primary" for="domain-upload-name">
						{{ formatMessage(messages.nameLabel) }}
					</label>
					<StyledInput
						id="domain-upload-name"
						v-model="editName"
						:maxlength="MAX_TEXTURE_NAME_LENGTH"
						wrapper-class="w-full"
					/>
				</div>
				<TextureVisibilityField v-model="editVisibility" :can-publish="props.canPublish" />
				<p v-if="editError" role="alert" class="m-0 text-sm text-red">{{ editError }}</p>
				<ButtonStyled color="brand">
					<button type="submit" :disabled="busy">
						<SpinnerIcon v-if="busy" class="animate-spin" />
						<SaveIcon v-else />
						{{ formatMessage(commonMessages.saveButton) }}
					</button>
				</ButtonStyled>
			</form>
		</NewModal>
		<ConfirmModal
			ref="deleteModal"
			:title="formatMessage(messages.deleteTitle, { name: target ? displayName(target) : '' })"
			:description="formatMessage(messages.deleteDescription)"
			:proceed-label="formatMessage(commonMessages.deleteLabel)"
			@proceed="confirmDelete"
		/>
	</div>
</template>
