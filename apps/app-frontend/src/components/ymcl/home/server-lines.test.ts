import assert from 'node:assert/strict'
import test from 'node:test'

import {
	AUTO_LINE,
	joinAddress,
	linePreferenceKey,
	readLinePreference,
	writeLinePreference,
} from './server-lines.ts'

function memoryStorage() {
	const values = new Map<string, string>()
	return {
		values,
		getItem: (key: string) => values.get(key) ?? null,
		setItem: (key: string, value: string) => void values.set(key, value),
		removeItem: (key: string) => void values.delete(key),
	}
}

const lines = [{ id: 'telecom' }, { id: 'backup' }]

test('line choice defaults to automatic and is kept per domain and server', () => {
	const storage = memoryStorage()
	assert.equal(readLinePreference(storage, 'd1', 's1', lines), AUTO_LINE)
	writeLinePreference(storage, 'd1', 's1', 'backup')
	assert.equal(readLinePreference(storage, 'd1', 's1', lines), 'backup')
	assert.equal(readLinePreference(storage, 'd1', 's2', lines), AUTO_LINE)
	assert.equal(readLinePreference(storage, 'd2', 's1', lines), AUTO_LINE)
	writeLinePreference(storage, 'd1', 's1', AUTO_LINE)
	assert.equal(storage.values.has(linePreferenceKey('d1', 's1')), false)
})

test('a pinned line the server dropped falls back to automatic', () => {
	const storage = memoryStorage()
	writeLinePreference(storage, 'd1', 's1', 'retired')
	assert.equal(readLinePreference(storage, 'd1', 's1', lines), AUTO_LINE)
	const broken = {
		getItem: () => {
			throw new Error('denied')
		},
	}
	assert.equal(readLinePreference(broken, 'd1', 's1', lines), AUTO_LINE)
})

test('direct-connect wins, then the chosen line, then the plain address', () => {
	assert.equal(joinAddress('127.0.0.1:4000', 'b.test', 'a.test'), '127.0.0.1:4000')
	assert.equal(joinAddress(null, ' b.test ', 'a.test'), 'b.test')
	assert.equal(joinAddress('', undefined, 'a.test'), 'a.test')
	assert.equal(joinAddress(null, null, '  '), undefined)
})
