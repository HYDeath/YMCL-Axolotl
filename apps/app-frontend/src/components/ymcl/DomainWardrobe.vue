<script setup lang="ts">
import {
	CheckIcon,
	EditIcon,
	GlobeIcon,
	LockIcon,
	PlusIcon,
	SearchIcon,
	SpinnerIcon,
	TrashIcon,
} from '@modrinth/assets'
import {
	ButtonStyled,
	Chips,
	commonMessages,
	ConfirmModal,
	defineMessages,
	injectNotificationManager,
	NavTabs,
	NewModal,
	StyledInput,
	useVIntl,
} from '@modrinth/ui'
import SkinPreviewRenderer from '@modrinth/ui/src/components/skin/SkinPreviewRenderer.vue'
import { computedAsync, useEventListener, watchDebounced } from '@vueuse/core'
import { computed, onMounted, ref, useTemplateRef, watch } from 'vue'

import FullBodySkin from '@/components/ui/skin/FullBodySkin.vue'
import steve from '@/assets/skins/steve.png?inline'
import { refreshRole, roleAppearance } from '@/helpers/role-appearance'
import DomainCapeThumb from '@/components/ymcl/DomainCapeThumb.vue'
import DomainTextureUploadModal, {
	type TextureUploadResult,
} from '@/components/ymcl/DomainTextureUploadModal.vue'
import DomainTextureUploads from '@/components/ymcl/DomainTextureUploads.vue'
import {
	appendLibraryPage,
	filterByName,
	filterLibrary,
	isCapeEntry,
	NO_SKIN_FEATURES,
	outfitWith,
	type TextureKind,
} from '@/helpers/domain-wardrobe'
import { skinBlobUrlMap } from '@/helpers/rendering/batch-skin-renderer'
import { generateSkinPreviews } from '@/helpers/rendering/skin-preview-renderer'
import {
	bytesToBase64,
	MAX_TEXTURE_NAME_LENGTH,
	normalizeTextureName,
} from '@/helpers/skin-upload-validation'
import { normalize_skin_texture, type Skin, type SkinModel } from '@/helpers/skins'
import {
	ymcl,
	type YmclCloset,
	type YmclClosetCape,
	type YmclClosetSkin,
	ymclErrorMessage,
	type YmclLibraryEntry,
	type YmclLibraryQuery,
	type YmclSkinProfile,
	type YmclUploadedTexture,
} from '@/helpers/ymcl'

const props = defineProps<{
	domainId: string
	domainName: string
	accountName: string
}>()

const { formatMessage } = useVIntl()
const notifications = injectNotificationManager()
const { addNotification } = notifications

