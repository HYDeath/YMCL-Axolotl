<script setup lang="ts">
import { PlusIcon, SpinnerIcon, UploadIcon, XIcon } from '@modrinth/assets'
import {
	ButtonStyled,
	Checkbox,
	Chips,
	commonMessages,
	defineMessages,
	injectNotificationManager,
	NewModal,
	StyledInput,
	useVIntl,
} from '@modrinth/ui'
import SkinPreviewRenderer from '@modrinth/ui/src/components/skin/SkinPreviewRenderer.vue'
import { open } from '@tauri-apps/plugin-dialog'
import { computed, nextTick, ref, useTemplateRef } from 'vue'

import TextureVisibilityField from '@/components/ymcl/TextureVisibilityField.vue'
import {
	findDuplicateTexture,
	resolveTextureKind,
	type TextureDuplicate,
	type TextureKind,
	type TextureVisibility,
} from '@/helpers/domain-wardrobe'
import {
	bytesToBase64,
	checkTextureUpload,
	defaultTextureName,
	MAX_TEXTURE_NAME_LENGTH,
	normalizeTextureName,
	type TextureUploadProblem,
} from '@/helpers/skin-upload-validation'
import { determineModelType, get_dragged_skin_data, normalize_skin_texture } from '@/helpers/skins'
import {
	ymcl,
	type YmclCloset,
	type YmclClosetSkin,
	ymclErrorMessage,
	type YmclLibraryEntry,
} from '@/helpers/ymcl'

export interface TextureUploadResult {
	kind: TextureKind
	item: YmclClosetSkin
	/** The player asked to put it on right away. */
	apply: boolean
	/** The player asked for public, but the site did not store it as public. */
	publishRefused: boolean
}

const props = defineProps<{
	domainId: string
	domainName: string
	profileId: string | null
	profileName?: string
	closet: YmclCloset
	library: YmclLibraryEntry[]
	canPublish: boolean
	/** Data URL of the skin the character wears, shown under a cape preview. */
	wornSkin: string
	wornVariant?: 'SLIM' | 'CLASSIC'
	/** Data URL of the cape the character wears, shown with a skin preview. */
	wornCape?: string
}>()

const emit = defineEmits<{
	(event: 'uploaded', result: TextureUploadResult): void
	(event: 'collect', entry: YmclLibraryEntry): void
}>()

const { formatMessage } = useVIntl()
const { addNotification } = injectNotificationManager()

