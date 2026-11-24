import type { ServerProbe } from '$lib/api';

/** "Navidrome 0.58.0", from the lower-case type a server reports about itself. */
export function serverName(probe: ServerProbe): string {
  const type = probe.serverType ? probe.serverType[0].toUpperCase() + probe.serverType.slice(1) : 'Subsonic server';
  return probe.serverVersion ? `${type} ${probe.serverVersion}` : type;
}