const messages = defineMessages({
	title: {
		id: 'app.skins.domain.title',
		defaultMessage: 'Domain wardrobe',
	},
	domainBadge: {
		id: 'app.skins.domain.badge',
		defaultMessage: 'Managed by {domain}',
	},
	profileLabel: {
		id: 'app.skins.domain.profile-label',
		defaultMessage: 'Character',
	},
	skinsTab: {
		id: 'app.skins.domain.tabs.skins',
		defaultMessage: 'Skins',
	},
	capesTab: {
		id: 'app.skins.domain.tabs.capes',
		defaultMessage: 'Capes',
	},
	libraryTab: {
		id: 'app.skins.domain.tabs.library',
		defaultMessage: 'Library',
	},
	applyButton: {
		id: 'app.skins.domain.apply-button',
		defaultMessage: 'Apply',
	},
	resetButton: {
		id: 'app.skins.domain.reset-button',
		defaultMessage: 'Reset',
	},
	uploadButton: {
		id: 'app.skins.domain.upload-button',
		defaultMessage: 'Upload skin',
	},
	uploadCapeButton: {
		id: 'app.skins.domain.upload-cape-button',
		defaultMessage: 'Upload cape',
	},
	collectButton: {
		id: 'app.skins.domain.collect-button',
		defaultMessage: 'Add to wardrobe',
	},
	collectedNotice: {
		id: 'app.skins.domain.collected-select-notice',
		defaultMessage: 'Added to your wardrobe. Apply it to put it on.',
	},
	loadMoreButton: {
		id: 'app.skins.domain.load-more-button',
		defaultMessage: 'Load more',
	},
	emptyLibrary: {
		id: 'app.skins.domain.empty-library',
		defaultMessage: 'The domain skin library is empty.',
	},
	noCapeCard: {
		id: 'app.skins.domain.no-cape',
		defaultMessage: 'No cape',
	},
	equippedBadge: {
		id: 'app.skins.domain.equipped-badge',
		defaultMessage: 'Equipped',
	},
	emptySkins: {
		id: 'app.skins.domain.empty-skins',
		defaultMessage: 'No skins in this domain wardrobe yet. Upload one or pick from the library.',
	},
	emptyCapesWithUpload: {
		id: 'app.skins.domain.empty-capes-upload',
		defaultMessage: 'No capes in this wardrobe yet. Upload one or pick from the library.',
	},
	loadFailed: {
		id: 'app.skins.domain.load-failed',
		defaultMessage: 'Failed to load the domain wardrobe: {message}',
	},
	retryButton: {
		id: 'app.skins.domain.retry-button',
		defaultMessage: 'Retry',
	},
	namePlaceholder: {
		id: 'app.skins.domain.upload.name-placeholder-required',
		defaultMessage: 'Give it a name (up to 32 characters)',
	},
	nameRequired: {
		id: 'app.skins.domain.upload.name-required',
		defaultMessage: 'Enter a name.',
	},
	renameAction: {
		id: 'app.skins.domain.rename.action',
		defaultMessage: 'Rename',
	},
	renameTitle: {
		id: 'app.skins.domain.rename.title',
		defaultMessage: 'Rename',
	},
	renameSave: {
		id: 'app.skins.domain.rename.save',
		defaultMessage: 'Save',
	},
	renameSuccess: {
		id: 'app.skins.domain.rename.success',
		defaultMessage: 'Renamed.',
	},
	renameFailed: {
		id: 'app.skins.domain.rename.failed',
		defaultMessage: 'Failed to rename: {message}',
	},
	uploadSuccess: {
		id: 'app.skins.domain.upload.success',
		defaultMessage: 'Skin added to your domain wardrobe.',
	},
	uploadCapeSuccess: {
		id: 'app.skins.domain.upload.cape-success',
		defaultMessage: 'Cape added to your domain wardrobe.',
	},
	deleteTitle: {
		id: 'app.skins.domain.remove.title',
		defaultMessage: 'Remove "{name}" from your wardrobe?',
	},
	deleteDescription: {
		id: 'app.skins.domain.remove.description',
		defaultMessage:
			'It only leaves your wardrobe on {domain}. Characters already wearing it keep it.',
	},
	deleteFailed: {
		id: 'app.skins.domain.remove.failed',
		defaultMessage: 'Failed to remove it: {message}',
	},
	removeAction: {
		id: 'app.skins.domain.remove.action',
		defaultMessage: 'Remove from wardrobe',
	},
	uploadsTab: {
		id: 'app.skins.domain.tabs.uploads',
		defaultMessage: 'My uploads',
	},
	searchPlaceholder: {
		id: 'app.skins.domain.search-placeholder',
		defaultMessage: 'Search by name',
	},
	searchLibraryPlaceholder: {
		id: 'app.skins.domain.search-library-placeholder',
		defaultMessage: 'Search by name or uploader',
	},
	noResults: {
		id: 'app.skins.domain.no-results',
		defaultMessage: 'Nothing matches your search.',
	},
	kindFilter: {
		id: 'app.skins.domain.library.kind-filter',
		defaultMessage: 'Type',
	},
	kindAll: {
		id: 'app.skins.domain.library.kind-all',
		defaultMessage: 'All',
	},
	sortLabel: {
		id: 'app.skins.domain.library.sort-label',
		defaultMessage: 'Sort by',
	},
	sortNew: {
		id: 'app.skins.domain.library.sort-new',
		defaultMessage: 'Newest',
	},
	sortHot: {
		id: 'app.skins.domain.library.sort-hot',
		defaultMessage: 'Most worn',
	},
	mine: {
		id: 'app.skins.domain.library.mine',
		defaultMessage: 'Uploaded by you',
	},
	uploader: {
		id: 'app.skins.domain.library.uploader',
		defaultMessage: 'By {name}',
	},
	uses: {
		id: 'app.skins.domain.library.uses',
		defaultMessage: '{count, plural, one {# wearing it} other {# wearing it}}',
	},
	publicBadge: {
		id: 'app.skins.domain.visibility.public',
		defaultMessage: 'Public',
	},
	privateBadge: {
		id: 'app.skins.domain.visibility.private',
		defaultMessage: 'Private',
	},
	uploadApplied: {
		id: 'app.skins.domain.upload.applied',
		defaultMessage: 'Uploaded and put on. Rejoin the server to see it.',
	},
	uploadNotApplied: {
		id: 'app.skins.domain.upload.not-applied',
		defaultMessage: 'It is in your wardrobe, but could not be put on: {message}',
	},
	publishRefused: {
		id: 'app.skins.domain.upload.publish-refused',
		defaultMessage: 'The site stored this upload as private, so other players cannot find it.',
	},
	equipFailed: {
		id: 'app.skins.domain.equip-failed',
		defaultMessage: 'Failed to apply: {message}',
	},
})

type TabKey = 'skins' | 'capes' | 'library' | 'uploads'
type LibrarySort = 'new' | 'hot'

/** Pages one search may load from a domain that cannot search by itself. */
const MAX_SEARCH_PAGES = 20

const closet = ref<YmclCloset | null>(null)
const profiles = ref<YmclSkinProfile[]>([])
const loading = ref(true)
const loadError = ref<string | null>(null)
const applying = ref(false)

const activeProfileId = ref<string | null>(null)
const selectedSkinId = ref<string | null>(null)
const selectedCapeId = ref<string | null>(null)
const activeTab = ref<TabKey>('skins')

/** WebGL-baked front renders (blob URLs) keyed by closet/library item id. */
const skinPreviews = ref(new Map<string, string>())
/** Cape textures as data URLs (raw fetch — capes are not skins), keyed by cape id. */
const capeDataUrls = ref(new Map<string, string>())

const libraryItems = ref<YmclLibraryEntry[]>([])
const libraryPage = ref(0)
const libraryHasMore = ref(false)
const libraryLoading = ref(false)
const libraryLoaded = ref(false)
const collectingId = ref<string | null>(null)
const searchQuery = ref('')
const libraryKind = ref<TextureKind | 'all'>('all')
const librarySort = ref<LibrarySort>('new')
/** A library entry shown in the large preview without being in the wardrobe. */
const libraryPreview = ref<YmclLibraryEntry | null>(null)
/** Supersedes a running library load when the filters change. */
let libraryRequest = 0
let loadedLibraryQuery = ''

const features = ref(NO_SKIN_FEATURES)
const uploads = ref<YmclUploadedTexture[]>([])
const uploadsLoading = ref(false)

const uploadModal = useTemplateRef<InstanceType<typeof DomainTextureUploadModal>>('uploadModal')
const deleteModal = useTemplateRef<InstanceType<typeof ConfirmModal>>('deleteModal')

const renameModal = useTemplateRef<InstanceType<typeof NewModal>>('renameModal')
const renameTarget = ref<{ kind: 'skins' | 'capes'; id: string } | null>(null)
const renameValue = ref('')
const renameError = ref<string | null>(null)
const renaming = ref(false)
const itemToDelete = ref<{ id: string; name: string } | null>(null)

const activeProfile = computed(
	() => profiles.value.find((profile) => profile.id === activeProfileId.value) ?? null,
)

const visibleRole = computed(() =>
	roleAppearance(props.domainId, activeProfile.value?.name ?? props.accountName),
)

