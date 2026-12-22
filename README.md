<img src="docs/images/icon.png" width="72" alt="">

# Freeplay

**Is there room for the game?** Freeplay is a small Windows program that shows whether a game fits on your PC right now, which few apps to close if it does not, and what held you back after you have played.

In mechanics, *free play* is the clearance between two parts. Here it is the clearance around your game. [Norsk versjon](README.no.md)

![The game is drawn as a block in your RAM and video memory, with the room to spare measured underneath](docs/images/ready.png)

## What it does

**Before.** Pick a game you have installed. Freeplay draws it as a block in your RAM and video memory. If it sticks out, the fewest apps that make it fit are already marked. You decide, Freeplay asks them to close, and then it measures what that gave.

**During.** Minimise it. Freeplay notices the game and measures once a second. It draws nothing over the game and does not touch it.

**After.** One sentence about what set the limit, and what helps. The measurement replaces the estimate the next time you play.

![A session where video memory was full 41% of the time](docs/images/session.png)

It also finds what fills a disk, and tells what can be made again from what you have to judge yourself.

![A map of the disk, with build files marked](docs/images/disk.png)

The pictures show made-up data. Try the same with `freeplay.exe --demo`.

## Get it

Download the ZIP from the releases page, unpack it and open `freeplay.exe`. There is no installer. 64-bit Windows 11. It should also run on Windows 10 from version 1809, but nobody has tried.

**Windows will probably warn you.** The program is not signed, so SmartScreen does not know it. Do not click past such a warning out of habit: compare the SHA-256 on the release page with `Get-FileHash` first, or [build it yourself](CONTRIBUTING.md).

## What it will not do

| | |
|---|---|
| Empty RAM, clean the registry, stop services, raise priorities | Moves the problem or does nothing you can measure |
| Force an app to close | You could lose work. Freeplay sends the same message as the X on the window, and the app may say no |
| Delete for good | Folders go to the Recycle Bin, and only build files and package caches it recognises by what lies around them |
| Show frames per second | Windows requires extra rights for that. Freeplay does not ask for them |
| Give your PC a score | It cannot be checked |

## What it touches

- Two things, each after you confirm: asking an app to close, and moving a build folder to the Recycle Bin. All such code is in [`src/act.rs`](src/act.rs), and a [test](tests/safety.rs) fails if it turns up elsewhere.
- No network code, no telemetry, no administrator rights.
- Its own files are in `%LOCALAPPDATA%\Freeplay`: settings, sessions, and folder sizes from disk scans. Delete that folder and the program, and nothing is left.

## What it costs to run

Measured on one PC with Windows 11 (8 cores, 32 GB RAM) with the window at its normal size, while another program was rendering. Processor use is counted in cycles, not in Windows' coarse clock ticks:

| | Freeplay 0.2 | 0.1 prototype |
|---|---|---|
| Working set | 37 MB | 113 MB |
| Video memory | 0 MB | 99 MB |
| Processor, window visible | about 1% of one thread | about 1% |
| Processor, minimised | 0.3% of one thread | 0.8% |
| Program file | 6.0 MB | 12.7 MB |

Reading the folder lists of a 218 GB system disk took about 2 seconds with a warm file cache. The first time takes longer.

## How sure is it?

Solid blocks are measured. Hatched blocks with `≈` are estimates. What Windows does not reveal is named as unknown. [How it measures](docs/how-it-measures.md) lists the sources, the limits and the known weaknesses.

## Build it

```powershell
git clone https://github.com/ZappyEmil/freeplay
cd freeplay
.\tools\setup.ps1   # only if you do not have Rust. Stays inside this folder
.\build.ps1
```

More in [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

Not decided yet. Until a `LICENSE` file is here, the source may be read, but not reused. Libraries and typeface: [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

Freeplay is not connected to Microsoft, Valve, Epic Games or any other company whose names appear in it.
