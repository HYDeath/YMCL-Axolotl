<script setup lang="ts">
import {
	ChevronLeftIcon,
	ChevronRightIcon,
	CompassIcon,
	PauseIcon,
	PlayIcon,
} from '@modrinth/assets'
import { defineMessages, useVIntl } from '@modrinth/ui'
import { convertFileSrc } from '@tauri-apps/api/core'
import { useDocumentVisibility, usePreferredReducedMotion } from '@vueuse/core'
import { computed, ref, watch } from 'vue'

import DomainImg from '@/components/ymcl/DomainImg.vue'
import { ymcl } from '@/helpers/ymcl'
import { resolveDomainImageUrl } from '@/helpers/ymcl-domain-image'
import { useYmclStore } from '@/store/ymcl'

import {
	type DomainHomeLanding,
	type DomainHomeSlide,
	isDomainHomeMediaUrl,
	normalizeDomainHomeLanding,
} from './domain-home'
import DomainHomeFocus from './DomainHomeFocus.vue'
import DomainHomeLaunch from './DomainHomeLaunch.vue'
import DomainHomeMusic from './DomainHomeMusic.vue'
import DomainHomeProfile from './DomainHomeProfile.vue'
import {
	allowsServerVideo,
	customHomeMedia,
	DEFAULT_HOME_BACKGROUND,
	homeBackgroundMime,
	homeBackgroundOverlay,
} from './home-background'
import { releaseDomainHomeVideo, useDomainHomeCarousel } from './use-domain-home-carousel'
import { useDomainHomeVideo } from './use-domain-home-video'
import {
	type LoadedHomeMedia,
	useHomeBackgroundMedia,
	useHomeBackgroundPreference,
} from './use-home-background'
import WebsiteShortcuts from './WebsiteShortcuts.vue'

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

const domainName = computed(
	() => store.manifest?.domain?.name || store.activeDomain?.display_name || '',
)
const domainLogo = computed(() => store.manifest?.domain?.logo_url || store.activeDomain?.logo_url)
const slides = computed<DomainHomeSlide[]>(() => {
	if (config.value.slides.length) return config.value.slides
	const theme = store.manifest?.theme as { background?: { url?: string } } | undefined
	const image = theme?.background?.url
	return image && isDomainHomeMediaUrl(image)
		? [{ id: 'domain-theme', image, video: '', title: '', description: '' }]
		: []
})
/** The player's background choice; domain previews always show the server's own. */
const storedBackground = useHomeBackgroundPreference()
const background = computed(() =>
	props.preview ? DEFAULT_HOME_BACKGROUND : storedBackground.value,
)
const customMedia = computed(() => customHomeMedia(background.value))
const carouselSlides = computed(() => (customMedia.value ? [] : slides.value))
async function loadCustomMedia(media: { kind: 'image' | 'video'; name: string }) {
	const path = await ymcl.resolveHomeBackground(media.name)
	if (!path) throw new Error(`Imported background ${media.name} is missing`)
	const bytes = await ymcl.homeVideoBytes(path)
	if (!bytes.byteLength) throw new Error(`Imported background ${media.name} is too large`)
	return URL.createObjectURL(new Blob([bytes], { type: homeBackgroundMime(media.name) }))
}
/**
 * Imported backgrounds stack: the shown layer stays until the next one has
 * painted, so switching files never flashes the server poster underneath.
 */
