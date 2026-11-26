import assert from 'node:assert/strict'
import test from 'node:test'

import { estimateRate, pushRateSample, remainingSeconds } from './yaoguang-dock-rate.ts'

test('rate needs movement across more than half a second', () => {
	let samples = pushRateSample([], 0, 0)
	assert.equal(estimateRate(samples), null)
	samples = pushRateSample(samples, 400, 100)
	assert.equal(estimateRate(samples), null)
	samples = pushRateSample(samples, 2000, 1000)
	assert.equal(estimateRate(samples), 500)
})

test('old samples leave the window and a reset starts over', () => {
	let samples = pushRateSample([], 0, 0, 3000)
	samples = pushRateSample(samples, 1000, 100, 3000)
	samples = pushRateSample(samples, 5000, 900, 3000)
	assert.deepEqual(
		samples.map((point) => point.t),
		[5000],
	)
	samples = pushRateSample(samples, 6000, 1100, 3000)
	samples = pushRateSample(samples, 7000, 50, 3000)
	assert.deepEqual(samples, [{ t: 7000, v: 50 }])
})

test('remaining time uses the current rate', () => {
	assert.equal(remainingSeconds(500, 1000, 6000), 10)
	assert.equal(remainingSeconds(null, 1000, 6000), null)
	assert.equal(remainingSeconds(0, 1000, 6000), null)
	assert.equal(remainingSeconds(500, 7000, 6000), null)
})
