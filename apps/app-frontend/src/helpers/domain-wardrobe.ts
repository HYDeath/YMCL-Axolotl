import { checkTextureUpload, type TextureUploadProblem } from './skin-upload-validation.ts'
import type { YmclCloset, YmclLibraryEntry, YmclSkinFeatures } from './ymcl.ts'

export type TextureKind = 'skin' | 'cape'
export type TextureVisibility = 'private' | 'public'

export const NO_SKIN_FEATURES: YmclSkinFeatures = {
	visibility: false,
	uploads: false,
	library_search: false,
	public_upload: false,
}

/**
 * Checks a file as the kind the player chose and, when it only fits the other
 * kind, switches to that one. 64×32 fits both, so the player's choice stands.
 */
export function resolveTextureKind(
	bytes: Uint8Array,
	preferred: TextureKind,
): { kind: TextureKind; problem: TextureUploadProblem | null } {
	const problem = checkTextureUpload(bytes, preferred)
	if (problem?.kind !== 'wrong-size') return { kind: preferred, problem }
	const other = preferred === 'skin' ? 'cape' : 'skin'
	return checkTextureUpload(bytes, other) === null
		? { kind: other, problem: null }
		: { kind: preferred, problem }
}

export function isCapeEntry(entry: { entry_type?: string | null }): boolean {
	return entry.entry_type === 'cape'
}

function matchesWords(text: string, query: string): boolean {
	const haystack = text.toLowerCase()
	return query
		.toLowerCase()
		.split(/\s+/)
		.every((word) => haystack.includes(word))
}

export function filterByName<T extends { name?: string | null }>(
	items: readonly T[],
	query: string,
): T[] {
	return items.filter((item) => matchesWords(item.name ?? '', query))
}

export function filterLibrary(
	items: readonly YmclLibraryEntry[],
	query: string,
	kind: TextureKind | 'all',
): YmclLibraryEntry[] {
	return items.filter(
		(item) =>
			(kind === 'all' || isCapeEntry(item) === (kind === 'cape')) &&
			matchesWords(`${item.name ?? ''} ${item.uploader ?? ''}`, query),
	)
}

/** Appends a page, dropping entries a shifted page boundary repeats. */
export function appendLibraryPage(
	items: readonly YmclLibraryEntry[],
	page: readonly YmclLibraryEntry[],
): YmclLibraryEntry[] {
	const known = new Set(items.map((item) => item.id))
	return [...items, ...page.filter((item) => !known.has(item.id))]
}

export type TextureDuplicate =
	{ place: 'wardrobe'; name: string } | { place: 'library'; entry: YmclLibraryEntry }

/** Finds a texture with one of these hashes in the wardrobe, then in the loaded library. */
export function findDuplicateTexture(
	hashes: readonly string[],
	closet: Pick<YmclCloset, 'skins' | 'capes'>,
	library: readonly YmclLibraryEntry[],
): TextureDuplicate | null {
	const owned = [...closet.skins, ...closet.capes].find(
		(item) => item.hash && hashes.includes(item.hash),
	)
	if (owned) return { place: 'wardrobe', name: owned.name ?? '' }
	const entry = library.find((item) => hashes.includes(item.hash ?? item.id))
	return entry ? { place: 'library', entry } : null
}

/** The outfit after putting on one new item and keeping the other slot as worn. */
export function outfitWith(
	equipped: YmclCloset['equipped'],
	kind: TextureKind,
	itemId: string,
): { skinId: string | null; capeId: string | null } {
	return {
		skinId: kind === 'skin' ? itemId : (equipped?.skin?.id ?? null),
		capeId: kind === 'cape' ? itemId : (equipped?.cape_id ?? null),
	}
}
