<script setup lang="ts">
import {
	ChevronLeftIcon,
	ChevronRightIcon,
	CompassIcon,
	PauseIcon,
	PlayIcon,
} from '@modrinth/assets'
import { defineMessages, useVIntl } from '@modrinth/ui'
import { useDocumentVisibility, usePreferredReducedMotion } from '@vueuse/core'
import { computed, ref } from 'vue'

import DomainImg from '@/components/ymcl/DomainImg.vue'
import { YAOGUANG_DEFAULT_FOCUS_SOURCES } from '@/helpers/yaoguang-domain'
import { resolveDomainImageUrl } from '@/helpers/ymcl-domain-image'
import { useYmclStore } from '@/store/ymcl'

import {
	type DomainHomeLanding,
	isDomainHomeMediaUrl,
	normalizeDomainHomeLanding,
} from './domain-home'
import DomainHomeFocus from './DomainHomeFocus.vue'
import DomainHomeLaunch from './DomainHomeLaunch.vue'
import DomainHomeMusic from './DomainHomeMusic.vue'
import DomainHomeProfile from './DomainHomeProfile.vue'
import YaoguangQuickRail from './YaoguangQuickRail.vue'
import { releaseDomainHomeVideo, useDomainHomeCarousel } from './use-domain-home-carousel'

const props = withDefaults(
	defineProps<{
		config: DomainHomeLanding
		preview?: boolean
		playerName?: string | null
		active?: boolean
	}>(),
	{ active: true },
)
const store = useYmclStore()
const { formatMessage } = useVIntl()
const config = computed(() => normalizeDomainHomeLanding(props.config))
const yaoguang = computed(() => store.isYaoguangDomain)
const focusSources = computed(() => {
	if (config.value.focusSources.length || !yaoguang.value) return config.value.focusSources
	const declared = new Set(store.manifest?.data_sources.map((source) => source.id) ?? [])
	return YAOGUANG_DEFAULT_FOCUS_SOURCES.filter((id) => declared.has(id))
})

const domainName = computed(
	() => store.manifest?.domain?.name || store.activeDomain?.display_name || '',
)
const domainLogo = computed(() => store.manifest?.domain?.logo_url || store.activeDomain?.logo_url)
const slides = computed(() => {
	if (config.value.slides.length) return config.value.slides
	const theme = store.manifest?.theme as { background?: { url?: string } } | undefined
	const image = theme?.background?.url
	return image && isDomainHomeMediaUrl(image)
		? [{ id: 'domain-theme', image, video: '', title: '', description: '' }]
		: []
})
const hovering = ref(false)
const focusWithin = ref(false)
const visibility = useDocumentVisibility()
const reducedMotion = usePreferredReducedMotion()
const video = ref<HTMLVideoElement>()
const {
	index: slideIndex,
	currentSlide,
	paused,
	currentFailed,
	loopVideo,
	changeSlide,
	onVideoEnded,
	onVideoError,
} = useDomainHomeCarousel({
	slides,
	interval: () => config.value.interval,
	active: () => props.active,
	visible: () => visibility.value === 'visible',
	interacting: () => hovering.value || focusWithin.value,
	reducedMotion: () => reducedMotion.value === 'reduce',
	video,
})
const videoSource = computed(() =>
	currentFailed.value
		? null
		: resolveDomainImageUrl(currentSlide.value?.video, store.activeDomain?.origin),
)
const copy = computed(() => ({
	title:
		(config.value.copyMode === 'individual' && currentSlide.value?.title) ||
		config.value.title ||
		domainName.value,
	description:
		(config.value.copyMode === 'individual' && currentSlide.value?.description) ||
		config.value.description ||
		store.manifest?.domain?.description,
}))

const messages = defineMessages({
	home: { id: 'app.ymcl.landing.home', defaultMessage: 'Domain home' },
	welcome: { id: 'app.ymcl.landing.welcome', defaultMessage: 'Welcome to' },
	welcomePlayer: { id: 'app.ymcl.landing.welcome-player', defaultMessage: 'Welcome back, {name}' },
	previous: { id: 'app.ymcl.landing.previous', defaultMessage: 'Previous background' },
	next: { id: 'app.ymcl.landing.next', defaultMessage: 'Next background' },
	slide: { id: 'app.ymcl.landing.slide', defaultMessage: 'Background {index} of {total}' },
	pause: { id: 'app.ymcl.landing.pause', defaultMessage: 'Pause slideshow' },
	resume: { id: 'app.ymcl.landing.resume', defaultMessage: 'Resume slideshow' },
})

