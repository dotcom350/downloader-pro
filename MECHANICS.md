# Mechanics sheet — modern download manager (rebuild of IDMan.exe behaviour)

Everything here was read from the original program with the Deep engine (Ghidra) or
from its string tables. Values marked **estimated** were looked for in the code but not
found (or the code was too large to read fully in this round); the rebuild uses a
reasonable stand-in for them.

## Connections

| Rule | Value | Source |
|---|---|---|
| Default max connections per download | 8 | `FUN_004fe430` @ 0x4fe430: reads `MaxConnectionsNumber`, falls back to 8 |
| Setting saved when changed | `MaxConnectionsNumber` | `FUN_004fdb10` @ 0x4fdb10 |
| Per-server override of the connection count | key `MCN\<server>` value `number` | `FUN_004fe430` @ 0x4fe430 |
| Warning text about high connection counts | shown in options | string @ 0x6960c8 |
| Choices offered in the rebuild | 1, 2, 4, 8, 16, 24, 32 | **estimated** (the list lives in a dialog resource) |
| Connection restarted on timeout | yes, restarts the connection and continues | strings @ 0x6b39f8, 0x6b6210.. used by `sub_58d2e0`, `sub_5a3d30` |
| Connection timeout | 30 s | **estimated** |
| Retries per file when downloading fails | 10 | **estimated** (option text @ 0x780726, default not found) |
| Splitting rule | file split into N equal parts; a connection that finishes takes half of the biggest part still left | **estimated** (dynamic segmentation; exact rule in `sub_5a3d30` not read) |
| Smallest part that is split again | 2 × 256 KiB | **estimated** |

## Categories (`FUN_004c87f0` @ 0x4c87f0, names also in `FUN_004c7580` @ 0x4c7580)

Each category saves into its own subfolder of the download folder (folder name = category name).

| Category | Extensions |
|---|---|
| Compressed | zip rar r0* r1* arj gz sit sitx sea ace bz2 7z |
| Documents | doc pdf ppt pps docx pptx |
| Music | mp3 wav wma mpa ram ra aac aif m4a tsa |
| Programs | exe msi |
| Video | avi mpg mpe mpeg asf wmv mov qt rm mp4 flv m4v webm ogv ogg mkv ts tsv |
| (General) | anything else, saved in the download folder itself |

## Main window (string table used by `sub_4ebbb0`)

* Toolbar: Add URL, Resume, Stop, Stop all, Delete, Delete completed, Options, Scheduler, Start queue, Stop queue.
* List columns: File Name, Q, Size, Status, Time left, Transfer rate, Last Try Date, Description.
* Left tree: categories, Unfinished, Finished, Queues (Main download queue).
* Time left formats: `%d sec`, `%d min %d sec` (strings @ 0x69fa88, 0x69fa90).
* Per-download details: status, size, downloaded, transfer rate, time left, resume capability, connection list ("Connection %d, downloaded %I64d" @ 0x6b7844).

## Queues and speed

| Rule | Value | Source |
|---|---|---|
| Files a queue downloads at the same time | allowed 1 to 10 | resource string @ 0x77b7b6 |
| Default for that number | 1 | **estimated** |
| Speed limiter | on/off + maximum KBytes/sec | `bUseSpeedLimiter` @ 0x6b8ff8 (`sub_5b7360`, `sub_5b73e0`), "Maximum download speed: KBytes/sec" @ 0x783a80 |
| Default speed limit value | 1024 KB/s (off) | **estimated** |
| Scheduler | start queue at a time, optional stop time | "Scheduler" toolbar entry; details **estimated** |
