<script setup lang="ts">
import { BookOpenIcon, GlobeIcon, ListOrderedIcon, UserIcon } from '@modrinth/assets'
import { fetch as tauriFetch } from '@tauri-apps/plugin-http'
import { openUrl } from '@tauri-apps/plugin-opener'
import { useDocumentVisibility } from '@vueuse/core'
import { computed, ref, watch } from 'vue'

import { useYmclStore } from '@/store/ymcl'

const props = defineProps<{ active: boolean }>()
const store = useYmclStore()
const visibility = useDocumentVisibility()
const origin = computed(() => store.activeDomain?.origin)
const status = ref<{ online: boolean; players: number }>()
const links = [
	{ label: '个人中心', path: '/gr.html', icon: UserIcon },
	{ label: '帮助文档', path: '/guide/', icon: BookOpenIcon },
	{ label: '排行榜', path: '/rankings.html', icon: ListOrderedIcon },
]
const openFailed = ref(false)
async function open(path: string) {
	if (!origin.value) return
	openFailed.value = false
	try {
		await openUrl(new URL(path, origin.value).href)
	} catch {
		openFailed.value = true
	}
}

watch(
	() => props.active && visibility.value === 'visible' && origin.value,
	(site, _, cleanup) => {
		status.value = undefined
		if (!site) return
		let stopped = false
		let timer: ReturnType<typeof setTimeout>
		async function refresh() {
			try {
				const response = await tauriFetch(`${site}/api/plugins/website-bridge/public/server-status`, {
					connectTimeout: 5000,
				})
				const { data } = await response.json()
				if (stopped) return
				status.value = response.ok && data?.configured && typeof data.online === 'boolean'
					&& Number.isSafeInteger(data.players) && data.players >= 0 ? data : undefined
			} catch {
				if (!stopped) status.value = undefined
			}
			if (!stopped) timer = setTimeout(refresh, 60000)
		}
		void refresh()
		cleanup(() => {
			stopped = true
			clearTimeout(timer)
		})
	},
	{ immediate: true },
)
</script>

<template>
	<div class="site-tools">
		<div class="site-info">
			<span v-if="status" class="site-status" :class="{ online: status.online }">
				{{ status.online ? `服务器在线 · ${status.players} 人` : '服务器离线' }}
			</span>
			<button type="button" @click="open('/')"><GlobeIcon /> 官方网站</button>
		</div>
		<nav aria-label="官网快捷入口">
			<button v-for="link in links" :key="link.path" type="button" @click="open(link.path)">
				<component :is="link.icon" />{{ link.label }}
			</button>
		</nav>
		<span v-if="openFailed" role="status">无法打开网页，请检查默认浏览器</span>
	</div>
</template>

<style scoped>
.site-tools {
	margin-top: 1.25rem;
	font-size: 0.875rem;
	color: white;
}
.site-info, nav, button, .site-status {
	display: flex;
	align-items: center;
	gap: 0.5rem;
}
.site-info, nav { flex-wrap: wrap; }
.site-info { gap: 1.25rem; text-shadow: 0 1px 4px #000; }
.site-status::before {
	content: '';
	width: 0.48rem;
	height: 0.48rem;
	border-radius: 50%;
	background: #c6ccd4;
}
.site-status.online::before { background: #8af2c4; box-shadow: 0 0 9px #76ffca99; }
button {
	background: transparent;
	border: 0;
	padding: 0;
	color: inherit;
	font: inherit;
	text-shadow: inherit;
	cursor: pointer;
}
button svg { width: 1rem; height: 1rem; }
nav { margin-top: 1.35rem; }
nav button {
	padding: 0.66rem 0.95rem;
	border-radius: 0.8rem;
	border: 1px solid #ffffff36;
	background: #091b2e96;
	backdrop-filter: blur(14px);
}
nav button:hover, nav button:focus-visible { border-color: #f6d594; background: #243348db; }
button:hover, button:focus-visible { color: #ffe2a3; }
@media (max-width: 840px), (max-height: 620px) {
	.site-tools { margin-top: 0.75rem; font-size: 0.8125rem; }
	nav { margin-top: 0.75rem; gap: 0.375rem; }
	nav button { padding: 0.55rem 0.65rem; }
}
</style>
