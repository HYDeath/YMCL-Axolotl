import assert from 'node:assert/strict'
import { test } from 'node:test'

import { playTimeParts } from './yaoguang-home.ts'

test('play time is shown in minutes under an hour', () => {
	assert.deepEqual(playTimeParts(0), { value: 0, unit: 'minutes' })
	assert.deepEqual(playTimeParts(59), { value: 0, unit: 'minutes' })
	assert.deepEqual(playTimeParts(3599), { value: 59, unit: 'minutes' })
})

test('play time is shown in hours with one decimal from an hour on', () => {
	assert.deepEqual(playTimeParts(3600), { value: 1, unit: 'hours' })
	assert.deepEqual(playTimeParts(5400), { value: 1.5, unit: 'hours' })
	assert.deepEqual(playTimeParts(360000), { value: 100, unit: 'hours' })
})

test('negative values are treated as zero', () => {
	assert.deepEqual(playTimeParts(-5), { value: 0, unit: 'minutes' })
})

test('overlay scale grows with the window, never below 1 and at most 1.75', async () => {
	const { yaoguangUiScale } = await import('./yaoguang-home.ts')
	assert.equal(yaoguangUiScale(1216, 752), 1)
	assert.equal(yaoguangUiScale(1000, 700), 1)
	assert.equal(yaoguangUiScale(2000, 1255), 1.645)
	assert.equal(yaoguangUiScale(2432, 900), 1.197)
	assert.equal(yaoguangUiScale(5120, 2880), 1.75)
	assert.equal(yaoguangUiScale(0, 0), 1)
})
