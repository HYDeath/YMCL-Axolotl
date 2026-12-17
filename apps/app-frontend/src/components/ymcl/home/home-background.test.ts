import assert from 'node:assert/strict'
import test from 'node:test'

import { effectScope, nextTick, ref } from 'vue'

import {
	acceptsHomeBackgroundFile,
	allowsServerVideo,
	customHomeMedia,
	DEFAULT_HOME_BACKGROUND,
	homeBackgroundErrorReason,
	homeBackgroundMime,
	homeBackgroundOverlay,
	normalizeHomeBackground,
	parseHomeBackground,
} from './home-background.ts'
import { useHomeBackgroundMedia } from './use-home-background.ts'

const image = 'image-0123456789abcdef.png'
const video = 'video-0123456789abcdef.webm'

test('stored preferences are validated and fall back to the server background', () => {
	assert.deepEqual(parseHomeBackground(null), DEFAULT_HOME_BACKGROUND)
	assert.deepEqual(parseHomeBackground('{oops'), DEFAULT_HOME_BACKGROUND)
	assert.deepEqual(normalizeHomeBackground({ mode: 'video', video, dim: 120, blur: -3 }), {
		mode: 'video',
		image: null,
		video,
		imageLabel: null,
		videoLabel: null,
		dim: 85,
		blur: 0,
	})
	assert.equal(normalizeHomeBackground({ mode: 'image' }).mode, 'server')
	assert.equal(normalizeHomeBackground({ mode: 'image', image: '../etc/passwd' }).image, null)
	assert.equal(normalizeHomeBackground({ mode: 'weird' }).mode, 'server')
	assert.equal(normalizeHomeBackground({ mode: 'static', dim: '40' }).dim, null)
	assert.equal(normalizeHomeBackground({ video, videoLabel: ' clip.mp4 ' }).videoLabel, 'clip.mp4')
	assert.equal(normalizeHomeBackground({ imageLabel: 'orphan.png' }).imageLabel, null)
})

test('only the chosen mode decides the custom file and server video playback', () => {
	const both = normalizeHomeBackground({ mode: 'image', image, video })
	assert.deepEqual(customHomeMedia(both), { kind: 'image', name: image })
	assert.deepEqual(customHomeMedia({ ...both, mode: 'video' }), { kind: 'video', name: video })
	assert.equal(customHomeMedia({ ...both, mode: 'static' }), null)
	assert.equal(allowsServerVideo({ ...both, mode: 'server' }), true)
	assert.equal(allowsServerVideo({ ...both, mode: 'static' }), false)
	assert.equal(allowsServerVideo(both), false)
	assert.equal(homeBackgroundOverlay(DEFAULT_HOME_BACKGROUND, 35), 0.35)
	assert.equal(homeBackgroundOverlay({ ...both, dim: 0 }, 35), 0)
})

test('picked files are checked by extension and served with a matching type', () => {
	assert.equal(acceptsHomeBackgroundFile('image', '/a/b/Photo.JPEG'), true)
	assert.equal(acceptsHomeBackgroundFile('image', 'C:\\pics\\a.gif'), false)
	assert.equal(acceptsHomeBackgroundFile('video', '/a/clip.webm'), true)
	assert.equal(acceptsHomeBackgroundFile('video', '/a/mp4'), false)
	assert.equal(homeBackgroundMime(image), 'image/png')
	assert.equal(homeBackgroundMime('image-0123456789abcdef.jpg'), 'image/jpeg')
	assert.equal(homeBackgroundMime(video), 'video/webm')
})

test('a new background replaces the old one only once it is loaded', async () => {
	const media = ref<{ kind: 'image' | 'video'; name: string } | null>({
		kind: 'image',
		name: image,
	})
	const released: string[] = []
	let resolveNext: (url: string) => void = () => {}
	const scope = effectScope()
	const loaded = scope.run(() =>
		useHomeBackgroundMedia(
			media,
			(target) =>
				target.name === image
					? Promise.resolve('blob:first')
					: new Promise<string>((resolve) => (resolveNext = resolve)),
			(url) => released.push(url),
		),
	)!
	await new Promise((resolve) => setTimeout(resolve, 0))
	assert.equal(loaded.value?.url, 'blob:first')

	media.value = { kind: 'video', name: video }
	await nextTick()
	assert.equal(loaded.value?.url, 'blob:first')
	resolveNext('blob:second')
	await new Promise((resolve) => setTimeout(resolve, 0))
	assert.equal(loaded.value?.url, 'blob:second')
	assert.deepEqual(released, ['blob:first'])

	media.value = null
	await nextTick()
	assert.equal(loaded.value, null)
	assert.deepEqual(released, ['blob:first', 'blob:second'])
	scope.stop()
})

test('a missing file clears the custom background and reports the error', async () => {
	const errors: unknown[] = []
	const scope = effectScope()
	const loaded = scope.run(() =>
		useHomeBackgroundMedia(
			ref({ kind: 'video' as const, name: video }),
			() => Promise.reject(new Error('gone')),
			() => {},
			(error) => errors.push(error),
		),
	)!
	await new Promise((resolve) => setTimeout(resolve, 0))
	assert.equal(loaded.value, null)
	assert.equal(errors.length, 1)
	scope.stop()
})

test('import errors show only the reason, without the launcher label', () => {
	assert.equal(
		homeBackgroundErrorReason('Invalid input: 文件内容与扩展名不符，可能已损坏或不是所选格式'),
		'文件内容与扩展名不符，可能已损坏或不是所选格式',
	)
	assert.equal(
		homeBackgroundErrorReason('Invalid input: 背景视频不能超过 200 MB'),
		'背景视频不能超过 200 MB',
	)
	assert.equal(
		homeBackgroundErrorReason('Invalid input: 背景图片仅支持 PNG、JPG 或 WebP 格式'),
		'背景图片仅支持 PNG、JPG 或 WebP 格式',
	)
	assert.equal(homeBackgroundErrorReason('Error: 无法读取所选文件'), '无法读取所选文件')
	assert.equal(
		homeBackgroundErrorReason('I/O error: Permission denied'),
		'I/O error: Permission denied',
	)
	assert.equal(homeBackgroundErrorReason('Invalid input: '), 'Invalid input: ')
})
