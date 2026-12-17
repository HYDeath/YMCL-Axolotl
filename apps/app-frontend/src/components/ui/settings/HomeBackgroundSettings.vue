<script setup lang="ts">
import { GaugeIcon, GlobeIcon, ImageIcon, PlayIcon, UndoIcon, UploadIcon } from '@modrinth/assets'
import {
	defineMessages,
	injectNotificationManager,
	NewButton as Button,
	Slider,
	useVIntl,
} from '@modrinth/ui'
import { open } from '@tauri-apps/plugin-dialog'
import { type Component, computed, ref } from 'vue'

import {
	acceptsHomeBackgroundFile,
	DEFAULT_HOME_BACKGROUND,
	HOME_BACKGROUND_IMAGE_EXTENSIONS,
	HOME_BACKGROUND_MAX_BLUR,
	HOME_BACKGROUND_MAX_DIM,
	HOME_BACKGROUND_VIDEO_EXTENSIONS,
	homeBackgroundErrorReason,
	type HomeBackgroundMode,
} from '@/components/ymcl/home/home-background'
import { useHomeBackgroundPreference } from '@/components/ymcl/home/use-home-background'
import { ymcl, ymclErrorMessage } from '@/helpers/ymcl'

import SettingsRow from './SettingsRow.vue'
import SettingsSection from './SettingsSection.vue'

/** Overlay darkness shown when the player has not chosen one; matches the server default. */
const SERVER_DEFAULT_DIM = 35

const { formatMessage } = useVIntl()
const { addNotification } = injectNotificationManager()
const preference = useHomeBackgroundPreference()
const importing = ref<'image' | 'video' | null>(null)
const problem = ref<string | null>(null)

const messages = defineMessages({
	title: { id: 'app.settings.home-background.title', defaultMessage: 'Home background' },
	description: {
		id: 'app.settings.home-background.description',
		defaultMessage:
			'Replace the background the server sends on the home page. Your choice is kept when the server changes its video.',
	},
	modeServer: { id: 'app.settings.home-background.mode.server', defaultMessage: 'Server default' },
	modeImage: { id: 'app.settings.home-background.mode.image', defaultMessage: 'Local image' },
	modeVideo: { id: 'app.settings.home-background.mode.video', defaultMessage: 'Local video' },
	modeStatic: {
		id: 'app.settings.home-background.mode.static',
		defaultMessage: 'Static (performance)',
	},
	formats: {
		id: 'app.settings.home-background.formats',
		defaultMessage:
			'Images: PNG, JPG or WebP up to 20 MB. Videos: MP4 or WebM up to 200 MB. Static mode shows the server posters without playing videos.',
	},
	currentImage: {
		id: 'app.settings.home-background.current-image',
		defaultMessage: 'Image: {name}',
	},
	currentVideo: {
		id: 'app.settings.home-background.current-video',
		defaultMessage: 'Video: {name}',
	},
	importedFile: {
		id: 'app.settings.home-background.imported-file',
		defaultMessage: 'imported file',
	},
	replace: { id: 'app.settings.home-background.replace', defaultMessage: 'Choose another file' },
	importing: { id: 'app.settings.home-background.importing', defaultMessage: 'Importing…' },
	imageFilter: { id: 'app.settings.home-background.image-filter', defaultMessage: 'Images' },
	videoFilter: { id: 'app.settings.home-background.video-filter', defaultMessage: 'Videos' },
	wrongImage: {
		id: 'app.settings.home-background.wrong-image',
		defaultMessage: 'Background images must be PNG, JPG or WebP.',
	},
	wrongVideo: {
		id: 'app.settings.home-background.wrong-video',
		defaultMessage: 'Background videos must be MP4 or WebM.',
	},
	importFailed: {
		id: 'app.settings.home-background.import-failed',
		defaultMessage: 'Could not use this file: {message}',
	},
	imported: {
		id: 'app.settings.home-background.imported',
		defaultMessage: 'Home background updated',
	},
	dim: { id: 'app.settings.home-background.dim', defaultMessage: 'Overlay darkness' },
	dimDescription: {
		id: 'app.settings.home-background.dim-description',
		defaultMessage: 'Darkens the background so text stays readable.',
	},
	dimFollowsServer: {
		id: 'app.settings.home-background.dim-follows-server',
		defaultMessage: 'Follows the server until you move the slider.',
	},
	blur: { id: 'app.settings.home-background.blur', defaultMessage: 'Background blur' },
	blurDescription: {
		id: 'app.settings.home-background.blur-description',
		defaultMessage: 'Optional. Blurs the background behind the home page.',
	},
	reset: { id: 'app.settings.home-background.reset', defaultMessage: 'Restore defaults' },
	resetDescription: {
		id: 'app.settings.home-background.reset-description',
		defaultMessage: 'Go back to the server background and delete imported files.',
	},
})