const equipped = computed(() => closet.value?.equipped ?? null)

const selectedSkin = computed(() => {
	const listed = closet.value?.skins.find((skin) => skin.id === selectedSkinId.value)
	if (listed) return listed
	// 已装备的皮肤可能不在衣柜清单（历史外置纹理），仍可预览。
	if (equipped.value?.skin && selectedSkinId.value === equipped.value.skin.id)
		return equipped.value.skin
	return null
})

const selectedCape = computed(
	() => closet.value?.capes.find((cape) => cape.id === selectedCapeId.value) ?? null,
)

const hasPendingChange = computed(
	() =>
		(selectedSkin.value?.id ?? null) !== (equipped.value?.skin?.id ?? null) ||
		(selectedCape.value?.id ?? null) !== (equipped.value?.cape_id ?? null),
)

const visibleSkins = computed(() => filterByName(closet.value?.skins ?? [], searchQuery.value))
const visibleCapes = computed(() => filterByName(closet.value?.capes ?? [], searchQuery.value))
const visibleLibrary = computed(() =>
	features.value.library_search
		? libraryItems.value
		: filterLibrary(libraryItems.value, searchQuery.value, libraryKind.value),
)
const isLibraryFiltered = computed(
	() => searchQuery.value.trim() !== '' || libraryKind.value !== 'all',
)
/** Visibility of the player's own uploads, by texture hash. */
const uploadVisibility = computed(
	() => new Map(uploads.value.map((upload) => [upload.hash, upload.public])),
)

async function skinTextureOrEmpty(url: string | undefined): Promise<string> {
	if (!url) return ''
	try {
		return await toDataUrl(url)
	} catch {
		return ''
	}
}

const wornSkinTexture = computedAsync(async () => {
	const role = visibleRole.value
	return (await skinTextureOrEmpty(equipped.value?.skin?.url)) || role?.texture || steve
}, steve)
const wornCapeTexture = computed(() => capeDataUrls.value.get(equipped.value?.cape_id ?? ''))

const previewTexture = computedAsync(async () => {
	const role = visibleRole.value
	const entry = libraryPreview.value
	return (
		(await skinTextureOrEmpty(
			entry && !isCapeEntry(entry) ? entry.url : selectedSkin.value?.url,
		)) ||
		role?.texture ||
		steve
	)
}, '')

const previewCape = computed(() => {
	const entry = libraryPreview.value
	const id = entry && isCapeEntry(entry) ? entry.id : selectedCape.value?.id
	return id ? capeDataUrls.value.get(id) : undefined
})

function knownVariant(variant: string | null | undefined): 'SLIM' | 'CLASSIC' | undefined {
	return variant === 'SLIM' || variant === 'CLASSIC' ? variant : undefined
}

const previewVariant = computed(() => {
	const entry = libraryPreview.value
	return (
		knownVariant(entry && !isCapeEntry(entry) ? entry.variant : selectedSkin.value?.variant) ??
		visibleRole.value?.variant
	)
})

async function toDataUrl(url: string): Promise<string> {
	const bytes = await normalize_skin_texture(url)
	return `data:image/png;base64,${bytesToBase64(bytes)}`
}

/**
 * Bakes proper 3D previews through the shared WebGL pipeline the local skin
 * page uses. A newer run cancels the previous one, so every run covers the
 * wardrobe, the loaded library and the uploads; finished previews are cached.
 */
async function buildPreviews() {
	const mapped: { key: string; skin: Skin }[] = []

	const mapSkin = (id: string, entry: YmclClosetSkin | YmclLibraryEntry | YmclUploadedTexture) => {
		const variant: SkinModel =
			entry.variant === 'SLIM' || entry.variant === 'CLASSIC' ? entry.variant : 'UNKNOWN'
		const textureKey = `ymcl:${id}`
		mapped.push({
			key: `${textureKey}+${variant}+no-cape`,
			skin: {
				texture_key: textureKey,
				name: entry.name ?? undefined,
				variant,
				cape_id: undefined,
				texture: entry.url,
				source: 'custom_external',
				is_equipped: false,
			},
		})
	}

	for (const skin of closet.value?.skins ?? []) mapSkin(skin.id, skin)
	for (const entry of libraryItems.value) if (!isCapeEntry(entry)) mapSkin(entry.id, entry)
	for (const upload of uploads.value) if (!isCapeEntry(upload)) mapSkin(upload.hash, upload)

	if (mapped.length > 0) {
		await generateSkinPreviews(
			mapped.map((entry) => entry.skin),
			[],
		)
	}

	const previews = new Map(skinPreviews.value)
	for (const entry of mapped) {
		const baked = skinBlobUrlMap.get(entry.key)
		if (baked) previews.set(entry.key.slice('ymcl:'.length).split('+')[0], baked.forwards)
	}
	skinPreviews.value = previews
}

async function loadCapeTextures(entries: { id: string; url: string }[]) {
	const loaded = await Promise.all(
		entries
			.filter((entry) => !capeDataUrls.value.has(entry.id))
			.map(async (entry) => {
				try {
					return [entry.id, await ymcl.skinTexture(entry.url)] as const
				} catch {
					// Cape thumbnail missing; the card stays empty.
					return null
				}
			}),
	)
	capeDataUrls.value = new Map([...capeDataUrls.value, ...loaded.filter((entry) => entry !== null)])
}

