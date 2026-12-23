/**
 * All theseus API calls return serialized values (both return values and errors);
 * So, for example, addDefaultInstance creates a blank instance object, where the Rust struct is serialized,
 *  and deserialized into a usable JS object.
 */
import { Channel, invoke } from '@tauri-apps/api/core'

// Example function:
// User goes to auth_url to complete flow, and when completed, authenticate_await_completion() returns the credentials
// export async function authenticate() {
//   const auth_url = await authenticate_begin_flow()
//   console.log(auth_url)
//   await authenticate_await_completion()
// }

/**
 * Check if the authentication servers are reachable, throwing an exception if
 * not reachable.
 */
export async function check_reachable() {
	await invoke('plugin:auth|check_reachable')
}

/**
 * Check the Mojang services mirrored by the Fallen proxy, returning their
 * individual reachability states.
 */
export async function check_mojang_services() {
	return await invoke('plugin:auth|check_mojang_services')
}

/**
 * Signs in to a Microsoft account, resolving to `null` when the user closes or
 * cancels the sign-in, or when it continues with a code instead.
 *
 * @param {{ trouble: string, browserLogin: string, deviceCode: string }} troubleLinks
 * @param {{ attemptId?: number, useBrowser?: boolean }} [options] `attemptId` is
 * echoed in the progress events; `useBrowser` asks for the browser even if
 * Microsoft refused it before.
 */
export async function login(troubleLinks, { attemptId = 0, useBrowser = false } = {}) {
	return await invoke('plugin:auth|login', { troubleLinks, attemptId, useBrowser })
}

/**
 * Cancels the Microsoft sign-in that is waiting for the user.
 * @returns {Promise<boolean>} Whether there was still something to cancel
 */
export async function cancel_login() {
	return await invoke('plugin:auth|cancel_login')
}

/**
 * Signs in to a Microsoft account with a code the user enters on Microsoft's page.
 * @template T
 * @param {(event: import('@/composables/use-device-login').DeviceLoginEvent) => void} onEvent
 * @returns {Promise<import('@/composables/use-device-login').DeviceLoginOutcome<T>>}
 */
export async function device_login(onEvent) {
	const events = new Channel()
	events.onmessage = onEvent
	return await invoke('plugin:auth|device_login', { onEvent: events })
}

/**
 * Cancels the sign-in with a code, which can then no longer sign in.
 * @returns {Promise<boolean>} Whether there was still something to cancel
 */
export async function cancel_device_login() {
	return await invoke('plugin:auth|cancel_device_login')
}

export async function begin_yggdrasil_login(apiRoot, login, password) {
	return await invoke('plugin:auth|begin_yggdrasil_login', { apiRoot, login, password })
}

export async function finish_yggdrasil_login(flowId, profileId) {
	return await invoke('plugin:auth|finish_yggdrasil_login', { flowId, profileId })
}

export async function list_yggdrasil_saved_logins() {
	return await invoke('plugin:auth|list_yggdrasil_saved_logins')
}

export async function get_yggdrasil_password(apiRoot, login) {
	return await invoke('plugin:auth|get_yggdrasil_password', { apiRoot, login })
}

export async function set_yggdrasil_password(apiRoot, login, password) {
	return await invoke('plugin:auth|set_yggdrasil_password', { apiRoot, login, password })
}

export async function delete_yggdrasil_password(apiRoot, login) {
	return await invoke('plugin:auth|delete_yggdrasil_password', { apiRoot, login })
}

/**
 * Creates and selects a local Minecraft account.
 * @param {string} username
 * @param {string} [uuid] Custom UUID as 32 hexadecimal characters, with or without hyphens
 * @returns {Promise<{ account_id: string, account_type: "offline", profile: { id: string, name: string } }>}
 */
export async function add_offline_user(username, uuid) {
	return await invoke('plugin:auth|add_offline_user', {
		username,
		...(uuid ? { uuid } : {}),
	})
}

/**
 * Retrieves the default user
 * @return {Promise<UUID | undefined>}
 */
export async function get_default_user(offlineMode = false) {
	return await invoke('plugin:auth|get_default_user', { offlineMode })
}

/**
 * Updates the default user
 * @param {UUID} user
 */
export async function set_default_user(user) {
	return await invoke('plugin:auth|set_default_user', { user })
}

/**
 * Remove a user account from the database
 * @param {UUID} user
 */
export async function remove_user(user) {
	return await invoke('plugin:auth|remove_user', { user })
}

/**
 * Returns a list of users
 * @returns {Promise<Array<{
 *   account_id: string,
 *   account_type: 'microsoft' | 'offline' | 'yggdrasil',
 *   profile: { id: string, name: string },
 *   yggdrasil?: { api_root: string }
 * }>>}
 */
export async function users(offlineMode = false) {
	return await invoke('plugin:auth|get_users', { offlineMode })
}
