<script lang="ts">
  /* Lucide, from the inline sprite the layout mounts once (lib/icons/icons.svg). Always decorative:
     the control that holds it carries the name. */
  let { name, size, solid = false, class: extra = '' }: { name: string; size?: 'l' | 'xl'; solid?: boolean; class?: string } = $props();
</script>

<svg class={['pp-icon', size && `pp-icon--${size}`, solid && 'pp-icon--solid', extra]} aria-hidden="true"><use href="#i-{name}" /></svg>
