/** Largest skin or cape file the domain wardrobe accepts. */
export const MAX_TEXTURE_UPLOAD_BYTES = 200 * 1024

const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]

export type TextureUploadProblem =
	| { kind: 'not-png' }
	| { kind: 'too-large'; bytes: number }
	| { kind: 'wrong-size'; width: number; height: number }

/** Width and height from a PNG's IHDR chunk, or null when the bytes are not a PNG. */
export function readPngSize(bytes: Uint8Array): { width: number; height: number } | null {
	if (bytes.length < 24) return null
	if (PNG_SIGNATURE.some((value, index) => bytes[index] !== value)) return null
	const chunkType = String.fromCharCode(bytes[12], bytes[13], bytes[14], bytes[15])
	if (chunkType !== 'IHDR') return null
	const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
	return { width: view.getUint32(16), height: view.getUint32(20) }
}

function isSkinSize(width: number, height: number): boolean {
	return width === 64 && (height === 64 || height === 32)
}

function isCapeSize(width: number, height: number): boolean {
	return (width === 22 && height === 17) || (width % 64 === 0 && width > 0 && width === height * 2)
}

/**
 * Checks a file before it is sent to the wardrobe: it must be a PNG, at most
 * 200 KB, and shaped like a Minecraft skin (64×64 or 64×32) or cape.
 */
export function checkTextureUpload(
	bytes: Uint8Array,
	kind: 'skin' | 'cape',
): TextureUploadProblem | null {
	const size = readPngSize(bytes)
	if (!size) return { kind: 'not-png' }
	if (bytes.length > MAX_TEXTURE_UPLOAD_BYTES) return { kind: 'too-large', bytes: bytes.length }
	const fits =
		kind === 'skin' ? isSkinSize(size.width, size.height) : isCapeSize(size.width, size.height)
	return fits ? null : { kind: 'wrong-size', ...size }
}

/** Base64 for PNG bytes, encoded in chunks so large files don't overflow the argument limit. */
export function bytesToBase64(bytes: Uint8Array | ArrayLike<number>): string {
	const view = bytes instanceof Uint8Array ? bytes : Uint8Array.from(bytes)
	let binary = ''
	for (let offset = 0; offset < view.length; offset += 0x8000) {
		binary += String.fromCharCode(...view.subarray(offset, offset + 0x8000))
	}
	return btoa(binary)
}
