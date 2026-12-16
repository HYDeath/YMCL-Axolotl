import 'ace-builds'

declare module 'ace-builds' {
	export function define(
		id: string,
		dependencies: string[],
		factory: (
			require: (name: 'ace/lib/dom') => { importCssString(text: string, name: string, includeNonce: boolean): void },
			exports: Record<string, string | boolean>,
		) => void,
	): void
}
