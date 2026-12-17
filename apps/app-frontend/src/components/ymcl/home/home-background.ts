/**
 * The player's own home background. `server` shows what the domain sends,
 * `static` shows the server posters without playing videos, and `image` /
 * `video` show a file imported into the launcher.
 */
export type HomeBackgroundMode = 'server' | 'image' | 'video' | 'static'

export interface HomeBackgroundPreference {
	mode: HomeBackgroundMode
	/** Name of the imported image, as returned by the launcher. */
	image: string | null
	/** Name of the imported video, as returned by the launcher. */
	video: string | null
	/** Original file names, shown in settings only. */
	imageLabel: string | null
	videoLabel: string | null
	/** Overlay darkness 0–85; `null` follows the server. */
	dim: number | null
	/** Background blur in pixels, 0–20. */
	blur: number
}

export const HOME_BACKGROUND_STORAGE_KEY = 'ymcl.home-background'
export const HOME_BACKGROUND_MAX_DIM = 85
export const HOME_BACKGROUND_MAX_BLUR = 20
export const HOME_BACKGROUND_IMAGE_EXTENSIONS = ['png', 'jpg', 'jpeg', 'webp']
export const HOME_BACKGROUND_VIDEO_EXTENSIONS = ['mp4', 'm4v', 'webm']

export const DEFAULT_HOME_BACKGROUND: Readonly<HomeBackgroundPreference> = Object.freeze({
	mode: 'server',
	image: null,
	video: null,
	imageLabel: null,
	videoLabel: null,
	dim: null,
	blur: 0,
})

const MODES: readonly HomeBackgroundMode[] = ['server', 'image', 'video', 'static']
const NAME = {
	image: /^image-[0-9a-f]{16}\.(png|jpg|webp)$/,
	video: /^video-[0-9a-f]{16}\.(mp4|webm)$/,
}

function label(value: unknown, file: string | null): string | null {
	return file && typeof value === 'string' && value.trim() ? value.trim().slice(0, 120) : null
}

function bounded(value: unknown, max: number): number | null {
	if (typeof value !== 'number' || !Number.isFinite(value)) return null
	return Math.min(max, Math.max(0, Math.round(value)))
}

/** Accepts anything read from storage and returns a usable preference. */
export function normalizeHomeBackground(raw: unknown): HomeBackgroundPreference {
	const source = raw && typeof raw === 'object' ? (raw as Record<string, unknown>) : {}
	const image =
		typeof source.image === 'string' && NAME.image.test(source.image) ? source.image : null
	const video =
		typeof source.video === 'string' && NAME.video.test(source.video) ? source.video : null
	let mode = MODES.includes(source.mode as HomeBackgroundMode)
		? (source.mode as HomeBackgroundMode)
		: 'server'
	if ((mode === 'image' && !image) || (mode === 'video' && !video)) mode = 'server'
	return {
		mode,
		image,
		video,
		imageLabel: label(source.imageLabel, image),
		videoLabel: label(source.videoLabel, video),
		dim: bounded(source.dim, HOME_BACKGROUND_MAX_DIM),
		blur: bounded(source.blur, HOME_BACKGROUND_MAX_BLUR) ?? 0,
	}
}

export function parseHomeBackground(text: string | null): HomeBackgroundPreference {
	if (!text) return { ...DEFAULT_HOME_BACKGROUND }
	try {
		return normalizeHomeBackground(JSON.parse(text))
	} catch {
		return { ...DEFAULT_HOME_BACKGROUND }
	}
}

/** The imported file the home page should show, if any. */
export function customHomeMedia(
	preference: HomeBackgroundPreference,
): { kind: 'image' | 'video'; name: string } | null {
	if (preference.mode === 'image' && preference.image)
		return { kind: 'image', name: preference.image }
	if (preference.mode === 'video' && preference.video)
		return { kind: 'video', name: preference.video }
	return null
}

/** Server background videos only play in `server` mode. */
export function allowsServerVideo(preference: HomeBackgroundPreference): boolean {
	return preference.mode === 'server'
}

/** Overlay darkness as a 0–1 fraction. */
export function homeBackgroundOverlay(
	preference: HomeBackgroundPreference,
	serverOverlay: number,
): number {
	return (preference.dim ?? serverOverlay) / 100
}

export function homeBackgroundMime(name: string): string {
	const extension = name.split('.').pop()?.toLowerCase()
	switch (extension) {
		case 'png':
			return 'image/png'
		case 'jpg':
			return 'image/jpeg'
		case 'webp':
			return 'image/webp'
		case 'webm':
			return 'video/webm'
		default:
			return 'video/mp4'
	}
}

/** Whether the picked file's extension fits the kind, checked before importing. */
export function acceptsHomeBackgroundFile(kind: 'image' | 'video', path: string): boolean {
	const extension = path.split(/[\\/]/).pop()?.split('.').pop()?.toLowerCase() ?? ''
	const allowed =
		kind === 'image' ? HOME_BACKGROUND_IMAGE_EXTENSIONS : HOME_BACKGROUND_VIDEO_EXTENSIONS
	return path.includes('.') && allowed.includes(extension)
}

const LAUNCHER_ERROR_LABEL = /^(?:Invalid input|Error):\s*/

/** Drops the launcher's English error label so only the import's own reason is shown. */
export function homeBackgroundErrorReason(message: string): string {
	const reason = message.replace(LAUNCHER_ERROR_LABEL, '').trim()
	return reason || message
}
