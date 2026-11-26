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