const customLayers = ref<(LoadedHomeMedia & { ready: boolean })[]>([])
const releasedUrls = new Set<string>()
function revokeLater(url: string) {
	window.setTimeout(() => URL.revokeObjectURL(url), 1500)
}
const custom = useHomeBackgroundMedia(
	customMedia,
	loadCustomMedia,
	(url) => {
		if (customLayers.value.some((layer) => layer.url === url)) releasedUrls.add(url)
		else revokeLater(url)
	},
	(error) => console.warn('[home background] showing the server background instead', error),
)
function dropLayers(keep: (layer: LoadedHomeMedia & { ready: boolean }) => boolean) {
	customLayers.value = customLayers.value.filter((layer) => {
		if (keep(layer)) return true
		if (releasedUrls.delete(layer.url)) revokeLater(layer.url)
		return false
	})
}
watch(custom, (next) => {
	const shown = customLayers.value.findLast((layer) => layer.ready)
	dropLayers((layer) => layer === shown)
	if (next) customLayers.value = [...customLayers.value, { ...next, ready: false }]
	else dropLayers(() => false)
})
function revealLayer(url: string) {
	const layer = customLayers.value.find((candidate) => candidate.url === url)
	if (!layer || layer.ready) return
	layer.ready = true
	window.setTimeout(() => dropLayers((other) => other.url === custom.value?.url), 1000)
}
function onCustomVideoPlaying(event: Event, url: string) {
	const element = event.target as HTMLVideoElement
	if ('requestVideoFrameCallback' in element)
		element.requestVideoFrameCallback(() => revealLayer(url))
	else revealLayer(url)
}
const customVideos = ref<HTMLVideoElement[]>([])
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
	slides: carouselSlides,
	interval: () => config.value.interval,
	active: () => props.active,
	visible: () => visibility.value === 'visible',
	interacting: () => hovering.value || focusWithin.value,
	reducedMotion: () => reducedMotion.value === 'reduce',
	video,
})
const poster = computed(() =>
	resolveDomainImageUrl(currentSlide.value?.poster, store.activeDomain?.origin),
)
const remoteVideoSource = computed<string | null>((previous) => {
	if (currentFailed.value || !allowsServerVideo(background.value)) return null
	const url = resolveDomainImageUrl(currentSlide.value?.video, store.activeDomain?.origin)
	if (paused.value && poster.value && previous !== url) return null
	return url
})
/**
 * Plays the cached file from an in-memory blob: WebKit's ranged reads over the
 * asset protocol rendered a garbled band with a green lower half. Files over
 * the inline limit (or a failed read) keep the asset URL.
 */
async function playableVideoUrl(url: string) {
	const path = await ymcl.cacheHomeVideo(url)
	try {
		const bytes = await ymcl.homeVideoBytes(path)
		if (bytes.byteLength > 0) {
			return URL.createObjectURL(new Blob([bytes], { type: 'video/mp4' }))
		}
	} catch (error) {
		console.warn('[home video] falling back to the asset protocol', error)
	}
	return convertFileSrc(path)
}
const videoSource = useDomainHomeVideo(remoteVideoSource, playableVideoUrl, (url) => {
	// Let the 1 s fade-out finish before the old video loses its data.
	if (url.startsWith('blob:')) window.setTimeout(() => URL.revokeObjectURL(url), 1500)
})
const showPlay = computed(() => paused.value || currentFailed.value)
const showCarousel = computed(
	() =>
		carouselSlides.value.length > 1 ||
		(!!currentSlide.value?.video && allowsServerVideo(background.value)),
)
const customVideoPlaying = computed(
	() =>
		props.active && visibility.value === 'visible' && reducedMotion.value !== 'reduce',
)
watch([() => [...customVideos.value], customVideoPlaying], ([elements, playing]) => {
	for (const element of elements) {
		if (playing) element.play().catch(() => {})
		else element.pause()
	}
})
/**
 * The video stays transparent over its poster until it is playing and has
 * presented a decoded frame; WebKit otherwise paints a half-decoded first
 * frame (garbled band, green lower half) while the 12 MB file streams in.
 */
const videoReady = ref(false)
watch(videoSource, () => {
	videoReady.value = false
})
function onVideoPlaying(event: Event) {
	const element = event.target as HTMLVideoElement
	const reveal = () => {
		if (element === video.value) videoReady.value = true
	}
	if ('requestVideoFrameCallback' in element) element.requestVideoFrameCallback(reveal)
	else reveal()
}

