---
title: "Workspace context and navigation"
---

# Workspace context and navigation

Navigation selects an accessible context without granting access to another owner’s private Agents.

## General working context and navigation

General `/` validates current identity and the current accessible Team list, then
redirects to that user's remembered accessible Team or existing personal Team at
the canonical Team Agent list. A missing personal context or unavailable required list
is an error, not an invented Team. Host-root `chapchoo-workspace` stores only
the public User/Team IDs for 30 days, SameSite=Lax and Secure on HTTPS. This
JavaScript-readable preference is untrusted, scoped to its User and checked
against current membership on every app-entry request. It is not authorization.

The General root layout server-loads selector context and hands it to one
identity-scoped client query. The URL selects the Team or the distinct Profile
context; Profile is not the personal Team and does not overwrite its remembered
workspace preference. Every Team route uses the Chat-based `ContextSidebar`,
including list, creation, detail, chat and Team settings, on desktop and mobile.
Its supplementary list shows at most five private Agents in backend default
order, with saved artwork, selection among visible rows, creation, and an All
Agents row with matching icon alignment and row treatment below the Agent rows.
There is no conversation-recency service yet.
Full inventory pagination belongs to the Agent-list page, not the sidebar.
One selected-Team query owns that bounded list; changing Team changes its
query key. It refreshes while visible and
authenticated without carrying another Team's list as placeholder data.
The [AI authentication catalogue](authentication-web.md) is a same-context destination
at `/teams/{teamHandle}/connections`; personal `my` selects User-owned records,
while a collaborative route selects exactly that Team's catalogue.
Collaborative-Team settings remain alongside the list. A Team switch navigates to only the current user's
private Agents in that Team. Desktop retains the independently scrolling sidebar;
mobile hides it and uses the header's left Drawer. Its banner contains the
current icon/name and an adjacent chevron, with a bounded content-width trigger.
The independent close control retains a 44px target and at least the shared
large gap. Team choices open in a bounded Popover below the banner on both
desktop and mobile; the feature navigation remains mounted and
unchanged behind it. Escape closes the picker first and returns focus to its
banner without dismissing the mobile Drawer. The sidebar has no generic mascot
or duplicate account/profile entry; the right-side account control remains.
A closed touch trigger has no
sticky hover fill; keyboard focus and current-route selection remain distinct.
The common DropdownButton owns same-trigger toggle, outside dismissal and
Escape/focus behavior. Its native trigger remains disabled in server HTML and
through the initial hydration render until the client mount can handle input;
the selected label and primary page content remain server-rendered. An early
click cannot be accepted before the picker has an event owner. Only the current responsive selector is mounted;
a hidden desktop overlay cannot intercept mobile activation.
Shared navigation rows use 14px inline padding. The 44px minimum becomes 40px
under the [shared balanced desktop size policy](account-web.md); rows grow with
long labels.
The shared NavigationIcon SVG frame supplies workspace symbols, Back, add and
chevron geometry with non-shrinking, vertically centered icon slots. Selected
rows retain their background and `aria-current` without a trailing decorative
tick. Icon alignment does not depend on a font glyph's baseline.

Create Team sits immediately below the Team list and opens a name/handle modal.
It closes the picker while retaining the open navigation Drawer. The modal owns
focus and Escape/outside dismissal until closed; cancel restores the same
navigation context without mutating or selecting. Successful ordinary creation selects the new
Team after the server response. Validation/pending/uncertain errors retain their
actual outcome; there is no automatic creation retry. Received invitation
acceptance is reachable from Profile at `/profile/invitations` and server-renders
its required list. It is not duplicated as a Team-navigation item. The outgoing
invitation controls remain in Team settings. The former top-level invitation
route has no compatibility redirect.
Profile is a separate switcher entry. General `/profile` shows account settings,
`/profile/preferences` shows personal language/display settings, and
`/profile/invitations` shows received invitations; these are independent sidebar
destinations. This context has neither Agent nor Team-settings navigation.
Admin Profile exposes its own account and preferences pages without adding a
General invitation-management API to Admin.

Links into another sidebar context open a new tab/window with `noopener`,
including the account-menu Profile link, preserving the current working page.
The workspace switcher explicitly changes the current window's context; page
links within a context remain in that window.

