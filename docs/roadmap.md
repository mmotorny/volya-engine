# Roadmap

Priorities, in order. Work items are tracked in GitHub issues and milestones.

## Game

1. S.T.A.L.K.E.R.: Shadow of Chernobyl, original release (GOG offline installer).
2. Shadow of Chernobyl, Enhanced Edition.
3. Clear Sky, Call of Pripyat.

## Large systems

Work that needs a large system not yet built waits until that system is implemented, rather than being stubbed piecemeal; its scope stays recorded in the specs and its issues are blocked by the system's.

The large systems, in order:

1. Physics.
2. The script API (docs/behavior/script-api-scope.md): first the slice the trader's door runs on (its door scheme from the shipped scripts), each spec implemented as it's approved; then the rest in the scope's order.
3. Dialogs and trade.
4. Characters, monsters, their motions and AI.

Two milestones lead across these systems, each built with no stubs: the trader's full dialog tree (every branch, condition, action and the trade), and the Rookie Village stalkers at their campfire (sitting, playing the guitar, telling jokes). Work they need goes first within its system.

## Fidelity against the original

Every system is built first; comparing the running game with the original (captures on Windows, frame, audio and walk comparisons) starts once they all exist: until then missing systems dominate every comparison, and a missing door or AI keeps a walk from getting anywhere. Until then no comparison runs against captures of the original; the capture tooling is kept working but not extended, and fidelity issues wait, blocked by the systems they need. Specs, unit tests and game-data tests still check each system as it's built.

## Multiplayer

Multiplayer comes after everything else in this roadmap. Until then the title menu's multiplayer item is disabled, and multiplayer-only settings are only stored.

## Game language

1. Russian (GOG Russian installer).
2. Ukrainian, English.

## Platforms

1. Web, including the iPhone Home Screen web app (PWA) as the primary iOS delivery.
2. Native iOS, then iPadOS.
3. VR.

## Web browsers

- Desktop Chrome.
- iOS: Chrome and Safari (both WebKit).
- Later: iPad.
- Out of scope: Firefox, Android.

Reference mobile device for real-device testing and performance and memory budgets: iPhone 17 Pro Max.

## Saved games

Volya Engine reads and writes the original game's saves (docs/formats/sav.md), with no stand-in format. Saves needn't wait for every system: the sections of systems that exist carry their real state; those of systems not yet built are lightweight fakes holding the original's own values from the approved specs, each replaced when its system lands; loading restores the implemented sections and reads past the faked ones.

## Renderers

The browser renderer targets WebGL 2 only: WebGPU is reconsidered if the target platforms come to favor it.

The first, static-lighting renderer is the one built. The dynamic renderers (`renderer_r2a`, `renderer_r2`; scoped in docs/behavior/r2-renderers-scope.md) wait until the game is more or less complete: a playable game comes before more graphics modes. Until then their entries in the options are disabled.
