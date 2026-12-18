<script setup lang="ts">
import { ChevronDownIcon, LogInIcon, LogOutIcon, SpinnerIcon, UsersIcon } from '@modrinth/assets'
import { Avatar, defineMessages, useVIntl } from '@modrinth/ui'
import { computed, inject, type Ref, ref } from 'vue'

import type AccountsCard from '@/components/ui/AccountsCard.vue'
import { useYmclStore } from '@/store/ymcl'

const accountsCard = inject<Ref<InstanceType<typeof AccountsCard> | null>>(
	'accountsCard',
	ref(null),
)
const store = useYmclStore()
const { formatMessage } = useVIntl()
const profile = computed(() => accountsCard.value?.selectedProfile)
const signedIn = computed(() => store.session?.domain_id === store.activeDomainId)
const messages = defineMessages({
	qqLogin: { id: 'app.ymcl.landing.qq-login', defaultMessage: 'Sign in with QQ' },
	manage: { id: 'minecraft-account.panel.manage', defaultMessage: 'Switch or manage accounts' },
	otherSignIn: {
		id: 'minecraft-account.panel.other-sign-in',
		defaultMessage: 'Microsoft sign-in and accounts',
	},
	notSignedIn: { id: 'minecraft-account.not-signed-in', defaultMessage: 'Not signed in' },
	signOut: { id: 'minecraft-account.sign-out', defaultMessage: 'Sign out' },
})

function signIn() {
	if (accountsCard.value) accountsCard.value.showDomainLogin()
	else store.requireLogin(true)
}
</script>

<template>
	<div
		v-if="store.loginRequired && store.isLauncherSite"
		class="flex max-w-full flex-col items-stretch gap-2"
	>
		<button
			type="button"
			class="guest-login"
			:disabled="store.loggingIn || accountsCard?.loginDisabled"
			@click="signIn"
		>
			<LogInIcon class="size-5" />
			{{ formatMessage(messages.qqLogin) }}
		</button>
		<button
			v-if="accountsCard"
			type="button"
			class="flex cursor-pointer items-center justify-center gap-2 rounded-xl border border-solid border-white/15 bg-black/40 px-3 py-2.5 text-sm text-white transition-colors hover:bg-white/15"
			@click="accountsCard.showAccountPanel()"
		>
			<UsersIcon class="size-4" />
			{{ formatMessage(messages.otherSignIn) }}
		</button>
	</div>
	<div v-else-if="accountsCard" class="flex max-w-full items-stretch gap-2">
		<button
			type="button"
			class="flex min-w-0 flex-1 items-center gap-3 rounded-xl border border-solid border-white/15 bg-black/20 px-3 py-2.5 text-left text-white transition-colors hover:bg-white/15"
			@click="accountsCard.showAccountPanel()"
		>
			<Avatar
				v-if="profile"
				:src="profile.avatarUrl"
				size="36px"
				pixelated
				:unframed-natural-width="72"
			/>
			<UsersIcon v-else class="size-8 shrink-0 text-white/70" />
			<span class="flex min-w-0 flex-1 flex-col gap-1">
				<span class="flex min-w-0 items-center gap-1.5">
					<strong class="truncate text-sm font-semibold">
						{{ profile?.name || formatMessage(messages.notSignedIn) }}
					</strong>
					<span v-if="profile" :class="profile.tagClass">{{ profile.tag }}</span>
				</span>
				<span class="truncate text-xs text-white/65">
					{{ formatMessage(messages.manage) }}
				</span>
			</span>
			<ChevronDownIcon class="size-4 shrink-0 text-white/65" />
		</button>
		<button
			v-if="signedIn"
			v-tooltip="formatMessage(messages.signOut)"
			type="button"
			class="flex shrink-0 items-center justify-center rounded-xl border border-solid border-white/15 bg-black/20 px-3 text-white/80 transition-colors hover:bg-white/15 hover:text-red disabled:cursor-not-allowed disabled:opacity-50"
			:aria-label="formatMessage(messages.signOut)"
			:disabled="accountsCard.signingOut"
			@click="accountsCard.confirmDomainLogout()"
		>
			<SpinnerIcon v-if="accountsCard.signingOut" class="size-4 animate-spin" />
			<LogOutIcon v-else class="size-4" />
		</button>
	</div>
</template>

<style scoped>
.guest-login {
	display: flex;
	align-items: center;
	justify-content: center;
	gap: 0.625rem;
	padding: 0.9rem 2.25rem;
	border: 1px solid #ffedbf;
	border-radius: var(--radius-lg);
	background: linear-gradient(115deg, #ffedc6, #edc57d);
	color: #39250f;
	font: inherit;
	font-weight: 650;
	cursor: pointer;
}
.guest-login:hover {
	background: #fff1ce;
}
.guest-login:disabled {
	opacity: 0.65;
	cursor: wait;
}
</style>