const modes: { value: HomeBackgroundMode; label: typeof messages.modeServer; icon: Component }[] = [
	{ value: 'server', label: messages.modeServer, icon: GlobeIcon },
	{ value: 'image', label: messages.modeImage, icon: ImageIcon },
	{ value: 'video', label: messages.modeVideo, icon: PlayIcon },
	{ value: 'static', label: messages.modeStatic, icon: GaugeIcon },
]

const currentFile = computed(() => {
	const { mode, image, video, imageLabel, videoLabel } = preference.value
	const fallback = formatMessage(messages.importedFile)
	if (mode === 'image' && image)
		return formatMessage(messages.currentImage, { name: imageLabel || fallback })
	if (mode === 'video' && video)
		return formatMessage(messages.currentVideo, { name: videoLabel || fallback })
	return null
})

const dimModel = computed({
	get: () => preference.value.dim ?? SERVER_DEFAULT_DIM,
	set: (value: number) => {
		preference.value = { ...preference.value, dim: value }
	},
})
const blurModel = computed({
	get: () => preference.value.blur,
	set: (value: number) => {
		preference.value = { ...preference.value, blur: value }
	},
})

function reportProblem(message: string, error?: unknown) {
	if (error !== undefined) console.error('[home background]', error)
	problem.value = message
	addNotification({ type: 'error', title: formatMessage(messages.title), text: message })
}

function reportImportFailure(error: unknown) {
	const reason = homeBackgroundErrorReason(ymclErrorMessage(error))
	reportProblem(formatMessage(messages.importFailed, { message: reason }), error)
}

async function chooseFile(kind: 'image' | 'video') {
	const extensions =
		kind === 'image' ? HOME_BACKGROUND_IMAGE_EXTENSIONS : HOME_BACKGROUND_VIDEO_EXTENSIONS
	let path: string | null
	try {
		const picked: unknown = await open({
			multiple: false,
			filters: [
				{
					name: formatMessage(kind === 'image' ? messages.imageFilter : messages.videoFilter),
					extensions: [...extensions, ...extensions.map((ext) => ext.toUpperCase())],
				},
			],
		})
		path =
			typeof picked === 'string' ? picked : ((picked as { path?: string } | null)?.path ?? null)
	} catch (error) {
		reportImportFailure(error)
		return
	}
	if (!path) return
	problem.value = null
	if (!acceptsHomeBackgroundFile(kind, path)) {
		reportProblem(formatMessage(kind === 'image' ? messages.wrongImage : messages.wrongVideo))
		return
	}
	importing.value = kind
	try {
		const imported = await ymcl.importHomeBackground(path, kind)
		const filename = path.split(/[\\/]/).pop() || null
		preference.value = {
			...preference.value,
			mode: kind,
			...(kind === 'image'
				? { image: imported.name, imageLabel: filename }
				: { video: imported.name, videoLabel: filename }),
		}
		addNotification({ type: 'success', title: formatMessage(messages.imported) })
	} catch (error) {
		reportImportFailure(error)
	} finally {
		importing.value = null
	}
}

function selectMode(mode: HomeBackgroundMode) {
	problem.value = null
	if ((mode === 'image' || mode === 'video') && !preference.value[mode]) {
		void chooseFile(mode)
		return
	}
	preference.value = { ...preference.value, mode }
}

