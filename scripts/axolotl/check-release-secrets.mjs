import { readFile } from 'node:fs/promises'
import { pathToFileURL } from 'node:url'
import { updatePlatforms } from './publish-ymcl-platforms.mjs'

export const releaseSecrets = [
	'CURSEFORGE_API_KEY',
	'TAURI_SIGNING_PRIVATE_KEY',
	...updatePlatforms.map((platform) => platform.secret),
]

export function checkReleaseSecrets(environment = process.env) {
	for (const name of releaseSecrets) {
		if (!environment[name]?.trim()) throw new Error(`Missing required release secret: ${name}`)
	}
	for (const name of releaseSecrets.filter((name) => name !== 'TAURI_SIGNING_PRIVATE_KEY')) {
		if (/[\r\n]/.test(environment[name]))
			throw new Error(`Invalid multiline release secret: ${name}`)
	}
}

/** Key ID of the upstream author's updater key. Its private half is not ours. */
const upstreamUpdaterKeyId = '74313E32ADF98FDD'

/**
 * Installed launchers only accept updates signed by the key in this config, so a
 * release built with the upstream key could never be updated by us.
 */
export function checkUpdaterKey(config) {
	const text = Buffer.from(config?.plugins?.updater?.pubkey ?? '', 'base64').toString('utf8')
	const keyId = text.match(/minisign public key: ([0-9A-F]{8,16})\b/)?.[1]
	if (!keyId) throw new Error('The updater pubkey in tauri-release.conf.json is not a valid key')
	if (keyId === upstreamUpdaterKeyId)
		throw new Error(
			'The updater pubkey in tauri-release.conf.json still belongs to the upstream author; replace it with the public half of TAURI_SIGNING_PRIVATE_KEY',
		)
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
	checkReleaseSecrets()
	checkUpdaterKey(JSON.parse(await readFile('apps/app/tauri-release.conf.json', 'utf8')))
	console.log('Required build, signing and YuDream publish secrets are configured.')
}