let requestId = 0
async function load() {
	const request = ++requestId
	loading.value = true
	loadError.value = null
	try {
		const roles = (await ymcl.skinProfiles(props.domainId)) ?? []
		if (request !== requestId) return
		profiles.value = roles
		for (const role of roles) void refreshRole(props.domainId, role.name)
		if (!activeProfileId.value || !profiles.value.some((p) => p.id === activeProfileId.value)) {
			activeProfileId.value =
				profiles.value.find((p) => p.name.toLowerCase() === props.accountName.toLowerCase())?.id ??
				profiles.value.find((profile) => profile.current)?.id ??
				profiles.value[0]?.id ??
				null
		}
		if (!activeProfileId.value) {
			throw new Error('The domain did not return any Minecraft profiles')
		}
		const wardrobe = await ymcl.skinCloset(props.domainId, activeProfileId.value)
		if (request !== requestId) return
		closet.value = wardrobe
		selectedSkinId.value = wardrobe.equipped?.skin?.id ?? null
		selectedCapeId.value = wardrobe.equipped?.cape_id ?? null
		void buildPreviews()
		void loadCapeTextures(wardrobe.capes)
	} catch (error) {
		if (request === requestId) loadError.value = ymclErrorMessage(error)
	} finally {
		if (request === requestId) loading.value = false
	}
}

useEventListener(window, 'focus', () => {
	if (!loading.value && !applying.value && !hasPendingChange.value && !libraryPreview.value)
		void load()
})

function switchProfile(profileId: string) {
	if (profileId && profileId !== activeProfileId.value) {
		activeProfileId.value = profileId
		closet.value = null
		libraryPreview.value = null
		void load()
	}
}

function selectSkin(skin: YmclClosetSkin) {
	libraryPreview.value = null
	selectedSkinId.value = skin.id
}

function selectCape(cape: YmclClosetCape | null) {
	libraryPreview.value = null
	selectedCapeId.value = cape?.id ?? null
}

function resetSelection() {
	selectedSkinId.value = closet.value?.equipped?.skin?.id ?? null
	selectedCapeId.value = closet.value?.equipped?.cape_id ?? null
}

async function applySelection() {
	if (!activeProfileId.value || applying.value || !hasPendingChange.value) return
	applying.value = true
	try {
		const next = await ymcl.skinEquip(
			props.domainId,
			activeProfileId.value,
			selectedSkinId.value,
			selectedCapeId.value,
		)
		if (closet.value) {
			closet.value.equipped = next
			if (activeProfile.value) void refreshRole(props.domainId, activeProfile.value.name)
		}
	} catch (error) {
		addNotification({
			type: 'error',
			title: formatMessage(messages.title),
			text: formatMessage(messages.equipFailed, { message: ymclErrorMessage(error) }),
		})
	} finally {
		applying.value = false
	}
}

function serverLibraryQuery(): YmclLibraryQuery | undefined {
	if (!features.value.library_search) return undefined
	return {
		q: searchQuery.value.trim(),
		kind: libraryKind.value === 'all' ? undefined : libraryKind.value,
		sort: librarySort.value,
	}
}

async function loadLibrary(reset = false) {
	if (libraryLoading.value && !reset) return
	const request = ++libraryRequest
	if (reset) {
		libraryPage.value = 0
		libraryHasMore.value = false
	}
	libraryLoading.value = true
	const query = serverLibraryQuery()
	try {
		let pagesLeft = MAX_SEARCH_PAGES
		do {
			const page = libraryPage.value + 1
			const result = await ymcl.skinLibrary(props.domainId, page, 24, query)
			if (request !== libraryRequest) return
			libraryItems.value =
				page === 1 ? result.items : appendLibraryPage(libraryItems.value, result.items)
			libraryPage.value = page
			libraryHasMore.value = result.has_more
			libraryLoaded.value = true
			loadedLibraryQuery = JSON.stringify(query)
			void loadCapeTextures(result.items.filter(isCapeEntry))
			void buildPreviews()
			pagesLeft--
		} while (!query && isLibraryFiltered.value && libraryHasMore.value && pagesLeft > 0)
	} catch (error) {
		if (request !== libraryRequest) return
		addNotification({
			type: 'error',
			title: formatMessage(messages.title),
			text: ymclErrorMessage(error),
		})
	} finally {
		if (request === libraryRequest) libraryLoading.value = false
	}
}

/** Applies the library filters: the site searches when it can, otherwise the remaining pages load. */
function refreshLibrary() {
	if (activeTab.value !== 'library') return
	if (!libraryLoaded.value || JSON.stringify(serverLibraryQuery()) !== loadedLibraryQuery) {
		void loadLibrary(true)
	} else if (!features.value.library_search && isLibraryFiltered.value && libraryHasMore.value) {
		void loadLibrary()
	}
}

watchDebounced([searchQuery, libraryKind, librarySort], refreshLibrary, { debounce: 400 })

async function loadUploads() {
	if (!features.value.uploads) return
	uploadsLoading.value = true
	try {
		const items = await ymcl.skinUploads(props.domainId)
		uploads.value = items
		void loadCapeTextures(items.filter(isCapeEntry).map(({ hash, url }) => ({ id: hash, url })))
		void buildPreviews()
	} catch (error) {
		addNotification({
			type: 'error',
			title: formatMessage(messages.uploadsTab),
			text: ymclErrorMessage(error),
		})
	} finally {
		uploadsLoading.value = false
	}
}

async function loadFeatures() {
	try {
		features.value = await ymcl.skinFeatures(props.domainId)
	} catch (error) {
		console.warn('Failed to read the wardrobe functions of this domain', error)
	}
	await loadUploads()
}

/** Opens the wardrobe tab that holds an item and selects it, ready to be applied. */
function revealItem(kind: TextureKind, itemId: string) {
	switchTab(kind === 'cape' ? 'capes' : 'skins')
	searchQuery.value = ''
	if (kind === 'cape') selectedCapeId.value = itemId
	else selectedSkinId.value = itemId
}

async function collectEntry(entry: YmclLibraryEntry) {
	if (!activeProfileId.value || collectingId.value) return
	collectingId.value = entry.id
	try {
		const { skin } = await ymcl.skinCollect(
			props.domainId,
			activeProfileId.value,
			entry.hash ?? entry.id,
			entry.name ?? undefined,
		)
		addNotification({ type: 'success', title: formatMessage(messages.collectedNotice) })
		await load()
		revealItem(isCapeEntry(entry) ? 'cape' : 'skin', skin.id)
	} catch (error) {
		addNotification({
			type: 'error',
			title: formatMessage(messages.title),
			text: ymclErrorMessage(error),
		})
	} finally {
		collectingId.value = null
	}
}