const messages = defineMessages({
	title: {
		id: 'app.skins.domain.upload.dialog-title',
		defaultMessage: 'Upload to {domain}',
	},
	description: {
		id: 'app.skins.domain.upload.dialog-description',
		defaultMessage: 'Nothing is sent until you confirm. The file is then added to your wardrobe.',
	},
	chooseFile: {
		id: 'app.skins.domain.upload.choose-file',
		defaultMessage: 'Click to choose a PNG file, or drop one here',
	},
	replaceFile: {
		id: 'app.skins.domain.upload.replace-file',
		defaultMessage: '{filename} (click to replace)',
	},
	kindLabel: {
		id: 'app.skins.domain.upload.kind-label',
		defaultMessage: 'Type',
	},
	kindSkin: {
		id: 'app.skins.domain.upload.kind-skin',
		defaultMessage: 'Skin',
	},
	kindCape: {
		id: 'app.skins.domain.upload.kind-cape',
		defaultMessage: 'Cape',
	},
	nameLabel: {
		id: 'app.skins.domain.upload.name-label',
		defaultMessage: 'Name',
	},
	namePlaceholder: {
		id: 'app.skins.domain.upload.name-placeholder-required',
		defaultMessage: 'Give it a name (up to 32 characters)',
	},
	nameRequired: {
		id: 'app.skins.domain.upload.name-required',
		defaultMessage: 'Enter a name.',
	},
	modelLabel: {
		id: 'app.skins.domain.upload.model-label',
		defaultMessage: 'Arm style',
	},
	modelClassic: {
		id: 'app.skins.domain.upload.model-classic',
		defaultMessage: 'Classic',
	},
	modelSlim: {
		id: 'app.skins.domain.upload.model-slim',
		defaultMessage: 'Slim',
	},
	modelDetected: {
		id: 'app.skins.domain.upload.model-detected',
		defaultMessage: 'Detected from the file. Change it if the arms look wrong in the preview.',
	},
	applyLabel: {
		id: 'app.skins.domain.upload.apply-label',
		defaultMessage: 'Put it on {profile} right after uploading',
	},
	proceed: {
		id: 'app.skins.domain.upload.proceed-wardrobe',
		defaultMessage: 'Upload to wardrobe',
	},
	proceedApply: {
		id: 'app.skins.domain.upload.proceed-apply',
		defaultMessage: 'Upload and put on',
	},
	previewEmpty: {
		id: 'app.skins.domain.upload.preview-empty',
		defaultMessage: 'The preview appears here once you choose a file.',
	},
	skinRequirements: {
		id: 'app.skins.domain.upload.skin-requirements',
		defaultMessage: 'PNG Minecraft skins only, 64×64 or 64×32 pixels, up to 200 KB.',
	},
	capeRequirements: {
		id: 'app.skins.domain.upload.cape-requirements',
		defaultMessage: 'PNG Minecraft capes only, such as 64×32 pixels, up to 200 KB.',
	},
	notPng: {
		id: 'app.skins.domain.upload.not-png',
		defaultMessage: 'Wrong file format: only PNG images can be uploaded.',
	},
	tooLarge: {
		id: 'app.skins.domain.upload.too-large',
		defaultMessage: 'The file is too large ({size} KB). The limit is 200 KB.',
	},
	notSkin: {
		id: 'app.skins.domain.upload.not-skin',
		defaultMessage:
			'This is not a Minecraft skin: skins are 64×64 or 64×32 pixels, this image is {width}×{height}.',
	},
	notCape: {
		id: 'app.skins.domain.upload.not-cape',
		defaultMessage:
			'This is not a Minecraft cape: capes are usually 64×32 pixels, this image is {width}×{height}.',
	},
	fileReadFailed: {
		id: 'app.skins.domain.upload.read-failed',
		defaultMessage: 'Could not read the file: {message}',
	},
	pickFailed: {
		id: 'app.skins.domain.upload.pick-failed',
		defaultMessage: 'Could not open the file picker: {message}',
	},
	noProfile: {
		id: 'app.skins.domain.upload.no-profile',
		defaultMessage: 'Choose a character before uploading.',
	},
	noFile: {
		id: 'app.skins.domain.upload.no-file',
		defaultMessage: 'Choose a PNG file first.',
	},
	failedSkin: {
		id: 'app.skins.domain.upload.failed',
		defaultMessage: 'Failed to upload the skin: {message}',
	},
	failedCape: {
		id: 'app.skins.domain.upload.cape-failed',
		defaultMessage: 'Failed to upload the cape: {message}',
	},
	duplicateOwned: {
		id: 'app.skins.domain.upload.duplicate-owned',
		defaultMessage:
			'The same file is already in your wardrobe as "{name}". Uploading it again replaces its name and settings.',
	},
	duplicateLibrary: {
		id: 'app.skins.domain.upload.duplicate-library',
		defaultMessage:
			'The skin library already has this file as "{name}". You can add it without uploading.',
	},
	collectInstead: {
		id: 'app.skins.domain.collect-button',
		defaultMessage: 'Add to wardrobe',
	},
})

const modal = useTemplateRef<InstanceType<typeof NewModal>>('modal')
const isOpen = ref(false)
const kind = ref<TextureKind>('skin')
const model = ref<'classic' | 'slim'>('classic')
const name = ref('')
const visibility = ref<TextureVisibility>('private')
const apply = ref(true)
const file = ref<{ bytes: Uint8Array; filename: string } | null>(null)
/** The untouched file, which is what gets uploaded. */
const original = ref<string | null>(null)
/** The same texture in the layout the 3D preview expects. */
const preview = ref<string | null>(null)
const duplicate = ref<TextureDuplicate | null>(null)
const error = ref<string | null>(null)
const uploading = ref(false)
/** The last suggested name, replaced on the next pick unless the player edited it. */
let suggestedName = ''
/** Bumped on every pick and on close, so a slower earlier file cannot overwrite a later one. */
let preparation = 0

