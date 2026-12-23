<script setup lang="ts">
import { CheckIcon, CopyIcon, ExternalIcon, RefreshCwIcon, SpinnerIcon } from '@modrinth/assets'
import { ButtonStyled, defineMessages, NewModal, useVIntl } from '@modrinth/ui'
import { openUrl } from '@tauri-apps/plugin-opener'
import { computed, onUnmounted, ref } from 'vue'

import { useDeviceLogin } from '@/composables/use-device-login'
import { useDialogVisibility } from '@/composables/use-dialog-visibility'
import { cancel_device_login, device_login } from '@/helpers/auth'
import { handleSevereError } from '@/store/error.js'

type MinecraftCredential = {
	account_id: string
	account_type: 'microsoft'
	profile: {
		id: string
		name: string
	}
}

/** Why the sign-in continues with a code instead of the browser. */
export type DeviceLoginReason = 'requested' | 'browser_rejected' | 'browser_rejected_before'

const emit = defineEmits<{
	complete: [credentials: MinecraftCredential]
	useBrowser: []
}>()

const { formatMessage } = useVIntl()
const modal = ref<InstanceType<typeof NewModal> | null>(null)
const dialog = useDialogVisibility({
	show: () => modal.value?.show(),
	hide: () => void modal.value?.hide(),
})
const reason = ref<DeviceLoginReason>('requested')
const { phase, failure, code, copied, start, cancel, copyCode, openVerification } =
	useDeviceLogin<MinecraftCredential>({
		signIn: device_login,
		cancel: cancel_device_login,
		copy: (text) => navigator.clipboard.writeText(text),
		open: openUrl,
		dismiss: dialog.hide,
	})

const messages = defineMessages({
	title: { id: 'minecraft-login.title', defaultMessage: 'Sign in to Minecraft' },
	browserRejected: {
		id: 'minecraft-login.browser-rejected',
		defaultMessage:
			'Microsoft did not accept this browser sign-in, so please use a code. The next sign-in goes straight to the code.',
	},
	browserRejectedBefore: {
		id: 'minecraft-login.browser-rejected-before',
		defaultMessage: 'The last browser sign-in was not accepted, so this one uses a code.',
	},
	deviceStarting: {
		id: 'minecraft-login.device-starting',
		defaultMessage: 'Requesting a device code...',
	},
	deviceDescription: {
		id: 'minecraft-login.device-description',
		defaultMessage: 'Open the page below, then paste this code to sign in.',
	},
	deviceWaiting: {
		id: 'minecraft-login.device-waiting',
		defaultMessage: 'Waiting for you to confirm on the web page…',
	},
	deviceCopied: {
		id: 'minecraft-login.device-copied',
		defaultMessage: 'Code copied, just paste it',
	},
	deviceCopyFailed: {
		id: 'minecraft-login.device-copy-failed',
		defaultMessage: 'The code could not be copied. Select it above and copy it yourself.',
	},
	deviceCopy: { id: 'minecraft-login.device-copy', defaultMessage: 'Copy code' },
	deviceFinishing: {
		id: 'minecraft-login.device-finishing',
		defaultMessage: 'Finishing sign-in…',
	},
	deviceFinishingDescription: {
		id: 'minecraft-login.device-finishing-description',
		defaultMessage: 'Microsoft has confirmed it. Reading your game account, please wait a moment.',
	},
	deviceExpired: {
		id: 'minecraft-login.device-expired',
		defaultMessage: 'This device code expired. Start again to receive a new code.',
	},
	deviceDeclined: {
		id: 'minecraft-login.device-declined',
		defaultMessage: 'The sign-in was declined on the web page.',
	},
	deviceError: {
		id: 'minecraft-login.device-error',
		defaultMessage:
			'The sign-in could not be completed. Try again, and check your network if it keeps failing.',
	},
	deviceRestart: { id: 'minecraft-login.device-restart', defaultMessage: 'Get a new code' },
	openVerification: {
		id: 'minecraft-login.open-verification',
		defaultMessage: 'Open verification page',
	},
	browserLogin: { id: 'minecraft-login.browser', defaultMessage: 'Use browser login' },
})

const notice = computed(() => {
	if (reason.value === 'browser_rejected') return formatMessage(messages.browserRejected)
	if (reason.value === 'browser_rejected_before')
		return formatMessage(messages.browserRejectedBefore)
	return null
})

