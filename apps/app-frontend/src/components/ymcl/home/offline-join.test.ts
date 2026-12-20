import assert from 'node:assert/strict'
import test from 'node:test'

import { isSiteOutage, lastJoinKey, readLastJoin, writeLastJoin } from './offline-join.ts'

function memoryStorage() {
	const values = new Map<string, string>()
	return {
		getItem: (key: string) => values.get(key) ?? null,
		setItem: (key: string, value: string) => void values.set(key, value),
	}
}

const join = {
	serverId: 'survival',
	serverName: 'Survival',
	instanceId: 'instance-1',
	address: 'play.example.test:25565',
}

test('the last join is remembered per domain and account', () => {
	const storage = memoryStorage()
	writeLastJoin(storage, 'site', 'player', join)
	assert.deepEqual(readLastJoin(storage, 'site', 'player'), join)
	assert.equal(readLastJoin(storage, 'site', 'other'), null)
	assert.equal(readLastJoin(storage, 'elsewhere', 'player'), null)
})

test('incomplete or damaged records are ignored', () => {
	const storage = memoryStorage()
	storage.setItem(lastJoinKey('site', 'player'), '{"serverId":"survival"}')
	assert.equal(readLastJoin(storage, 'site', 'player'), null)
	storage.setItem(lastJoinKey('site', 'player'), 'not json')
	assert.equal(readLastJoin(storage, 'site', 'player'), null)
})

test('only outages allow skipping the site, never a refusal', () => {
	assert.equal(isSiteOutage('Error fetching URL: error sending request for url'), true)
	assert.equal(isSiteOutage('HTTP 502 for GET https://domain.test/servers'), true)
	assert.equal(isSiteOutage('HTTP 403 for GET https://domain.test/servers'), false)
	assert.equal(isSiteOutage('HTTP 404 for GET https://domain.test/servers'), false)
	assert.equal(isSiteOutage('The server pack changed. Check for updates and try again.'), false)
})
