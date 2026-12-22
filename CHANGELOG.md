# Changelog

## 0.2.0

First version meant for others.

**New**
- Pick an installed game (Steam, Epic, GOG, Xbox, Riot, Roblox, or add your own) and see it as a block in RAM and video memory
- Suggests the fewest apps to close, spares those that may hold unsaved work, and never suggests the store the game needs
- Can ask apps to close and measures what it gave. Can move build files and package caches to the Recycle Bin. Both only after you confirm. Refuses when Windows does not say whether the drive has a Recycle Bin
- Notices games by itself and says afterwards what held them back. The measurement replaces the estimate
- English and Norwegian, keyboard and screen reader

**Better**
- Draws with the processor and uses no video memory
- Finds the busiest thread in the game, where the prototype looked at the busiest core
- Counts how far Windows can grow the page file, so it no longer reports a shortage that is not there

**Known limits**
- Not signed, so Windows will probably warn
- Does not measure frames per second
- Tested on one PC with Windows 11 and an AMD card, and not yet with a real game running

## 0.1.0

Prototype that only read. Named Spillrom, and never published.