const isCape = computed(() => kind.value === 'cape')
const previewSkin = computed(() => (isCape.value ? props.wornSkin : (preview.value ?? '')))
const previewCape = computed(() => (isCape.value ? (preview.value ?? undefined) : props.wornCape))
const previewVariant = computed(() => {
	if (isCape.value) return props.wornVariant
	return model.value === 'slim' ? 'SLIM' : 'CLASSIC'
})

function kindLabel(item: TextureKind): string {
	return formatMessage(item === 'cape' ? messages.kindCape : messages.kindSkin)
}

function modelLabel(item: 'classic' | 'slim'): string {
	return formatMessage(item === 'slim' ? messages.modelSlim : messages.modelClassic)
}

function show(initialKind: TextureKind) {
	preparation++
	kind.value = initialKind
	model.value = 'classic'
	name.value = ''
	suggestedName = ''
	visibility.value = 'private'
	apply.value = true
	file.value = null
	original.value = null
	preview.value = null
	duplicate.value = null
	error.value = null
	isOpen.value = true
	modal.value?.show()
}

function onHide() {
	preparation++
	isOpen.value = false
}

function problemMessage(problem: TextureUploadProblem): string {
	if (problem.kind === 'not-png') return formatMessage(messages.notPng)
	if (problem.kind === 'too-large')
		return formatMessage(messages.tooLarge, { size: Math.ceil(problem.bytes / 1024) })
	return formatMessage(isCape.value ? messages.notCape : messages.notSkin, {
		width: problem.width,
		height: problem.height,
	})
}

/** Shows a problem in the dialog and as a notification, so it is never silent. */
function reportError(message: string, cause?: unknown) {
	if (cause !== undefined) console.error('[skin upload]', cause)
	error.value = message
	addNotification({
		type: 'error',
		title: formatMessage(messages.title, { domain: props.domainName }),
		text: message,
	})
}

/**
 * Picks the file with the native dialog and reads it through the launcher's
 * skin reader; the webview file input does not open in the desktop app and
 * the webview fs scope does not cover arbitrary user folders.
 */
async function openFileBrowser() {
	if (uploading.value) return
	let path: string | null
	try {
		const picked: unknown = await open({
			multiple: false,
			filters: [{ name: 'PNG', extensions: ['png', 'PNG'] }],
		})
		path =
			typeof picked === 'string' ? picked : ((picked as { path?: string } | null)?.path ?? null)
	} catch (cause) {
		reportError(formatMessage(messages.pickFailed, { message: ymclErrorMessage(cause) }), cause)
		return
	}
	if (path) await loadFile(path)
}

function clearFile() {
	file.value = null
	original.value = null
	preview.value = null
	duplicate.value = null
}

async function loadFile(path: string) {
	const attempt = ++preparation
	const filename = path.split(/[\\/]/).pop() || ''
	if (!filename.toLowerCase().endsWith('.png')) {
		clearFile()
		reportError(formatMessage(messages.notPng))
		return
	}
	let bytes: Uint8Array
	try {
		bytes = await get_dragged_skin_data(path)
	} catch (cause) {
		if (attempt !== preparation) return
		clearFile()
		reportError(formatMessage(messages.fileReadFailed, { message: ymclErrorMessage(cause) }), cause)
		return
	}
	if (attempt !== preparation) return
	const resolved = resolveTextureKind(bytes, kind.value)
	kind.value = resolved.kind
	if (resolved.problem) {
		clearFile()
		reportError(problemMessage(resolved.problem))
		return
	}
	file.value = { bytes, filename }
	await prepare()
}

function changeKind(next: TextureKind | null | undefined) {
	if (!next || next === kind.value || uploading.value) return
	kind.value = next
	error.value = null
	if (!file.value) return
	const problem = checkTextureUpload(file.value.bytes, next)
	if (problem) {
		clearFile()
		reportError(problemMessage(problem))
		return
	}
	void prepare()
}

