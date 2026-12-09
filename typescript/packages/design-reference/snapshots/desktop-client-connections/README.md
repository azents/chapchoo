# Desktop server connections

Confirmed on 2026-12-09 KST. These component renders preserve the server
validation and sign-in screens, connection management, the server and account
switcher, and the final expanded and collapsed window states.

- [Add server](add-server.html)
- [Sign in after validation](verified-sign-in.html)
- [Manage servers and accounts](server-management.html)
- [Connected workspace with the Agent sidebar expanded](workspace-open.html)
- [Connected workspace with the Agent sidebar collapsed](workspace-collapsed.html)

The first saved connection introduces the switcher. Settings groups accounts by
server. The connected Agent list uses the same primary creation affordance as
This Mac. When the Agent sidebar collapses, the left upper bar fades to reveal
the full-width main glass area, and the switcher background fades to the
main canvas. Window controls remain centered at their original positions. The
empty and title states share the same unruled main upper bar.

Captured at 1120 × 736 in Chromium with light appearance, English, 1× scale,
and reduced motion. The five states share seven local assets. Independent
replay used JavaScript disabled and external requests blocked. The renders use
fictional identities, browser-rendered glass, and visual placeholders for
the macOS window controls. They record transition endpoints. See
[asset provenance and licenses](../ASSETS.md) and the approved
[Desktop Server Connections Requirements](../../../../../docs/chapchoo/requirements/client-261209-desktop-server-connections.md)
for behavior.