function collectUpload(upload: YmclUploadedTexture) {
	void collectEntry({ ...upload, id: upload.hash })
}

const uploadKindForTab = computed<TextureKind>(() =>
	activeTab.value === 'capes' ? 'cape' : 'skin',
)

/**
 * Takes a file dropped onto the Skins page. It opens this wardrobe's upload
 * dialog (cape upload when the Capes tab is showing) instead of the local
 * skin editor, so the file is uploaded to the domain.
 */
async function acceptDroppedFile(path: string) {
	await uploadModal.value?.acceptDroppedFile(path, uploadKindForTab.value)
}

defineExpose({ acceptDroppedFile })

async function putOn(kind: TextureKind, itemId: string): Promise<boolean> {
	if (!activeProfileId.value) return false
	const outfit = outfitWith(equipped.value, kind, itemId)
	try {
		await ymcl.skinEquip(props.domainId, activeProfileId.value, outfit.skinId, outfit.capeId)
		return true
	} catch (error) {
		console.error('[skin upload]', error)
		addNotification({
			type: 'warning',
			title: formatMessage(messages.title),
			text: formatMessage(messages.uploadNotApplied, { message: ymclErrorMessage(error) }),
		})
		return false
	}
}

async function onUploaded(result: TextureUploadResult) {
	if (result.publishRefused) {
		addNotification({
			type: 'warning',
			title: formatMessage(messages.title),
			text: formatMessage(messages.publishRefused),
		})
	}
	if (!result.apply) {
		addNotification({
			type: 'success',
			title: formatMessage(
				result.kind === 'cape' ? messages.uploadCapeSuccess : messages.uploadSuccess,
			),
		})
	} else if (await putOn(result.kind, result.item.id)) {
		addNotification({ type: 'success', title: formatMessage(messages.uploadApplied) })
	}
	libraryLoaded.value = false
	await Promise.all([load(), loadUploads()])
	revealItem(result.kind, result.item.id)
}

/** An edited or deleted upload also changes the wardrobe, the characters and the library. */
async function onUploadsChanged() {
	libraryLoaded.value = false
	await Promise.all([load(), loadUploads()])
}

function openRename(kind: 'skins' | 'capes', item: { id: string; name?: string | null }) {
	renameTarget.value = { kind, id: item.id }
	renameValue.value = item.name ?? ''
	renameError.value = null
	renameModal.value?.show()
}

async function saveRename() {
	const target = renameTarget.value
	if (!target || !activeProfileId.value || renaming.value) return
	const name = normalizeTextureName(renameValue.value)
	if (!name) {
		renameError.value = formatMessage(messages.nameRequired)
		return
	}
	renaming.value = true
	renameError.value = null
	try {
		await ymcl.skinRename(props.domainId, activeProfileId.value, target.kind, target.id, name)
		addNotification({ type: 'success', title: formatMessage(messages.renameSuccess) })
		renameModal.value?.hide()
		await load()
	} catch (error) {
		console.error('[skin rename]', error)
		renameError.value = formatMessage(messages.renameFailed, { message: ymclErrorMessage(error) })
	} finally {
		renaming.value = false
	}
}

function confirmDelete(item: { id: string; name?: string | null }) {
	itemToDelete.value = { id: item.id, name: item.name ?? item.id }
	deleteModal.value?.show()
}

async function deleteItem() {
	const item = itemToDelete.value
	if (!item || !activeProfileId.value) return
	try {
		await ymcl.skinDelete(props.domainId, activeProfileId.value, item.id)
		await load()
	} catch (error) {
		addNotification({
			type: 'error',
			title: formatMessage(messages.title),
			text: formatMessage(messages.deleteFailed, { message: ymclErrorMessage(error) }),
		})
	} finally {
		itemToDelete.value = null
	}
}

function switchTab(tab: TabKey) {
	if (tab === activeTab.value) return
	activeTab.value = tab
	searchQuery.value = ''
	libraryPreview.value = null
	refreshLibrary()
}

onMounted(() => {
	void load()
	void loadFeatures()
})

const tabs = computed<{ key: TabKey; label: string }[]>(() => [
	{ key: 'skins', label: formatMessage(messages.skinsTab) },
	{ key: 'capes', label: formatMessage(messages.capesTab) },
	{ key: 'library', label: formatMessage(messages.libraryTab) },
	...(features.value.uploads
		? [{ key: 'uploads' as const, label: formatMessage(messages.uploadsTab) }]
		: []),
])
const tabLinks = computed(() => tabs.value.map(({ key, label }) => ({ href: key, label })))

function kindFilterLabel(kind: TextureKind | 'all'): string {
	if (kind === 'all') return formatMessage(messages.kindAll)
	return formatMessage(kind === 'cape' ? messages.capesTab : messages.skinsTab)
}

function sortLabel(sort: LibrarySort): string {
	return formatMessage(sort === 'hot' ? messages.sortHot : messages.sortNew)
}

function libraryDetails(entry: YmclLibraryEntry): string {
	const details: string[] = []
	if (entry.mine) details.push(formatMessage(messages.mine))
	else if (entry.uploader) details.push(formatMessage(messages.uploader, { name: entry.uploader }))
	if (typeof entry.uses === 'number')
		details.push(formatMessage(messages.uses, { count: entry.uses }))
	return details.join(' · ')
}
</script>