function togglePlayback() {
	if (currentFailed.value) {
		changeSlide(slideIndex.value)
		paused.value = false
		return
	}
	paused.value = !paused.value
}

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
		class="domain-home box-border h-full min-h-0 gap-[clamp(0.75rem,2vh,1.5rem)] overflow-hidden"
		:class="{
			'domain-home-preview': preview,
			'domain-home-inactive': !active,
		}"
		:style="{
			'--domain-home-overlay': homeBackgroundOverlay(background, config.overlay),
			'--domain-home-blur': `${background.blur}px`,
		}"
	>
		<div
			class="domain-home-scenery"
			:class="{ 'domain-home-scenery-blurred': background.blur > 0 }"
			aria-hidden="true"
		>
			<DomainImg
				v-for="(slide, index) in slides"
				:key="`${slide.id}:${slide.poster || slide.image}`"
				:src="slide.poster || slide.image"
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
					:poster="poster || undefined"
					:loop="loopVideo"
					muted
					playsinline
					preload="metadata"
					class="domain-home-background"
					:class="{ 'is-current': videoReady }"
					@playing="onVideoPlaying"
					@ended="onVideoEnded"
					@error="onVideoError"
				/>
			</Transition>
			<template v-for="layer in customLayers" :key="layer.url">
				<img
					v-if="layer.kind === 'image'"
					:src="layer.url"
					alt=""
					class="domain-home-background"
					:class="{ 'is-current': layer.ready }"
					@load="revealLayer(layer.url)"
				/>
				<video
					v-else
					ref="customVideos"
					:src="layer.url"
					:autoplay="customVideoPlaying"
					loop
					muted
					playsinline
					class="domain-home-background"
					:class="{ 'is-current': layer.ready }"
					@playing="onCustomVideoPlaying($event, layer.url)"
					@loadeddata="!customVideoPlaying && revealLayer(layer.url)"
				/>
			</template>
		</div>
		<div class="domain-home-shade" aria-hidden="true" />
		<header class="domain-home-header shrink-0">
			<div class="domain-home-identity">
				<DomainImg :src="domainLogo" alt="" class="domain-home-logo"
					><template #fallback>
						<img v-if="store.isLauncherSite" src="@/assets/xuanji.png" alt="" class="domain-home-logo" />
						<CompassIcon v-else class="domain-home-logo" />
					</template
				></DomainImg>
				<div>
					<strong>{{ domainName }}</strong
					><span>{{ formatMessage(messages.home) }}</span>
				</div>
			</div>
		</header>

		<div
			class="domain-home-main grid min-h-0 min-w-0 flex-1 items-stretch gap-8 overflow-y-auto overscroll-contain py-[clamp(0.5rem,2vh,2rem)]"
			:class="{ 'has-focus': config.focusSources.length > 0 }"
		>
			<div class="domain-home-intro min-w-0 self-center">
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
				<WebsiteShortcuts v-if="store.isLauncherSite && !preview" :active="active" />
			</div>
			<div v-if="config.focusSources.length" class="relative min-h-[12rem] min-w-0">
				<DomainHomeFocus
					class="domain-home-panel absolute inset-x-0 top-1/2 min-h-0 max-h-full -translate-y-1/2"
					:sources="config.focusSources"
					:preview="preview"
				/>
			</div>
		</div>

		<nav
			v-if="showCarousel"
			class="domain-home-carousel shrink-0"
			:aria-label="formatMessage(messages.home)"
			@mouseenter="hovering = true"
			@mouseleave="hovering = false"
			@focusin="focusWithin = true"
			@focusout="onFocusOut"
		>
			<button
				v-if="carouselSlides.length > 1"
				type="button"
				class="domain-home-circle"
				:aria-label="formatMessage(messages.previous)"
				@click="changeSlide(slideIndex - 1)"
			>
				<ChevronLeftIcon />
			</button>
			<div v-if="carouselSlides.length > 1" class="domain-home-dots">
				<button
					v-for="(slide, index) in carouselSlides"
					:key="slide.id"
					type="button"
					:aria-label="formatMessage(messages.slide, { index: index + 1, total: carouselSlides.length })"
					:aria-current="index === slideIndex ? 'true' : undefined"
					@click="changeSlide(index)"
				>
					<span />
				</button>
			</div>
			<button
				v-if="carouselSlides.length > 1"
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
				:aria-label="formatMessage(showPlay ? messages.resume : messages.pause)"
				:aria-pressed="showPlay"
				@click="togglePlayback"
			>
				<PlayIcon v-if="showPlay" /><PauseIcon v-else />
			</button>
		</nav>

		<footer
			class="grid min-h-0 max-h-[60%] shrink-0 grid-cols-[minmax(0,1fr)_minmax(22rem,28rem)] grid-rows-[minmax(0,1fr)] items-end gap-6 max-[650px]:flex max-[650px]:flex-col max-[650px]:items-stretch"
		>
			<div class="domain-home-ambience flex min-w-0 shrink-0 flex-col items-start gap-3">
				<DomainHomeProfile v-if="!preview && !store.loginRequired" class="domain-home-panel" />
				<DomainHomeMusic v-if="config.music.url" class="domain-home-panel" :music="config.music" :preview="preview" />
			</div>
			<DomainHomeProfile v-if="store.loginRequired && !preview" class="justify-self-end" />
			<DomainHomeLaunch v-else class="domain-home-launch" :featured-server-id="config.featuredServerId" :preview="preview" />
		</footer>
	</section>