function onFocusOut(event: FocusEvent) {
	if (!(event.currentTarget as HTMLElement).contains(event.relatedTarget as Node | null))
		focusWithin.value = false
}
</script>

<template>
	<section
		class="domain-home min-h-full gap-[clamp(1rem,3vh,2rem)] overflow-hidden"
		:class="{
			'domain-home-preview': preview,
			'domain-home-inactive': !active,
			'domain-home--yaoguang': yaoguang,
		}"
		:style="{ '--domain-home-overlay': config.overlay / 100 }"
	>
		<div class="domain-home-scenery" aria-hidden="true">
			<DomainImg
				v-for="(slide, index) in slides"
				:key="`${slide.id}:${slide.image}`"
				:src="slide.image"
				alt=""
				class="domain-home-background"
				:class="{ 'is-current': index === slideIndex }"
			/>
			<Transition
				name="domain-home-video"
				@before-leave="(element) => (element as HTMLVideoElement).pause()"
				@after-leave="(element) => releaseDomainHomeVideo(element as HTMLVideoElement)"
			>
				<video
					v-if="videoSource"
					ref="video"
					:key="`${currentSlide?.id}:${videoSource}`"
					:src="videoSource"
					:loop="loopVideo"
					muted
					playsinline
					preload="metadata"
					class="domain-home-background is-current"
					@ended="onVideoEnded"
					@error="onVideoError"
				/>
			</Transition>
			<svg
				v-if="yaoguang && !slides.length"
				class="yg-mountains"
				viewBox="0 0 1600 600"
				preserveAspectRatio="xMidYMax slice"
			>
				<path
					class="yg-mountains-far"
					d="M0 420 C120 380 180 300 260 310 C340 320 380 250 470 230 C560 210 600 300 690 290 C780 280 820 200 920 180 C1020 160 1080 260 1170 270 C1260 280 1320 220 1410 230 C1500 240 1560 300 1600 310 L1600 600 L0 600 Z"
				/>
				<path
					class="yg-mountains-mid"
					d="M0 480 C90 460 150 400 230 410 C320 420 360 360 450 350 C540 340 590 420 680 430 C770 440 830 360 930 340 C1030 320 1090 400 1190 410 C1290 420 1350 370 1440 380 C1520 390 1570 430 1600 440 L1600 600 L0 600 Z"
				/>
				<path
					class="yg-mountains-near"
					d="M0 540 C110 520 200 470 300 490 C400 510 470 460 570 470 C670 480 740 530 850 520 C960 510 1030 470 1140 480 C1250 490 1330 530 1430 520 C1510 512 1570 500 1600 505 L1600 600 L0 600 Z"
				/>
				<circle class="yg-moon" cx="1240" cy="150" r="54" />
			</svg>
		</div>
		<div class="domain-home-shade" aria-hidden="true" />
		<header class="domain-home-header shrink-0">
			<div class="domain-home-identity">
				<DomainImg :src="domainLogo" alt="" class="domain-home-logo"
					><template #fallback><CompassIcon class="domain-home-logo" /></template
				></DomainImg>
				<div>
					<strong>{{ domainName }}</strong
					><span>{{ formatMessage(messages.home) }}</span>
				</div>
			</div>
			<div v-if="yaoguang" class="ml-auto flex min-w-0 items-center gap-3">
				<DomainHomeMusic v-if="config.music.url" :music="config.music" :preview="preview" />
				<DomainHomeProfile v-if="!preview" />
			</div>
		</header>

		<div
			class="domain-home-main grid min-w-0 flex-1 items-stretch gap-8 py-[clamp(0.5rem,2vh,2rem)]"
			:class="{ 'has-focus': focusSources.length > 0 && !yaoguang }"
		>
			<div
				class="domain-home-intro min-w-0 self-start pt-[clamp(1rem,15vh,10rem)] max-[900px]:pt-0"
			>
				<p class="domain-home-eyebrow">
					{{
						playerName
							? formatMessage(messages.welcomePlayer, { name: playerName })
							: formatMessage(messages.welcome)
					}}
				</p>
				<Transition name="domain-home-copy" mode="out-in">
					<div :key="`${copy.title}:${copy.description}`">
						<h1>{{ copy.title }}</h1>
						<p v-if="copy.description" class="domain-home-description">{{ copy.description }}</p>
					</div>
				</Transition>
			</div>
			<div v-if="focusSources.length && !yaoguang" class="relative min-h-0 min-w-0">
				<DomainHomeFocus
					class="min-h-0 max-h-full min-[901px]:absolute min-[901px]:inset-x-0 min-[901px]:top-1/2 min-[901px]:-translate-y-1/2"
					:sources="focusSources"
					:preview="preview"
				/>
			</div>
		</div>

		<nav
			v-if="slides.length > 1 || currentSlide?.video"
			class="domain-home-carousel shrink-0"
			:aria-label="formatMessage(messages.home)"
			@mouseenter="hovering = true"
			@mouseleave="hovering = false"
			@focusin="focusWithin = true"
			@focusout="onFocusOut"
		>
			<button
				v-if="slides.length > 1"
				type="button"
				class="domain-home-circle"
				:aria-label="formatMessage(messages.previous)"
				@click="changeSlide(slideIndex - 1)"
			>
				<ChevronLeftIcon />
			</button>
			<div v-if="slides.length > 1" class="domain-home-dots">
				<button
					v-for="(slide, index) in slides"
					:key="slide.id"
					type="button"
					:aria-label="formatMessage(messages.slide, { index: index + 1, total: slides.length })"
					:aria-current="index === slideIndex ? 'true' : undefined"
					@click="changeSlide(index)"
				>
					<span />
				</button>
			</div>
			<button
				v-if="slides.length > 1"
				type="button"
				class="domain-home-circle"
				:aria-label="formatMessage(messages.next)"
				@click="changeSlide(slideIndex + 1)"
			>
				<ChevronRightIcon />
			</button>
			<button
				type="button"
				class="domain-home-circle"
				:aria-label="formatMessage(paused ? messages.resume : messages.pause)"
				:aria-pressed="paused"
				@click="paused = !paused"
			>
				<PlayIcon v-if="paused" /><PauseIcon v-else />
			</button>
		</nav>

		<YaoguangQuickRail v-if="yaoguang && !preview" class="yg-home-rail" />
		<footer class="domain-home-footer mt-auto shrink-0">
			<div v-if="yaoguang" class="flex min-w-0 items-end">
				<DomainHomeFocus
					v-if="focusSources.length"
					class="yg-home-news w-full max-w-[26rem]"
					:sources="focusSources"
					:preview="preview"
				/>
			</div>
			<div v-else class="domain-home-ambience flex min-w-0 flex-col items-start gap-3">
				<DomainHomeProfile v-if="!preview" />
				<DomainHomeMusic v-if="config.music.url" :music="config.music" :preview="preview" />
			</div>
			<DomainHomeLaunch :featured-server-id="config.featuredServerId" :preview="preview" />
		</footer>
	</section>
