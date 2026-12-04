# 3ds Max: renders and work time

Dynamic Atrio follows 3ds Max through a small MaxScript the island ships
(`crates/poni/res/max/atrio-max.ms`, embedded with `include_str!`).
Settings > General > 3ds Max turns the monitor on and installs the script
into every `%LOCALAPPDATA%\Autodesk\3dsMax\<version> - 64bit\<LANG>\scripts\startup\`
folder; 3ds Max runs it the next time it opens.

## What the script writes

All in `%LOCALAPPDATA%\DynamicAtrio\max\` (UTF-8 JSON, times in UTC, each
file written to a `.tmp` and moved into place):

| File | What |
| --- | --- |
| `render-<pid>.json` | The job of that 3ds Max: scene, camera, renderer, size, range, frames done, the frame under way, every finished frame (number, seconds, when, thumbnail). Written at each frame and once a minute while it renders. |
| `thumbs\<job>-<frame>.jpg` | A 480 px JPEG of each finished frame. |
| `work-<day>-<pid>.json` | Seconds in 3ds Max that day, by scene. |

Work time counts in 10 s steps only with 3ds Max in front and the mouse or
keyboard used in that step (`GetLastInputInfo`, compiled in memory with
`CSharpUtilities.CSharpCompilationHelper` on 3ds Max 2026+ and
`CSharpCodeProvider` before; without either, a viewport redraw plus a mouse
move). A pause of up to a minute between steps counts too; time while
rendering doesn't. Files older than 14 days are deleted by the script.

## The island

`services::max` waits on Windows' change notice for that folder (nothing at
rest), reads it (`poni_core::isla_max`) and, while a job renders, reads 3ds
Max's CPU time once a minute: under 2 % of a core for 5 minutes is "seems
stuck", the process gone is "3ds Max closed", a frame over 3× the mean (and
10 minutes) is "slow". Each of those, and a finished job, is a notice on the
island; Atrio pushes the same to the phone.

- Closed island: `Activity::Render` (ring and "Render 12/48"), after music
  and the timer unless the job needs a look.
- Render page: the newest frame, scene, camera, progress, mean frame, time
  left, other recent jobs, today's time in 3ds Max, the output folder and
  Atrio's Renders page.
- Atrio (`services::oyenza`): each job's latest state at most every 30 s
  while it changes and every 5 minutes otherwise, then its newest thumbnail;
  the hours at most every 5 minutes. API: Atrio's `docs/isla.md`, "3ds Max".
  Old files from before the island started are shown but not sent again.
- Modo render (on by default, under the monitor's switch): while a job
  renders, `SetThreadExecutionState(ES_SYSTEM_REQUIRED)` on the UI thread
  keeps Windows from sleeping; the display may still turn off.
- When a job starts, the output's drive and F: (if any) are checked once:
  under 20 GB free is a notice.

Cost: nothing runs while the monitor is off (the default). On, one thread
sleeps on the folder; while a render runs, one `GetProcessTimes` a minute
and the uploads above.