</template>

<style scoped>
.domain-home {
	position: relative;
	container-type: inline-size;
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
	height: 38rem;
	min-height: 38rem;
	border-radius: var(--radius-xl);
}
.domain-home:not(:has(.domain-home-scenery .is-current)) {
	background: var(--color-bg);
	color: var(--color-contrast);

	.domain-home-scenery {
		background:
			radial-gradient(
				ellipse at 85% 10%,
				color-mix(in srgb, var(--color-brand) 18%, transparent),
				transparent 65%
			),
			linear-gradient(145deg, var(--color-raised-bg), var(--color-bg) 80%);
	}
	.domain-home-shade {
		display: none;
	}
	.domain-home-identity span,
	.domain-home-eyebrow,
	.domain-home-description {
		color: var(--color-base);
	}
	.domain-home-intro h1 {
		color: var(--color-contrast);
		text-shadow: none;
	}
	.domain-home-panel,
	.domain-home-launch,
	.domain-home-carousel {
		color: white;
		background: color-mix(in srgb, var(--color-brand) 10%, #1d2835);
		border-radius: var(--radius-xl);
	}
	.domain-home-launch {
		padding: 1rem;
	}
	.domain-home-carousel {
		align-self: flex-start;
		padding: 0.25rem;
	}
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
.domain-home-scenery-blurred {
	filter: blur(var(--domain-home-blur));
	transform: scale(1.06);
}
.domain-home-shade {
	background:
		linear-gradient(0deg, rgb(5 11 14 / 85%), transparent 50%),
		linear-gradient(90deg, rgb(5 11 14 / 48%), transparent 60%),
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
	width: 3.25rem;
	height: 3.25rem;
	flex-shrink: 0;
	border-radius: var(--radius-md);
	object-fit: contain;
}
:global(.light-mode .domain-home-identity img.domain-home-logo) {
	background: #1d2835;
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
	grid-template-columns: minmax(0, 1fr) clamp(16.5rem, 31%, 21rem);
}
.domain-home-eyebrow {
	margin: 0 0 1rem;
	font-size: 0.875rem;
	font-weight: 500;
	color: rgb(255 255 255 / 75%);
}
.domain-home-intro h1 {
	margin: 0;
	color: inherit;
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
@container (max-width: 37rem) {
	.domain-home-main.has-focus {
		grid-template-columns: minmax(0, 1fr);
		grid-template-rows: auto minmax(12rem, 1fr);
	}
}
@media (max-height: 620px) {
	.domain-home {
		padding-block: 0.75rem;
		gap: 0.5rem;
	}
	.domain-home-main {
		padding-block: 0.25rem;
	}
	.domain-home-eyebrow {
		margin-bottom: 0.5rem;
	}
	.domain-home-logo {
		width: 2.5rem;
		height: 2.5rem;
	}
}
@media (min-width: 651px) and (max-width: 900px) {
	.domain-home > footer {
		grid-template-columns: minmax(0, 1fr) minmax(0, 66%);
		gap: 1rem;
	}
}
@media (max-width: 650px) {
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