<template>
	<div class="skin-layout box-border min-h-full p-4">
		<div v-if="loading && !closet" class="flex items-center justify-center pt-[20%]">
			<SpinnerIcon class="size-8 animate-spin text-secondary" />
		</div>
		<div v-else-if="loadError" class="flex flex-col items-center gap-4 pt-[18%]">
			<FullBodySkin
				v-if="visibleRole"
				class="h-64 w-32"
				:name="props.accountName"
				:texture="visibleRole.texture"
				:variant="visibleRole.variant"
			/>
			<p v-if="visibleRole" class="text-secondary">
				{{ activeProfile?.name ?? props.accountName }} · 上次同步的皮肤
			</p>
			<p class="m-0 max-w-md text-center text-secondary">
				{{ formatMessage(messages.loadFailed, { message: loadError }) }}
			</p>
			<ButtonStyled>
				<button @click="load">
					{{ formatMessage(messages.retryButton) }}
				</button>
			</ButtonStyled>
		</div>
		<template v-else-if="closet">
			<div class="sticky top-6 self-start p-2 pt-0">
				<h1 class="m-0 flex items-center gap-2 text-2xl font-bold">
					{{ formatMessage(messages.title) }}
				</h1>
				<p class="m-0 mt-1 text-sm text-secondary">
					{{ formatMessage(messages.domainBadge, { domain: props.domainName }) }}
				</p>
				<div
					class="ml-5 mt-4 flex h-[calc(80vh-8rem)] items-center justify-center max-[700px]:h-[calc(50vh-8rem)]"
				>
					<SkinPreviewRenderer
						:cape-src="previewCape"
						:texture-src="previewTexture || visibleRole?.texture || steve"
						:variant="previewVariant"
						:nametag="activeProfile?.name"
						:initial-rotation="Math.PI / 8"
					>
						<template v-if="hasPendingChange && !libraryPreview" #subtitle>
							<div class="flex flex-wrap items-center justify-center gap-2 px-2">
								<button
									class="flex h-10 min-w-0 cursor-pointer items-center justify-center gap-2 rounded-[14px] border-0 bg-surface-4 px-4 py-2.5 text-base font-semibold leading-5 text-contrast shadow-md transition-[filter,transform] duration-200 enabled:hover:brightness-[--hover-brightness] enabled:active:scale-95 disabled:cursor-not-allowed disabled:opacity-50"
									:disabled="applying"
									@click="resetSelection"
								>
									{{ formatMessage(messages.resetButton) }}
								</button>
								<button
									class="flex h-10 min-w-0 cursor-pointer items-center justify-center gap-2 rounded-[14px] border-0 bg-brand px-4 py-2.5 text-base font-semibold leading-5 text-contrast shadow-md transition-[filter,transform] duration-200 enabled:hover:brightness-[--hover-brightness] enabled:active:scale-95 disabled:cursor-not-allowed disabled:opacity-50"
									:disabled="applying"
									@click="applySelection"
								>
									<SpinnerIcon v-if="applying" class="animate-spin" />
									<CheckIcon v-else />
									{{ formatMessage(messages.applyButton) }}
								</button>
							</div>
						</template>
					</SkinPreviewRenderer>
				</div>
			</div>

			<div class="pt-2">
				<div class="mb-4 flex flex-wrap items-center justify-between gap-3">
					<NavTabs
						:active-index="tabs.findIndex((tab) => tab.key === activeTab)"
						:links="tabLinks"
						mode="local"
						@tab-click="(index: number) => switchTab(tabs[index].key)"
					/>
					<ButtonStyled color="brand">
						<button @click="uploadModal?.show(uploadKindForTab)">
							<PlusIcon />
							{{
								formatMessage(
									uploadKindForTab === 'cape' ? messages.uploadCapeButton : messages.uploadButton,
								)
							}}
						</button>
					</ButtonStyled>
				</div>

				<div
					v-if="activeTab !== 'uploads'"
					class="mb-4 flex flex-wrap items-center gap-x-6 gap-y-3"
				>
					<StyledInput
						v-model="searchQuery"
						:icon="SearchIcon"
						type="search"
						clearable
						:placeholder="
							formatMessage(
								activeTab === 'library' && features.library_search
									? messages.searchLibraryPlaceholder
									: messages.searchPlaceholder,
							)
						"
						wrapper-class="min-w-48 max-w-80 flex-1"
					/>
					<template v-if="activeTab === 'library'">
						<Chips
							v-model="libraryKind"
							:items="['all', 'skin', 'cape'] as (TextureKind | 'all')[]"
							:format-label="kindFilterLabel"
							:aria-label="formatMessage(messages.kindFilter)"
							size="small"
						/>
						<Chips
							v-if="features.library_search"
							v-model="librarySort"
							:items="['new', 'hot'] as LibrarySort[]"
							:format-label="sortLabel"
							:aria-label="formatMessage(messages.sortLabel)"
							size="small"
						/>
					</template>
				</div>

				<div v-if="activeTab === 'skins'">
					<div v-if="!searchQuery" class="mb-5">
						<div class="mb-3 flex items-center justify-between">
							<span class="font-semibold text-contrast">{{
								formatMessage(messages.profileLabel)
							}}</span>
							<button
								type="button"
								:disabled="loading || applying"
								class="border-0 bg-transparent text-sm text-brand cursor-pointer"
								@click="load"
							>
								同步官网皮肤
							</button>
						</div>
						<div class="grid grid-cols-[repeat(auto-fill,minmax(9rem,1fr))] gap-3">
							<button
								v-for="role in profiles"
								:key="role.id"
								type="button"
								:disabled="applying || loading"
								:aria-pressed="activeProfileId === role.id"
								class="flex min-w-0 flex-col items-center gap-2 rounded-2xl border-0 bg-bg-raised p-3 cursor-pointer hover:brightness-110"
								:class="activeProfileId === role.id ? 'ring-2 ring-brand' : ''"
								@click="switchProfile(role.id)"
							>
								<FullBodySkin
									class="h-32 w-16 drop-shadow-md"
									:name="role.name"
									:texture="
										roleAppearance(props.domainId, role.name)?.texture ??
										(activeProfileId === role.id ? wornSkinTexture : undefined)
									"
									:variant="roleAppearance(props.domainId, role.name)?.variant"
								/>
								<span class="max-w-full truncate text-sm font-semibold text-contrast">{{
									role.name
								}}</span>
								<span class="text-xs text-secondary">{{
									activeProfileId === role.id ? '当前预览' : '切换预览'
								}}</span>
							</button>
						</div>
					</div>
					<div
						v-if="closet.skins.length === 0"
						class="rounded-xl bg-bg-raised p-6 text-center text-secondary"
					>
						{{
							visibleRole
								? '上方显示角色当前穿着。上传或收藏的皮肤会出现在这里。'
								: formatMessage(messages.emptySkins)
						}}
					</div>
					<div
						v-else-if="visibleSkins.length === 0"
						class="rounded-xl bg-surface-2 p-6 text-center text-secondary"
					>
						{{ formatMessage(messages.noResults) }}
					</div>
					<div v-else class="grid grid-cols-[repeat(auto-fill,minmax(9rem,1fr))] gap-3">
						<button
							v-for="skin in visibleSkins"
							:key="skin.id"
							class="group relative m-0 flex cursor-pointer flex-col gap-2 border-0 bg-transparent p-1 text-left"
							@click="selectSkin(skin)"
						>
							<div
								class="relative aspect-[31/40] w-full min-w-0 overflow-hidden rounded-[20px] bg-bg-raised transition-all"
								:class="
									selectedSkinId === skin.id ? 'ring-2 ring-brand' : 'group-hover:brightness-110'
								"
							>
								<img
									v-if="skinPreviews.get(skin.id)"
									:src="skinPreviews.get(skin.id)"
									:alt="skin.name ?? skin.id"
									class="h-full w-full object-contain p-2"
								/>
								<div
									v-if="equipped?.skin?.id === skin.id"
									class="absolute top-2 left-2 flex items-center gap-1 rounded-full bg-brand px-2 py-0.5 text-xs font-semibold text-contrast"
								>
									<CheckIcon class="size-3" />
									{{ formatMessage(messages.equippedBadge) }}
								</div>
								<div
									v-if="uploadVisibility.has(skin.hash ?? '')"
									class="absolute top-2 right-2 flex size-6 items-center justify-center rounded-full bg-surface-4 text-contrast"
									:title="
										formatMessage(
											uploadVisibility.get(skin.hash ?? '')
												? messages.publicBadge
												: messages.privateBadge,
										)
									"
								>
									<GlobeIcon v-if="uploadVisibility.get(skin.hash ?? '')" class="size-4" />
									<LockIcon v-else class="size-4" />
								</div>
								<span
									class="absolute right-12 bottom-2 flex size-8 cursor-pointer items-center justify-center rounded-full bg-surface-4 opacity-0 transition-opacity group-hover:opacity-100"
									role="button"
									:aria-label="formatMessage(messages.renameAction)"
									@click.stop="openRename('skins', skin)"
								>
									<EditIcon class="size-4 text-contrast" />
								</span>
								<span
									class="absolute right-2 bottom-2 flex size-8 cursor-pointer items-center justify-center rounded-full bg-surface-4 opacity-0 transition-opacity group-hover:opacity-100"
									role="button"
									:aria-label="formatMessage(messages.removeAction)"
									@click.stop="confirmDelete(skin)"
								>
									<TrashIcon class="size-4 text-contrast" />
								</span>
							</div>
							<span class="truncate px-1 text-sm font-medium text-primary">
								{{ skin.name ?? skin.id }}
							</span>
						</button>
					</div>
				</div>

				<div v-else-if="activeTab === 'capes'">
					<div
						v-if="closet.capes.length === 0"
						class="rounded-xl bg-bg-raised p-6 text-center text-secondary"
					>
						{{ formatMessage(messages.emptyCapesWithUpload) }}
					</div>
					<div
						v-else-if="visibleCapes.length === 0"
						class="rounded-xl bg-surface-2 p-6 text-center text-secondary"
					>
						{{ formatMessage(messages.noResults) }}
					</div>
					<div v-else class="grid grid-cols-[repeat(auto-fill,minmax(9rem,1fr))] gap-3">
						<button
							class="group relative m-0 flex cursor-pointer flex-col gap-2 border-0 bg-transparent p-1 text-left"
							@click="selectCape(null)"
						>
							<div
								class="flex aspect-[31/40] w-full items-center justify-center rounded-[20px] bg-bg-raised transition-all"
								:class="
									selectedCapeId === null ? 'ring-2 ring-brand' : 'group-hover:brightness-110'
								"
							>
								<span class="text-sm text-secondary">
									{{ formatMessage(messages.noCapeCard) }}
								</span>
							</div>
						</button>
						<button
							v-for="cape in visibleCapes"
							:key="cape.id"
							class="group relative m-0 flex cursor-pointer flex-col gap-2 border-0 bg-transparent p-1 text-left"
							@click="selectCape(cape)"
						>
							<div
								class="relative aspect-[31/40] w-full rounded-[20px] bg-bg-raised transition-all"
								:class="
									selectedCapeId === cape.id ? 'ring-2 ring-brand' : 'group-hover:brightness-110'
								"
							>
								<DomainCapeThumb
									v-if="capeDataUrls.get(cape.id)"
									:src="capeDataUrls.get(cape.id)!"
									:alt="cape.name ?? cape.id"
								/>
								<div
									v-if="equipped?.cape_id === cape.id"
									class="absolute top-2 left-2 flex items-center gap-1 rounded-full bg-brand px-2 py-0.5 text-xs font-semibold text-contrast"
								>
									<CheckIcon class="size-3" />
									{{ formatMessage(messages.equippedBadge) }}
								</div>
								<span
									class="absolute right-12 bottom-2 flex size-8 cursor-pointer items-center justify-center rounded-full bg-surface-4 opacity-0 transition-opacity group-hover:opacity-100"
									role="button"
									:aria-label="formatMessage(messages.renameAction)"
									@click.stop="openRename('capes', cape)"
								>
									<EditIcon class="size-4 text-contrast" />
								</span>
								<span
									class="absolute right-2 bottom-2 flex size-8 cursor-pointer items-center justify-center rounded-full bg-surface-4 opacity-0 transition-opacity group-hover:opacity-100"
									role="button"
									:aria-label="formatMessage(messages.removeAction)"
									@click.stop="confirmDelete(cape)"
								>
									<TrashIcon class="size-4 text-contrast" />
								</span>
							</div>
							<span class="truncate px-1 text-sm font-medium text-primary">
								{{ cape.name ?? cape.id }}
							</span>
						</button>
					</div>
				</div>

				<DomainTextureUploads
					v-else-if="activeTab === 'uploads'"
					:domain-id="props.domainId"
					:uploads="uploads"
					:loading="uploadsLoading"
					:can-publish="features.public_upload"
					:skin-previews="skinPreviews"
					:cape-textures="capeDataUrls"
					:collecting-id="collectingId"
					@changed="onUploadsChanged"
					@collect="collectUpload"
				/>

				<div v-else>
					<div
						v-if="libraryLoaded && !libraryLoading && visibleLibrary.length === 0"
						class="rounded-xl bg-bg-raised p-6 text-center text-secondary"
					>
						{{ formatMessage(isLibraryFiltered ? messages.noResults : messages.emptyLibrary) }}
					</div>
					<div v-else class="grid grid-cols-[repeat(auto-fill,minmax(9rem,1fr))] gap-3">
						<div
							v-for="entry in visibleLibrary"
							:key="entry.id"
							class="group relative m-0 flex flex-col gap-2 p-1 text-left"
						>
							<div
								class="relative aspect-[31/40] w-full overflow-hidden rounded-[20px] bg-bg-raised transition-all"
								:class="
									libraryPreview?.id === entry.id
										? 'ring-2 ring-brand'
										: 'group-hover:brightness-110'
								"
							>
								<!-- 披风缩略图走 CSS 裁切，皮肤条目仍是 WebGL 烘焙图 -->
								<DomainCapeThumb
									v-if="isCapeEntry(entry) && capeDataUrls.get(entry.id)"
									:src="capeDataUrls.get(entry.id)!"
									:alt="entry.name ?? entry.id"
								/>
								<img
									v-else-if="skinPreviews.get(entry.id)"
									:src="skinPreviews.get(entry.id)"
									:alt="entry.name ?? entry.id"
									class="h-full w-full object-contain p-3"
								/>
								<button
									type="button"
									class="absolute inset-0 cursor-pointer border-0 bg-transparent"
									:aria-label="entry.name ?? entry.id"
									:aria-pressed="libraryPreview?.id === entry.id"
									@click="libraryPreview = entry"
								/>
								<ButtonStyled color="brand">
									<!-- 定位类必须落在 button 上：ButtonStyled 根元素是 display:contents，不生成盒子 -->
									<button
										class="absolute inset-x-3 bottom-3"
										:disabled="collectingId !== null"
										@click="collectEntry(entry)"
									>
										<SpinnerIcon v-if="collectingId === entry.id" class="animate-spin" />
										<PlusIcon v-else />
										{{ formatMessage(messages.collectButton) }}
									</button>
								</ButtonStyled>
							</div>
							<span class="truncate px-1 text-sm font-medium text-primary">
								{{ entry.name ?? entry.id }}
							</span>
							<span v-if="libraryDetails(entry)" class="truncate px-1 text-xs text-secondary">
								{{ libraryDetails(entry) }}
							</span>
						</div>
					</div>
					<div v-if="libraryHasMore || libraryLoading" class="mt-4 flex justify-center">
						<ButtonStyled>
							<button :disabled="libraryLoading" @click="loadLibrary()">
								<SpinnerIcon v-if="libraryLoading" class="animate-spin" />
								{{ formatMessage(messages.loadMoreButton) }}
							</button>
						</ButtonStyled>
					</div>
				</div>
			</div>

			<DomainTextureUploadModal
				ref="uploadModal"
				:domain-id="props.domainId"
				:domain-name="props.domainName"
				:profile-id="activeProfileId"
				:profile-name="activeProfile?.name"
				:closet="closet"
				:library="libraryItems"
				:can-publish="features.public_upload"
				:worn-skin="wornSkinTexture"
				:worn-variant="knownVariant(equipped?.skin?.variant)"
				:worn-cape="wornCapeTexture"
				@uploaded="onUploaded"
				@collect="collectEntry"
			/>
			<NewModal ref="renameModal" :header="formatMessage(messages.renameTitle)">
				<form
					class="flex w-[min(24rem,calc(95vw-10rem))] flex-col gap-3"
					@submit.prevent="saveRename"
				>
					<input
						v-model="renameValue"
						required
						:maxlength="MAX_TEXTURE_NAME_LENGTH"
						class="w-full rounded-lg border border-surface-5 bg-bg-raised p-2 text-primary"
						:placeholder="formatMessage(messages.namePlaceholder)"
					/>
					<p v-if="renameError" role="alert" class="m-0 text-sm text-red">{{ renameError }}</p>
					<ButtonStyled color="brand">
						<button type="submit" :disabled="renaming">
							<SpinnerIcon v-if="renaming" class="animate-spin" />
							{{ formatMessage(messages.renameSave) }}
						</button>
					</ButtonStyled>
				</form>
			</NewModal>
			<ConfirmModal
				ref="deleteModal"
				:title="formatMessage(messages.deleteTitle, { name: itemToDelete?.name ?? '' })"
				:description="formatMessage(messages.deleteDescription, { domain: props.domainName })"
				:proceed-label="formatMessage(commonMessages.deleteLabel)"
				@proceed="deleteItem"
			/>
		</template>
	</div>
</template>

<style lang="scss" scoped>
.skin-layout {
	display: grid;
	grid-template-columns: minmax(0, 1fr) minmax(0, 2.5fr);
	gap: 2.5rem;

	@media (max-width: 700px) {
		grid-template-columns: 1fr;
	}
}
</style>
