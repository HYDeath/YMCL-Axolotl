import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
	bytesToBase64,
	checkTextureUpload,
	MAX_TEXTURE_UPLOAD_BYTES,
	readPngSize,
} from './skin-upload-validation.ts'

function png(width: number, height: number, totalBytes = 64): Uint8Array {
	const bytes = new Uint8Array(Math.max(totalBytes, 24))
	bytes.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52])
	const view = new DataView(bytes.buffer)
	view.setUint32(16, width)
	view.setUint32(20, height)
	return bytes
}

test('reads the PNG header size', () => {
	assert.deepEqual(readPngSize(png(64, 32)), { width: 64, height: 32 })
	assert.equal(readPngSize(new TextEncoder().encode('GIF89a not a png at all......')), null)
})

test('accepts 64×64 and 64×32 skins up to 200 KB', () => {
	assert.equal(checkTextureUpload(png(64, 64), 'skin'), null)
	assert.equal(checkTextureUpload(png(64, 32), 'skin'), null)
	assert.equal(checkTextureUpload(png(64, 64, MAX_TEXTURE_UPLOAD_BYTES), 'skin'), null)
})

test('rejects non-PNG files, oversized files and non-skin images', () => {
	const jpeg = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, ...new Array(40).fill(0)])
	assert.deepEqual(checkTextureUpload(jpeg, 'skin'), { kind: 'not-png' })
	assert.deepEqual(checkTextureUpload(png(64, 64, MAX_TEXTURE_UPLOAD_BYTES + 1), 'skin'), {
		kind: 'too-large',
		bytes: MAX_TEXTURE_UPLOAD_BYTES + 1,
	})
	assert.deepEqual(checkTextureUpload(png(1920, 1080), 'skin'), {
		kind: 'wrong-size',
		width: 1920,
		height: 1080,
	})
	assert.deepEqual(checkTextureUpload(png(128, 128), 'skin'), {
		kind: 'wrong-size',
		width: 128,
		height: 128,
	})
})

test('accepts cape layouts', () => {
	assert.equal(checkTextureUpload(png(64, 32), 'cape'), null)
	assert.equal(checkTextureUpload(png(22, 17), 'cape'), null)
	assert.equal(checkTextureUpload(png(128, 64), 'cape'), null)
	assert.deepEqual(checkTextureUpload(png(64, 64), 'cape'), {
		kind: 'wrong-size',
		width: 64,
		height: 64,
	})
})

test('bytesToBase64 encodes large files without overflowing the argument limit', () => {
	const bytes = new Uint8Array(200 * 1024).map((_, index) => index % 251)
	assert.equal(bytesToBase64(bytes), Buffer.from(bytes).toString('base64'))
	assert.equal(bytesToBase64([137, 80, 78, 71]), Buffer.from([137, 80, 78, 71]).toString('base64'))
})
