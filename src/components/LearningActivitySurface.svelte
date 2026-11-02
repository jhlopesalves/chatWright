<script lang="ts">
  import type { LearningActivity } from '../lib/surfaces';
  import { activityAnswer, MAX_STUDY_ANSWER_BYTES } from '../lib/surfaces';
  export let spec: LearningActivity;
  export let id: string;
  export let disabled = false;
  export let onAnswer: (id: string, content: string) => Promise<boolean>;
  let answer = '',
    revealed = 0,
    submitting = false,
    submitted = false,
    error = '';
  $: content = activityAnswer(spec, answer);
  $: oversized = new TextEncoder().encode(answer).length > MAX_STUDY_ANSWER_BYTES;
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (disabled || submitting || submitted || !content) return;
    submitting = true;
    error = '';
    try {
      submitted = await onAnswer(id, content);
    } catch (failure) {
      error = failure instanceof Error ? failure.message : String(failure);
    } finally {
      submitting = false;
    }
  }
</script>

<form class="learning-activity" onsubmit={submit} aria-label={spec.title}>
  <p class="activity-kind">{spec.kind[0].toUpperCase() + spec.kind.slice(1)}</p>
  <p class="activity-prompt">{spec.prompt}</p>
  {#if spec.answerType === 'short_text'}<label for={`${id}-answer`}>Your answer</label><textarea
      id={`${id}-answer`}
      bind:value={answer}
      disabled={disabled || submitting || submitted}
      maxlength="16384"
      rows="3"
      aria-describedby={oversized ? `${id}-limit` : undefined}></textarea>
  {:else}<fieldset disabled={disabled || submitting || submitted}>
      <legend class="sr-only">Choose an answer</legend>{#each spec.choices as choice}<label
          class="activity-choice"
          ><input type="radio" name={`${id}-choice`} value={choice.id} bind:group={answer} /><span
            >{choice.label}</span
          ></label
        >{/each}
    </fieldset>{/if}
  {#if oversized}<p class="error small" id={`${id}-limit`}>Keep your answer within 16 KiB.</p>{/if}
  {#if revealed}<ol class="activity-hints" aria-label="Hints" aria-live="polite">
      {#each spec.hints.slice(0, revealed) as hint}<li>{hint}</li>{/each}
    </ol>{/if}
  <div class="activity-actions">
    {#if spec.hints.length}<button
        class="subtle"
        type="button"
        disabled={revealed >= spec.hints.length}
        onclick={() => revealed++}
        >{revealed >= spec.hints.length ? 'All hints shown' : 'Hint'}</button
      >{/if}<button
      class="secondary"
      type="submit"
      disabled={disabled || submitting || submitted || !content}
      >{submitted ? 'Answer sent' : submitting ? 'Sending…' : 'Submit answer'}</button
    >
  </div>
  {#if error}<p class="error small" role="alert">{error}</p>{/if}
</form>
