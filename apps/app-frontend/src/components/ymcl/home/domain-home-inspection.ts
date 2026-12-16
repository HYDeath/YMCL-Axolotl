import type { GameInstance } from '../../../helpers/types.ts'
import type { YmclJoinPreview, YmclUpdateCheck } from '../../../helpers/ymcl.ts'

/** A server change invalidates both the preview and the subsequent local update check. */
export async function inspectDomainHomeServer(
	server: { serverId: string; instanceId?: string },
	api: {
		preview: (serverId: string) => Promise<YmclJoinPreview>
		instances: () => Promise<GameInstance[]>
		check: (instanceId: string) => Promise<YmclUpdateCheck>
	},
	current: () => boolean,
) {
	const [preview, instances] = await Promise.all([api.preview(server.serverId), api.instances()])
	if (!current()) return null
	const instanceId = preview.installed?.instance_id ?? server.instanceId
	const check = instanceId ? await api.check(instanceId) : null
	return current() ? { preview, instances, check } : null
}

/** The last preview and the on-disk state must agree before passing an address to Minecraft. */
export function canJoinInstance(
	serverId: string,
	instanceId: string,
	preview: YmclJoinPreview,
	check: YmclUpdateCheck,
): boolean {
	if (!preview.available || preview.server_id !== serverId) return false
	if (check.server_id && check.server_id !== serverId) return false
	if (check.pending_changes || check.pending_deletions || check.skipped_files?.length) return false
	if (!preview.has_pack) {
		return !check.managed || (!!preview.optional_pack_id && check.pack_id === preview.optional_pack_id &&
			check.current_version === preview.optional_target_version)
	}
	return !!preview.pack_id && !!preview.target_version && check.managed &&
		check.pack_id === preview.pack_id && check.current_version === preview.target_version &&
		preview.installed?.instance_id === instanceId && preview.installed.pack_id === preview.pack_id &&
		preview.installed.up_to_date
}
