<script lang="ts">
	// One of the guide's videos (spec 0050), in the language of the page. Silent: what
	// happens is written in the picture, and the steps beside it say the same.
	import { asset } from '$app/paths';
	import { ENGLISH } from './language.ts';

	let { name, what }: { name: 'add' | 'timetable' | 'recording'; what: string } = $props();

	const file = $derived(asset(`videos/${name}.${ENGLISH ? 'en' : 'bg'}.mp4`));
</script>

<figure>
	<video
		controls
		muted
		playsinline
		preload="none"
		width="1440"
		height="1024"
		poster={file.replace(/mp4$/, 'jpg')}
		src={file}
		aria-label={what}
		data-testid="how-to"
	></video>
	<figcaption class="muted">{what}. Видео под минута, без звук.</figcaption>
</figure>

<style>
	figure {
		margin: 0 0 var(--s-5);
	}
	video {
		display: block;
		width: 100%;
		height: auto;
		border: 1px solid var(--border);
		border-radius: var(--radius);
		background: var(--fill);
	}
	figcaption {
		margin-top: var(--s-2);
		font-size: var(--text-sm);
	}
</style>
