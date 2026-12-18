import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
	appendLibraryPage,
	filterByName,
	filterLibrary,
	findDuplicateTexture,
	outfitWith,
	resolveTextureKind,
} from './domain-wardrobe.ts'

function png(width: number, height: number): Uint8Array {
	const bytes = new Uint8Array(64)
	bytes.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52])
	const view = new DataView(bytes.buffer)
	view.setUint32(16, width)
	view.setUint32(20, height)
	return bytes
}

const library = [
	{ id: 'a', hash: 'a', name: '夜行 Knight', entry_type: 'skin', url: '', uploader: 'Steve' },
	{ id: 'b', hash: 'b', name: '域庆披风', entry_type: 'cape', url: '' },
]

test('switches the kind only when the file fits just the other one', () => {
	assert.deepEqual(resolveTextureKind(png(64, 64), 'cape'), { kind: 'skin', problem: null })
	assert.deepEqual(resolveTextureKind(png(22, 17), 'skin'), { kind: 'cape', problem: null })
	assert.deepEqual(resolveTextureKind(png(64, 32), 'skin'), { kind: 'skin', problem: null })
	assert.deepEqual(resolveTextureKind(png(64, 32), 'cape'), { kind: 'cape', problem: null })
})

test('keeps the chosen kind when the file fits neither', () => {
	assert.deepEqual(resolveTextureKind(png(100, 30), 'cape'), {
		kind: 'cape',
		problem: { kind: 'wrong-size', width: 100, height: 30 },
	})
	assert.equal(resolveTextureKind(new Uint8Array(40), 'skin').problem?.kind, 'not-png')
})

test('filters by name, uploader and kind', () => {
	assert.equal(filterByName(library, '').length, 2)
	assert.deepEqual(
		filterByName(library, 'knight 夜').map((item) => item.id),
		['a'],
	)
	assert.deepEqual(
		filterLibrary(library, 'steve', 'all').map((item) => item.id),
		['a'],
	)
	assert.deepEqual(
		filterLibrary(library, '', 'cape').map((item) => item.id),
		['b'],
	)
})

test('appending a page skips repeated entries', () => {
	const next = [library[1], { ...library[0], id: 'c', hash: 'c' }]
	assert.deepEqual(
		appendLibraryPage(library, next).map((item) => item.id),
		['a', 'b', 'c'],
	)
})

test('finds duplicates in the wardrobe before the library', () => {
	const closet = { skins: [{ id: '1:a', name: '我的夜行', url: '', hash: 'a' }], capes: [] }
	assert.deepEqual(findDuplicateTexture(['x', 'a'], closet, library), {
		place: 'wardrobe',
		name: '我的夜行',
	})
	assert.deepEqual(findDuplicateTexture(['b'], closet, library), {
		place: 'library',
		entry: library[1],
	})
	assert.equal(findDuplicateTexture(['z'], closet, library), null)
})

test('a new item keeps the other slot as worn', () => {
	const equipped = { skin: { id: 's', url: '' }, cape_id: 'c' }
	assert.deepEqual(outfitWith(equipped, 'skin', 'n'), { skinId: 'n', capeId: 'c' })
	assert.deepEqual(outfitWith(equipped, 'cape', 'n'), { skinId: 's', capeId: 'n' })
	assert.deepEqual(outfitWith(null, 'cape', 'n'), { skinId: null, capeId: 'n' })
})