Membership/role/ownership operations remain reachable through Team settings.
Leave, kick and Team-delete confirmations disclose Agent and saved Computer-data
deletion, without introducing archive or automatic rehoming.

Admin uses the same shared workspace chrome with Administration selected,
a shield/check icon and a lowercase `admin` brand badge. Its stable menu contains
signup links, password reset links, Computer Providers and server settings,
including on detail routes. Profile selects the separate account context and
its account/preferences menu. It has no duplicate subtitle or
separate back-to-app row. The same left mobile Drawer and overlay picker apply.

Admin Node communicates only with its configured Admin API. The narrow
AdminWorkspaces service lists the current administrator's accessible Teams and
checks handle availability and creates an ordinary caller-owned Team; full TeamManagement stays Client-only.
Selecting a Team or confirmed creation navigates the browser to General, where
ordinary admission independently runs. Outside Profile, the General logo resumes
its validated recent context; the Admin logo opens that General destination in a
new tab/window. Profile brands retain their app's account context. Public peer web URLs are optional
validated runtime navigation metadata; they are not backend targets, inferred
paths or compiled deployment hosts. Without a configured General destination,
Admin renders a non-link brand and unavailable workspace selection rather than
inventing a destination or submitting an unusable creation.

## Canonical routes and admission

General content uses `/teams/{teamHandle}` for Team settings,
`/teams/{teamHandle}/agents` for the private list,
`/teams/{teamHandle}/new-agent` for creation and
`/teams/{teamHandle}/agents/{agentHandle}` for detail and
`/teams/{teamHandle}/agents/{agentHandle}/chat` for the Agent conversation surface.
List cards and successful Agent creation enter chat; its character links to
detail. The chat sidebar uses the same Team Agent choices as other Team pages,
not conversation history, and
retains existing workspace/account destinations. Personal equivalents use
the authenticated `my` alias; it cannot collide with a valid Team handle.
Agent handle `new` remains valid because creation has a separate path.

Admission authenticates before resolving personal association or an accessible
live collaborative handle. Detail then requires the individually owned Agent in
that exact Team. Wrong Team and foreign private targets remain not-found.
Selector context matches the route by handle but carries stable Team IDs for
preferences and query keys. Shared mount-aware builders generate General links
for both apps, including Admin's configured General peer URL. The root remains
the remembered/personal resume entry. Obsolete ID routes and `?team=ID` content
selection have no redirect or compatibility lookup.

Both creation surfaces propose a handle from the name using the bounded
[candidate contract](agent-profile.md#final-creation-and-client-candidates).
Collaborative choices show the display name and saved handle together; personal
context shows its name without an invented handle. The current valid creation
candidate also displays its prospective canonical Team address. General uses
its current mount and Admin uses the configured General destination, never its
own Admin path. The preview does not navigate or create membership.
The shared creation modal separates its heading, fields and action footer.
Handle length is displayed beside its label without changing the accessible
input name. Automatic-proposal guidance, current availability and the permanent
handle notice remain distinct, followed by the wrapped address preview.
Both Team and Agent handle inputs disable automatic capitalization, correction,
completion and spelling assistance while retaining ordinary text input and exact
manual values. Concise help retains the same syntax and immutability rules, and
availability or resolution errors remain visible even when the draft is empty.
The primary Team-create action expands on narrow screens while Cancel remains
separately reachable; it retains the same modal focus and submission ownership.
Manual edits survive later name changes; cancelled or superseded checks cannot
validate another draft. Current availability is advisory and the creation
transaction owns final uniqueness. The modal retains name/handle on failure,
shows permanent-handle guidance and availability, and never automatically
replays ordinary Team creation.

## Connections

- [General and Admin web ownership](account-web.md) — General and installation Admin are independent server-rendered applications with shared presentation, not interchangeable authority or API surfaces.
- [Private Agent ownership and Team deletion](agent-ownership.md) — Team membership selects context while individual ownership remains the private Agent boundary. Context deletion accepts cleanup intent, not completed native deletion.
- [Primary rendering and URL-owned state](web-rendering.md) — Server admission supplies primary content and stable selections; client queries own subsequent interactions rather than a second initial truth.

## References

- [`typescript/apps/web/src`](../../../../typescript/apps/web/src)
- [`typescript/apps/admin-web/src`](../../../../typescript/apps/admin-web/src)
- [`typescript/packages/ui/src`](../../../../typescript/packages/ui/src)
