export type RateSample = { t: number; v: number }

/** Keeps a rolling window of progress samples; a value that goes backwards starts a new window. */
export function pushRateSample(
	samples: readonly RateSample[],
	t: number,
	v: number,
	windowMs = 6000,
): RateSample[] {
	const recent = samples.filter((point) => t - point.t <= windowMs)
	const last = recent.at(-1)
	if (last && v < last.v) return [{ t, v }]
	return [...recent, { t, v }]
}

/** Units per second across the window, or null until there is enough movement to estimate. */
export function estimateRate(samples: readonly RateSample[]): number | null {
	if (samples.length < 2) return null
	const first = samples[0]
	const last = samples[samples.length - 1]
	const seconds = (last.t - first.t) / 1000
	return seconds > 0.5 && last.v > first.v ? (last.v - first.v) / seconds : null
}

/** Seconds left at the current rate, or null when it cannot be estimated. */
export function remainingSeconds(
	rate: number | null,
	current: number | null,
	total: number | null,
): number | null {
	if (rate === null || rate <= 0 || current === null || total === null) return null
	const remaining = (total - current) / rate
	return Number.isFinite(remaining) && remaining >= 0 ? remaining : null
}
