import type { InstanceUpgradePlan, InstanceUpgradeTargetEnvironment } from '@/helpers/instance-upgrade'

export function upgradePlan(overrides: Partial<InstanceUpgradePlan> = {}): InstanceUpgradePlan {
	const environment: InstanceUpgradeTargetEnvironment = {
		gameVersion: '26.1.2',
		modLoader: 'fabric',
		modLoaderVersion: null,
		shaderRuntime: 'unknown',
	}
	return {
		id: 'same-plan',
		instanceId: 'instance-a',
		sourceRevision: 0,
		sourceFiles: [],
		sourceEnvironment: { ...environment },
		targetEnvironment: environment,
		items: [],
		dependencyChanges: [],
		warnings: [],
		blockingIssues: [],
		newestSolution: null,
		minimalChangeSolution: null,
		selectedSolution: null,
		customConstraints: [],
		...overrides,
	}
}
