<script lang="ts">
	// The agent is installed but does not answer: it is starting, was stopped, or the
	// computer just woke. Starting it again installs it again with what it ran with.
	import Icon from '$web/lib/ui/Icon.svelte';
	import { agent } from '../lib/agent.svelte';
	import { DEFAULTS, toArgs } from '../lib/view';

	const args = $derived(agent.status?.setup.args.length ? agent.status.setup.args : null);

	function restart() {
		agent.install(args ?? toArgs(DEFAULTS), 'Стартира…');
	}
</script>

<div class="offline">
	<div class="notice warn">
		<Icon name="alert" size={18} />
		<div>
			<b>Изчисленията не отговарят.</b>
			Може да тръгват в момента или да са спрени. Изчакайте малко; ако не се оправи, натиснете
			„Стартирай отново“.
		</div>
	</div>
	<div class="actions">
		<button onclick={restart} disabled={!!agent.busy}>
			{agent.busy ?? 'Стартирай отново'}
		</button>
		<button class="ghost" onclick={() => (agent.installed = false)} disabled={!!agent.busy}>
			Настрой от начало
		</button>
	</div>
	{#if agent.error}<p class="small bad">{agent.error}</p>{/if}
</div>

<style>
	.offline {
		display: grid;
		gap: 16px;
		max-width: 60ch;
	}

	.actions {
		display: flex;
		gap: 10px;
	}
</style>