/** Builds the preview, the suggested name and the duplicate notice for the chosen file. */
async function prepare() {
	const picked = file.value
	if (!picked) return
	const attempt = ++preparation
	const pickedKind = kind.value
	error.value = null
	duplicate.value = null
	original.value = null
	preview.value = null
	if (!name.value.trim() || name.value === suggestedName) {
		const taken = [...props.closet.skins, ...props.closet.capes].map((item) => item.name ?? '')
		suggestedName = defaultTextureName(picked.filename, pickedKind, taken)
		name.value = suggestedName
	}
	try {
		const source = `data:image/png;base64,${bytesToBase64(picked.bytes)}`
		let shown = source
		let detected = model.value
		if (pickedKind === 'skin') {
			const normalized = await normalize_skin_texture(source)
			shown = `data:image/png;base64,${bytesToBase64(normalized)}`
			detected = (await determineModelType(shown)) === 'SLIM' ? 'slim' : 'classic'
		}
		// Earlier launcher versions uploaded the converted skin, so both forms are looked up.
		const hashes = await Promise.all(
			[...new Set([source, shown])].map((data) => ymcl.skinTextureHash(data)),
		)
		if (attempt !== preparation) return
		original.value = source
		preview.value = shown
		model.value = detected
		duplicate.value = findDuplicateTexture(hashes, props.closet, props.library)
	} catch (cause) {
		if (attempt !== preparation) return
		clearFile()
		reportError(formatMessage(messages.fileReadFailed, { message: ymclErrorMessage(cause) }), cause)
	}
}

/** Takes a file dropped onto the page, opening the dialog when it is closed. */
async function acceptDroppedFile(path: string, initialKind: TextureKind) {
	if (uploading.value) return
	if (!isOpen.value) show(initialKind)
	await loadFile(path)
}

function collectDuplicate() {
	if (duplicate.value?.place !== 'library') return
	emit('collect', duplicate.value.entry)
	modal.value?.hide()
}

async function confirm() {
	if (uploading.value) return
	if (!props.profileId) {
		reportError(formatMessage(messages.noProfile))
		return
	}
	if (!original.value || !file.value) {
		reportError(formatMessage(messages.noFile))
		return
	}
	const finalName = normalizeTextureName(name.value)
	if (!finalName) {
		reportError(formatMessage(messages.nameRequired))
		return
	}
	const uploadKind = kind.value
	const isPublic = props.canPublish && visibility.value === 'public'
	const { filename } = file.value
	uploading.value = true
	error.value = null
	try {
		const item =
			uploadKind === 'cape'
				? (
						await ymcl.capeUpload(
							props.domainId,
							props.profileId,
							original.value,
							filename,
							finalName,
							isPublic,
						)
					).cape
				: (
						await ymcl.skinUpload(
							props.domainId,
							props.profileId,
							original.value,
							model.value,
							filename,
							finalName,
							isPublic,
						)
					).skin
		uploading.value = false
		// The modal refuses to close until `disable-close` has been re-rendered.
		await nextTick()
		modal.value?.hide()
		emit('uploaded', {
			kind: uploadKind,
			item,
			apply: apply.value,
			publishRefused: isPublic && item.public !== true,
		})
	} catch (cause) {
		reportError(
			formatMessage(uploadKind === 'cape' ? messages.failedCape : messages.failedSkin, {
				message: ymclErrorMessage(cause),
			}),
			cause,
		)
	} finally {
		uploading.value = false
	}
}

defineExpose({ show, acceptDroppedFile })
</script>

