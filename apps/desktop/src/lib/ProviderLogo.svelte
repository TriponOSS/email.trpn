<script module lang="ts">
  import { siApple, siGmx, siGoogle, siProtonmail, siZoho } from 'simple-icons';
  import fastmailUrl from '../assets/providers/fastmail.svg';
  import mailboxUrl from '../assets/providers/mailbox.svg';
  import microsoftUrl from '../assets/providers/microsoft.svg';
  import posteoUrl from '../assets/providers/posteo.png';
  import yahooUrl from '../assets/providers/yahoo.svg';

  const paths: Record<string, string> = {
    google: siGoogle.path,
    proton: siProtonmail.path,
    'proton-bridge': siProtonmail.path,
    icloud: siApple.path,
    zoho: siZoho.path,
    gmx: siGmx.path
  };

  const images: Record<string, string> = {
    microsoft: microsoftUrl,
    fastmail: fastmailUrl,
    yahoo: yahooUrl,
    'mailbox-org': mailboxUrl,
    posteo: posteoUrl
  };

  /** True when a real brand mark is bundled for this provider id. */
  export function hasProviderLogo(id: string): boolean {
    return id in paths || id in images;
  }

  export function providerLogoPath(id: string): string | null {
    return paths[id] ?? null;
  }

  export function providerLogoImage(id: string): string | null {
    return images[id] ?? null;
  }
</script>

<script lang="ts">
  import { avatarTint } from './format';

  interface Props {
    id: string;
    label: string;
    size?: number;
  }

  let { id, label, size = 18 }: Props = $props();

  const path = $derived(providerLogoPath(id));
  const image = $derived(providerLogoImage(id));
</script>

{#if path}
  <svg
    viewBox="0 0 24 24"
    width={size}
    height={size}
    fill="currentColor"
    class="shrink-0"
    aria-hidden="true"
  >
    <path d={path} />
  </svg>
{:else if image}
  <img
    src={image}
    alt=""
    width={size}
    height={size}
    class="shrink-0 object-contain"
    aria-hidden="true"
  />
{:else}
  <span
    class="font-display flex shrink-0 items-center justify-center rounded text-[10px] font-semibold text-white"
    style:width={size}px
    style:height={size}px
    style:background={avatarTint(id)}
    aria-hidden="true"
  >
    {label.trim().charAt(0).toUpperCase()}
  </span>
{/if}