async function restoreDefaults() {
	problem.value = null
	preference.value = { ...DEFAULT_HOME_BACKGROUND }
	try {
		await ymcl.clearHomeBackgrounds()
	} catch (error) {
		console.warn('[home background] could not delete imported files', error)
	}
}
</script>

<template>
	<SettingsSection :title="formatMessage(messages.title)">
		<SettingsRow stacked>
			<template #label>
				<span id="settings-target-home-background-mode" tabindex="-1">
					{{ formatMessage(messages.title) }}
				</span>
			</template>
			<template #description>
				{{ formatMessage(messages.description) }}
				{{ formatMessage(messages.formats) }}
			</template>
			<template #control>
				<div class="flex w-full flex-col gap-3">
					<div
						class="inline-flex w-fit flex-wrap items-center gap-1 rounded-lg border border-solid border-surface-4 bg-surface-3 p-1"
						role="radiogroup"
						:aria-label="formatMessage(messages.title)"
					>
						<Button
							v-for="mode in modes"
							:key="mode.value"
							:type="preference.mode === mode.value ? 'colored-text' : 'quiet'"
							:color="preference.mode === mode.value ? 'brand' : undefined"
							native-type="button"
							role="radio"
							:aria-checked="preference.mode === mode.value"
							:disabled="importing !== null"
							@click="selectMode(mode.value)"
						>
							<component :is="mode.icon" aria-hidden="true" />
							{{ formatMessage(mode.label) }}
						</Button>
					</div>
					<div
						v-if="currentFile || importing"
						class="flex min-w-0 flex-wrap items-center gap-3 text-sm text-secondary"
					>
						<span class="min-w-0 truncate">{{
							importing ? formatMessage(messages.importing) : currentFile
						}}</span>
						<Button
							v-if="!importing && (preference.mode === 'image' || preference.mode === 'video')"
							type="outlined"
							native-type="button"
							@click="chooseFile(preference.mode)"
						>
							<UploadIcon aria-hidden="true" />
							{{ formatMessage(messages.replace) }}
						</Button>
					</div>
					<p v-if="problem" class="m-0 text-sm text-red" role="alert">{{ problem }}</p>
				</div>
			</template>
		</SettingsRow>
		<SettingsRow stacked>
			<template #label>
				<span id="settings-target-home-background-dim" tabindex="-1">
					{{ formatMessage(messages.dim) }}
				</span>
			</template>
			<template #description>
				{{ formatMessage(messages.dimDescription) }}
				<template v-if="preference.dim === null">
					{{ formatMessage(messages.dimFollowsServer) }}
				</template>
			</template>
			<template #control>
				<Slider
					id="home-background-dim"
					v-model="dimModel"
					class="w-full"
					:min="0"
					:max="HOME_BACKGROUND_MAX_DIM"
					:step="1"
					unit="%"
				/>
			</template>
		</SettingsRow>
		<SettingsRow stacked>
			<template #label>
				<span id="settings-target-home-background-blur" tabindex="-1">
					{{ formatMessage(messages.blur) }}
				</span>
			</template>
			<template #description>{{ formatMessage(messages.blurDescription) }}</template>
			<template #control>
				<Slider
					id="home-background-blur"
					v-model="blurModel"
					class="w-full"
					:min="0"
					:max="HOME_BACKGROUND_MAX_BLUR"
					:step="1"
					unit="px"
				/>
			</template>
		</SettingsRow>
		<SettingsRow>
			<template #label>
				<span id="settings-target-home-background-reset" tabindex="-1">
					{{ formatMessage(messages.reset) }}
				</span>
			</template>
			<template #description>{{ formatMessage(messages.resetDescription) }}</template>
			<template #control>
				<Button
					type="outlined"
					native-type="button"
					:disabled="importing !== null"
					@click="restoreDefaults"
				>
					<UndoIcon aria-hidden="true" />
					{{ formatMessage(messages.reset) }}
				</Button>
			</template>
		</SettingsRow>
	</SettingsSection>
</template>
