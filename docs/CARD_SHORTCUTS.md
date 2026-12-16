# Card shortcuts

Planned follow-up for Aura Lens. This feature is outside the current workbench implementation.

## What can I launch, and how?

Open **Shortcuts** from a connected device. Start with that device, and offer **Both devices** when Lens can see a console and a flashcart together. Keep the two sources visible side by side or in labeled groups. Wi-Fi can be the only connection.

Each entry shows the button combination, what it launches, when to press it and which device owns the binding. Distinguish power-on shortcuts, launcher actions and in-game combinations. Show a tool without a shortcut as “Open from menu” only if a menu entry is known. Mark missing targets and overlapping bindings in the same context. Do not treat identical keys on different devices as conflicts.

## Sources and availability

- Read the configured mappings and installed payloads on each accessible card. Distinguish configured bindings from documented defaults and unverified suggestions.
- For a paired console, request a read-only inventory through a capability agreed with the receiver. Include each accessible device’s identity, source, active menu, mapping context, target and observation time. A Wi-Fi receiver advertising file transfer alone does not establish access to either card.
- A connected console may be unable to inspect a flashcart. Say “Flashcart unavailable over Wi-Fi” and keep its last known mappings separate from live results. Never infer that an unseen card is empty.
- Merge local and remote results only when device identity matches. Keep ambiguous sources separate. Show connection status and allow refresh without installing, writing files or launching a tool.

## Acceptance checks

1. A single SD or flashcart shows its own tools with the exact startup or menu context.
2. With both sources available, every row identifies the correct card, including identical button combinations.
3. Wi-Fi-only discovery handles both inventories, one inventory, an older receiver and disconnection without silently dropping or merging results.
4. Missing files, conflicting mappings and stale snapshots are clearly distinguished. No write permission is required.