const failureText = computed(() => {
	switch (failure.value) {
		case 'expired':
			return formatMessage(messages.deviceExpired)
		case 'declined':
			return formatMessage(messages.deviceDeclined)
		default:
			return formatMessage(messages.deviceError)
	}
})

function onHide() {
	dialog.onHide()
	void cancel()
}

async function signIn() {
	try {
		const credentials = await start()
		if (credentials) emit('complete', credentials)
	} catch (error) {
		handleSevereError(error)
	}
}

async function showDeviceLogin(why: DeviceLoginReason = 'requested') {
	await cancel()
	await dialog.show()
	reason.value = why
	void signIn()
}

async function openPage() {
	try {
		await openVerification()
	} catch (error) {
		handleSevereError(error)
	}
}

function switchToBrowser() {
	dialog.hide()
	emit('useBrowser')
}

onUnmounted(cancel)

defineExpose({ showDeviceLogin })
</script>

<template>
	<NewModal
		ref="modal"
		:header="formatMessage(messages.title)"
		:on-hide="onHide"
		:on-after-hide="dialog.onAfterHide"
	>
		<div class="flex w-[24rem] max-w-full flex-col gap-4">
			<div v-if="phase === 'finishing'" class="flex flex-col gap-2 py-4 text-center" role="status">
				<span class="flex items-center justify-center gap-2 text-lg font-semibold text-contrast">
					<SpinnerIcon class="size-5 shrink-0 animate-spin" />
					{{ formatMessage(messages.deviceFinishing) }}
				</span>
				<span class="text-sm text-secondary">
					{{ formatMessage(messages.deviceFinishingDescription) }}
				</span>
			</div>
			<template v-else>
				<p v-if="notice" class="m-0 text-sm text-orange">{{ notice }}</p>
				<template v-if="phase === 'failed'">
					<p class="m-0 text-red" role="alert">{{ failureText }}</p>
					<ButtonStyled color="brand">
						<button @click="signIn()">
							<RefreshCwIcon />
							{{ formatMessage(messages.deviceRestart) }}
						</button>
					</ButtonStyled>
				</template>
				<template v-else-if="code">
					<p class="m-0 text-secondary">{{ formatMessage(messages.deviceDescription) }}</p>
					<div
						class="flex items-center gap-2 rounded-xl border border-solid border-surface-5 bg-surface-2 px-4 py-3"
					>
						<code
							class="min-w-0 flex-1 select-all bg-transparent text-center text-xl font-bold tracking-[0.18em] text-contrast"
							>{{ code.user_code }}</code
						>
						<button
							v-tooltip="formatMessage(messages.deviceCopy)"
							type="button"
							class="button-base flex cursor-pointer border-0 bg-transparent p-1.5 text-secondary hover:text-brand"
							:aria-label="formatMessage(messages.deviceCopy)"
							@click="copyCode()"
						>
							<CopyIcon />
						</button>
					</div>
					<p
						v-if="copied !== null"
						class="m-0 flex items-center gap-1.5 text-sm font-semibold"
						:class="copied ? 'text-green' : 'text-orange'"
						role="status"
					>
						<CheckIcon v-if="copied" class="shrink-0" />
						{{ formatMessage(copied ? messages.deviceCopied : messages.deviceCopyFailed) }}
					</p>
					<ButtonStyled color="brand">
						<button @click="openPage()">
							<ExternalIcon />
							{{ formatMessage(messages.openVerification) }}
						</button>
					</ButtonStyled>
					<span class="flex items-center gap-2 text-sm text-secondary" role="status">
						<SpinnerIcon class="shrink-0 animate-spin" />
						{{ formatMessage(messages.deviceWaiting) }}
					</span>
				</template>
				<span v-else class="flex items-center gap-2 text-secondary" role="status">
					<SpinnerIcon class="shrink-0 animate-spin" />
					{{ formatMessage(messages.deviceStarting) }}
				</span>
				<button
					type="button"
					class="cursor-pointer self-start border-0 bg-transparent p-0 text-sm text-brand underline"
					@click="switchToBrowser()"
				>
					{{ formatMessage(messages.browserLogin) }}
				</button>
			</template>
		</div>
	</NewModal>
</template>
