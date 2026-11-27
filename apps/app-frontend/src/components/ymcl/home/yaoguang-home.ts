import type { InjectionKey, Ref } from 'vue'

/** Play stats of the chosen sub-server's installed pack, shown top right on the 瑶光天工 home. */
export interface YaoguangPlayStats {
	/** Total seconds played in the installed instance; null when nothing is installed. */
	playSeconds: number | null
	lastPlayed: Date | null
}

export const YAOGUANG_PLAY_STATS: InjectionKey<Ref<YaoguangPlayStats | null>> =
	Symbol('yaoguang-play-stats')

/** Rounds play time the way launchers show it: minutes under an hour, then hours with one decimal. */
export function playTimeParts(seconds: number): { value: number; unit: 'minutes' | 'hours' } {
	const safe = Math.max(0, seconds)
	if (safe < 3600) return { value: Math.floor(safe / 60), unit: 'minutes' }
	return { value: Math.round((safe / 3600) * 10) / 10, unit: 'hours' }
}

/** Id of the sub-server chosen in the launch bar; the home shows that server's background. */
export const YAOGUANG_SELECTED_SERVER: InjectionKey<Ref<string>> = Symbol('yaoguang-selected-server')

/** Window size the 瑶光天工 home overlay is laid out for (the launcher's default content area). */
export const YAOGUANG_DESIGN_SIZE = { width: 1216, height: 752 } as const

/**
 * Scale for the home overlay (header, headline, news, launch bar): grows with the
 * window so fullscreen keeps the same proportions, never shrinks below the design
 * size and stops at 1.75× so text and buttons stay reasonable on very large screens.
 */
export function yaoguangUiScale(width: number, height: number): number {
	if (!(width > 0) || !(height > 0)) return 1
	const fit = Math.min(width / YAOGUANG_DESIGN_SIZE.width, height / YAOGUANG_DESIGN_SIZE.height)
	return Math.round(Math.min(1.75, Math.max(1, fit)) * 1000) / 1000
}
