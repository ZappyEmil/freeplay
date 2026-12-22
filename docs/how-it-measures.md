# How Freeplay measures

## Sources

| What | From | Kind |
|---|---|---|
| RAM in use and free, reserved memory, cache | `GetPerformanceInfo`, `NtQuerySystemInformation` | Measured |
| RAM per app | Private working set, the same as the Memory column in Task Manager | Measured |
| Video memory in all and per app | Windows' performance counters for the graphics card | Measured |
| Load on the graphics card | The same counters, the busiest engine | Measured |
| Busiest thread in the game | Processor time per thread, once a second | Measured |
| How far the page file can grow | Windows' page file settings and free disk space | Worked out |
| What a game needs, after a session of two minutes or more | The highest use in the last five sessions | Measured |
| What a game needs, before that | Three levels, chosen from its size on disk. You can correct it | **Estimate** |
| What an app gives back when it closes | What it holds now. Afterwards the change in free memory is measured | Estimate, then measured |

Child processes count as part of the app that started them, except games started by a store.

## What set the limit

Every second is sorted by the first of these that is true:

1. **RAM:** under 4 % free, or under 12 % while Windows reads more than 1,500 pages a second from disk
2. **Video memory:** at least 97 % in use
3. **Graphics card:** at least 92 % load
4. **Processor:** the game's busiest thread at least 88 %, or the whole processor at least 92 %
5. **Power to spare:** none of these

Only seconds with the game in front count. Memory is named as the cause from 10 % (RAM) or 15 % (video memory) of the time, because one second without memory is felt more than one with a busy card.

## Weaknesses

- **Frames per second are not measured**, so Freeplay can tell what was full, but not how much faster the game gets.
- The limits above are chosen by judgement. They have been tested on made-up data and on one PC, not against a frame measuring tool.
- A graphics driver can keep video memory it does not need. "Full" therefore means a risk of stutter, not proof.
- Some RAM has no listed owner: shared memory, drivers, and memory locked by the graphics driver. It is counted with Windows, and the amount is shown when you point at it.
- Games that shield their processes may hide their threads. The processor share is then too low.
- Folders that need administrator rights are left out of a disk scan. The number of them, and the gap to what Windows counts as used, is shown under the map.
- Tested with one AMD card. NVIDIA, Intel and integrated graphics use the same counters, but have not been tried.