</template>

<style scoped>
.domain-home {
	position: relative;
	display: flex;
	flex-direction: column;
	padding: clamp(1.5rem, 4vw, 3rem);
	padding-block: clamp(1rem, 3vh, 2rem);
	padding-inline-end: max(var(--domain-home-navigation-space, 0px), clamp(1.5rem, 4vw, 3rem));
	isolation: isolate;
	background: #111d22;
	color: #fff;
}
.domain-home-preview {
	min-height: 38rem;
	border-radius: var(--radius-xl);
}
.domain-home-scenery,
.domain-home-background,
.domain-home-shade {
	position: absolute;
	z-index: -1;
	inset: 0;
	width: 100%;
	height: 100%;
	pointer-events: none;
}
.domain-home-scenery {
	background:
		radial-gradient(
			ellipse at 75% 20%,
			color-mix(in srgb, var(--color-brand) 24%, #263d48),
			transparent 65%
		),
		linear-gradient(155deg, #24363e, #10191d 80%);
}
.domain-home-background {
	object-fit: cover;
	opacity: 0;
	transition: opacity 1000ms ease;
}
.domain-home-background.is-current {
	opacity: 1;
}
.domain-home-background.domain-home-video-enter-from,
.domain-home-background.domain-home-video-leave-to {
	opacity: 0;
}
.domain-home-shade {
	background:
		linear-gradient(0deg, rgb(5 11 14 / 85%), transparent 65%),
		linear-gradient(90deg, rgb(5 11 14 / 40%), transparent 80%),
		rgb(0 0 0 / var(--domain-home-overlay));
}
.domain-home-header {
	display: flex;
	min-width: 0;
	align-items: center;
	justify-content: space-between;
	gap: 1rem;
}
.domain-home-identity {
	display: flex;
	min-width: 0;
	align-items: center;
	gap: 0.75rem;
}
.domain-home-logo {
	width: 2.5rem;
	height: 2.5rem;
	flex-shrink: 0;
	border-radius: var(--radius-md);
	object-fit: cover;
}
.domain-home-identity > div {
	display: flex;
	min-width: 0;
	flex-direction: column;
	gap: 0.25rem;
}
.domain-home-identity strong {
	overflow: hidden;
	font-size: 0.9375rem;
	text-overflow: ellipsis;
	white-space: nowrap;
}
.domain-home-identity span {
	font-size: 0.6875rem;
	color: rgb(255 255 255 / 60%);
}
.domain-home-main.has-focus {
	grid-template-columns: minmax(0, 1fr) minmax(16rem, 21rem);
}
.domain-home-eyebrow {
	margin: 0 0 1rem;
	font-size: 0.875rem;
	font-weight: 500;
	color: rgb(255 255 255 / 75%);
}
.domain-home-intro h1 {
	margin: 0;
	max-width: 14em;
	font-size: clamp(2.5rem, 5vw, 4.5rem);
	font-weight: 700;
	letter-spacing: -0.04em;
	line-height: 1.15;
	text-wrap: balance;
	overflow-wrap: anywhere;
	text-shadow: 0 2px 24px rgb(0 0 0 / 20%);
}
.domain-home-description {
	max-width: 32em;
	margin: 1.5rem 0 0;
	font-size: 0.9375rem;
	line-height: 1.9;
	color: rgb(255 255 255 / 78%);
	white-space: pre-line;
	overflow-wrap: anywhere;
}
.domain-home-carousel {
	display: flex;
	align-items: center;
	gap: 0.5rem;
}
.domain-home-circle {
	display: grid;
	width: 2rem;
	height: 2rem;
	flex-shrink: 0;
	place-items: center;
	padding: 0;
	border: 1px solid rgb(255 255 255 / 16%);
	border-radius: 50%;
	background: rgb(0 0 0 / 16%);
	color: #fff;
	cursor: pointer;
}
.domain-home-circle:hover {
	background: rgb(255 255 255 / 18%);
}
.domain-home-circle svg {
	width: 0.875rem;
	height: 0.875rem;
}
.domain-home-dots {
	display: flex;
	flex-wrap: wrap;
	align-items: center;
	gap: 0.125rem;
}
.domain-home-dots button {
	display: grid;
	min-width: 1.25rem;
	height: 2rem;
	place-items: center;
	padding: 0.25rem;
	border: 0;
	background: transparent;
	cursor: pointer;
}
.domain-home-dots span {
	width: 0.375rem;
	height: 0.375rem;
	border-radius: 999px;
	background: rgb(255 255 255 / 40%);
	transition:
		width 200ms ease,
		background 200ms ease;
}
.domain-home-dots [aria-current='true'] span {
	width: 1.5rem;
	background: #fff;
}
.domain-home-footer {
	display: grid;
	grid-template-columns: minmax(0, 1fr) minmax(22rem, 28rem);
	align-items: end;
	gap: 1.5rem;
}
.domain-home > :not(.domain-home-scenery, .domain-home-shade) {
	opacity: 1;
	transform: translate3d(0, 0, 0);
	transition:
		opacity 420ms 100ms ease,
		transform var(--domain-home-page-duration, 640ms) cubic-bezier(0.16, 1, 0.3, 1);
}
.domain-home-inactive > :not(.domain-home-scenery, .domain-home-shade) {
	opacity: 0;
	transform: translate3d(0, -1.25rem, 0);
	transition:
		opacity 180ms ease,
		transform var(--domain-home-page-duration, 640ms) cubic-bezier(0.16, 1, 0.3, 1);
}
.domain-home-copy-enter-active,
.domain-home-copy-leave-active {
	transition:
		opacity 200ms ease,
		transform 200ms ease;
}
.domain-home-copy-enter-from {
	opacity: 0;
	transform: translateY(0.5rem);
}
.domain-home-copy-leave-to {
	opacity: 0;
	transform: translateY(-0.5rem);
}
.domain-home--yaoguang {
	--yg-jade: #2d6663;
	--yg-gold: #e8c77d;
	--yg-ink: #0b1517;
	background: var(--yg-ink);
}
.domain-home--yaoguang .domain-home-scenery {
	background:
		radial-gradient(ellipse at 78% 18%, rgb(232 199 125 / 16%), transparent 55%),
		radial-gradient(
			ellipse at 20% 85%,
			color-mix(in srgb, var(--yg-jade) 55%, transparent),
			transparent 60%
		),
		linear-gradient(160deg, #1d3a3a, var(--yg-ink) 78%);
}
.domain-home--yaoguang .domain-home-shade {
	background:
		linear-gradient(0deg, rgb(6 14 15 / 88%), transparent 62%),
		linear-gradient(90deg, rgb(6 14 15 / 55%), transparent 70%),
		radial-gradient(ellipse at 50% 120%, rgb(45 102 99 / 35%), transparent 60%),
		rgb(0 0 0 / var(--domain-home-overlay));
}
.domain-home--yaoguang .domain-home-identity strong {
	color: var(--yg-gold);
	letter-spacing: 0.12em;
}
.domain-home--yaoguang .domain-home-eyebrow {
	display: inline-flex;
	align-items: center;
	gap: 0.6rem;
	font-size: 0.8125rem;
	font-weight: 600;
	letter-spacing: 0.32em;
	color: var(--yg-gold);
}
.domain-home--yaoguang .domain-home-eyebrow::before {
	content: '';
	width: 2rem;
	height: 1px;
	background: linear-gradient(90deg, transparent, var(--yg-gold));
}
.domain-home--yaoguang .domain-home-intro h1 {
	font-family: 'Noto Serif SC', 'Source Han Serif SC', 'Songti SC', 'STSong', serif;
	font-weight: 900;
	letter-spacing: 0.08em;
	background: linear-gradient(180deg, #fffaf0 30%, #f0d9a4 100%);
	-webkit-background-clip: text;
	background-clip: text;
	color: transparent;
	text-shadow: none;
	filter: drop-shadow(0 2px 18px rgb(0 0 0 / 35%));
}
.domain-home--yaoguang .domain-home-circle {
	border-color: rgb(232 199 125 / 28%);
	background: rgb(16 38 38 / 55%);
	backdrop-filter: blur(10px);
}
.domain-home--yaoguang .domain-home-circle:hover {
	border-color: rgb(232 199 125 / 60%);
	background: rgb(45 102 99 / 70%);
}
.domain-home--yaoguang .domain-home-dots [aria-current='true'] span {
	background: var(--yg-gold);
	box-shadow: 0 0 8px rgb(232 199 125 / 60%);
}
.domain-home--yaoguang .domain-home-footer {
	grid-template-columns: minmax(0, 1fr) minmax(22rem, 30rem);
}
.domain-home--yaoguang :deep(.focus-tab[aria-pressed='true']) {
	border-color: rgb(232 199 125 / 55%);
	color: var(--yg-gold);
}
.domain-home--yaoguang .yg-mountains {
	position: absolute;
	inset: auto 0 0;
	width: 100%;
	height: 75%;
}
.yg-mountains-far {
	fill: rgb(45 102 99 / 22%);
}
.yg-mountains-mid {
	fill: rgb(29 58 58 / 55%);
}
.yg-mountains-near {
	fill: rgb(11 21 23 / 85%);
}
.yg-moon {
	fill: rgb(240 217 164 / 14%);
	filter: blur(1px);
}
.domain-home--yaoguang .yg-home-rail {
	position: absolute;
	top: 50%;
	right: max(var(--domain-home-navigation-space, 0px), clamp(1rem, 2vw, 1.5rem));
	transform: translateY(-50%);
}
.domain-home--yaoguang .yg-home-news {
	max-height: min(22rem, 42vh);
}
@media (max-width: 900px) {
	.domain-home-main.has-focus {
		grid-template-columns: minmax(0, 1fr);
	}
	.domain-home-footer {
		grid-template-columns: minmax(0, 1fr);
	}
	.domain-home-ambience:empty {
		display: none;
	}
}
@media (prefers-reduced-motion: reduce) {
	.domain-home > :not(.domain-home-scenery, .domain-home-shade),
	.domain-home-background,
	.domain-home-copy-enter-active,
	.domain-home-copy-leave-active {
		transition: none;
	}
}
</style>