<template>
	<NewModal
		ref="modal"
		:header="formatMessage(messages.title, { domain: props.domainName })"
		:on-hide="onHide"
		:disable-close="uploading"
		width="min(46rem, calc(95vw - 10rem))"
	>
		<div class="flex flex-col gap-6 md:flex-row">
			<div
				class="flex h-[22rem] w-full shrink-0 items-center justify-center rounded-2xl bg-surface-2 p-2 md:w-[15rem]"
			>
				<SkinPreviewRenderer
					v-if="preview && previewSkin"
					:texture-src="previewSkin"
					:cape-src="previewCape"
					:variant="previewVariant"
					framing="modal"
					:initial-rotation="isCape ? Math.PI * 1.15 : Math.PI / 8"
					class="h-full w-full"
				/>
				<img
					v-else-if="preview"
					:src="preview"
					:alt="name"
					class="max-h-full w-full object-contain [image-rendering:pixelated]"
				/>
				<p v-else class="m-0 px-4 text-center text-sm text-secondary">
					{{ formatMessage(messages.previewEmpty) }}
				</p>
			</div>

			<div class="flex min-w-0 flex-1 flex-col gap-4">
				<p class="m-0 text-sm text-secondary">{{ formatMessage(messages.description) }}</p>
				<div class="flex flex-col gap-2">
					<button
						type="button"
						class="flex w-full cursor-pointer items-center justify-center gap-2 rounded-xl border-2 border-dashed border-surface-5 bg-transparent p-4 text-primary"
						:disabled="uploading"
						@click="openFileBrowser"
					>
						<UploadIcon class="size-5 shrink-0" />
						<span class="min-w-0 truncate">
							{{
								file
									? formatMessage(messages.replaceFile, { filename: file.filename })
									: formatMessage(messages.chooseFile)
							}}
						</span>
					</button>
					<p class="m-0 text-sm text-secondary">
						{{ formatMessage(isCape ? messages.capeRequirements : messages.skinRequirements) }}
					</p>
					<p v-if="error" role="alert" class="m-0 text-sm text-red">{{ error }}</p>
					<div v-if="duplicate" role="status" class="flex flex-col items-start gap-2">
						<p class="m-0 text-sm text-orange">
							{{
								duplicate.place === 'wardrobe'
									? formatMessage(messages.duplicateOwned, { name: duplicate.name })
									: formatMessage(messages.duplicateLibrary, { name: duplicate.entry.name ?? '' })
							}}
						</p>
						<ButtonStyled v-if="duplicate.place === 'library'" size="small">
							<button :disabled="uploading" @click="collectDuplicate">
								<PlusIcon />
								{{ formatMessage(messages.collectInstead) }}
							</button>
						</ButtonStyled>
					</div>
				</div>

				<div class="flex flex-col gap-2">
					<label class="text-sm font-semibold text-primary" for="domain-texture-name">
						{{ formatMessage(messages.nameLabel) }}
					</label>
					<StyledInput
						id="domain-texture-name"
						v-model="name"
						:maxlength="MAX_TEXTURE_NAME_LENGTH"
						:placeholder="formatMessage(messages.namePlaceholder)"
						:disabled="uploading"
						wrapper-class="w-full"
					/>
				</div>

				<div class="flex flex-wrap gap-x-8 gap-y-4">
					<div class="flex flex-col gap-2">
						<span class="text-sm font-semibold text-primary">
							{{ formatMessage(messages.kindLabel) }}
						</span>
						<Chips
							:model-value="kind"
							:items="['skin', 'cape'] as TextureKind[]"
							:format-label="kindLabel"
							:aria-label="formatMessage(messages.kindLabel)"
							@update:model-value="changeKind"
						/>
					</div>
					<div v-if="!isCape" class="flex flex-col gap-2">
						<span class="text-sm font-semibold text-primary">
							{{ formatMessage(messages.modelLabel) }}
						</span>
						<Chips
							v-model="model"
							:items="['classic', 'slim'] as ('classic' | 'slim')[]"
							:format-label="modelLabel"
							:aria-label="formatMessage(messages.modelLabel)"
						/>
					</div>
				</div>
				<p v-if="!isCape && preview" class="m-0 text-sm text-secondary">
					{{ formatMessage(messages.modelDetected) }}
				</p>

				<TextureVisibilityField v-model="visibility" :can-publish="props.canPublish" />

				<Checkbox
					v-if="props.profileName"
					v-model="apply"
					:label="formatMessage(messages.applyLabel, { profile: props.profileName })"
				/>
			</div>
		</div>

		<template #actions>
			<div class="flex justify-end gap-2">
				<ButtonStyled type="outlined">
					<button :disabled="uploading" @click="modal?.hide()">
						<XIcon />
						{{ formatMessage(commonMessages.cancelButton) }}
					</button>
				</ButtonStyled>
				<ButtonStyled color="brand">
					<button :disabled="uploading" @click="confirm">
						<SpinnerIcon v-if="uploading" class="animate-spin" />
						<UploadIcon v-else />
						{{
							formatMessage(apply && props.profileName ? messages.proceedApply : messages.proceed)
						}}
					</button>
				</ButtonStyled>
			</div>
		</template>
	</NewModal>
</template>
