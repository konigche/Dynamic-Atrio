# PhoneBox: the island on a desk phone

[PhoneBox](https://github.com/ersinkoc/phonebox) (MIT) turns an old Android
phone into a desk panel, with a small agent on the PC. Dynamic Atrio feeds it
through the agent's own local API, so PhoneBox stays as it is and keeps
updating on its own: nothing here forks or patches it.

Settings > General > Teléfono > **PhoneBox** turns it on (off by default).
**Avisos en el teléfono** decides whether Atrio's notices also go to the
phone; render alerts always do.

## What the island sends

`poni_core::isla_phonebox` builds the values, `services::phonebox` sends them
to `http://127.0.0.1:8765` (PhoneBox takes requests from this PC without a
key). One thread waits on a channel: nothing runs at rest and nothing repeats
on a timer. A value goes only when it changed. If PhoneBox is closed, values
wait and go with the next change; notices are dropped (they'd be late). The
switch off empties the keys.

| Key (Pushed value widget) | What it shows | Comes from |
| --- | --- | --- |
| `atrio-render` | The render under way (or the last): `42%`, scene · camera, frame and time left, a progress bar; "Detenido", "Se cerró", "Listo" | 3ds Max monitor |
| `atrio-renderizando` | `on` while 3ds Max renders, `off` otherwise | 3ds Max monitor |
| `atrio-horas` | Time in 3ds Max today, and a list by scene | 3ds Max monitor |
| `atrio-tareas` | Today's tasks in Atrio as a list (late ones red, done ones green) | Atrio's tasks |
| `atrio-publicacion` | The next scheduled post: "Hoy 18:30", network · title; leaves 5 min after the post time | Atrio's notices answer |

Notices (`/api/notify`): every render notice (done, slow frame, stalled,
3ds Max closed; the last two light the night screen), the disk-low notice,
and, with **Avisos en el teléfono** on, the same Atrio notices the island
shows (urgent ones in red, lighting the night screen).

The 3ds Max values need the 3ds Max monitor on; the tasks need "Tareas de
Atrio" on. With PhoneBox on, Atrio's tasks are asked for every 10 minutes
while the PC is in use (`isla_tasks::PHONEBOX_POLL_S`), besides every minute
while the Tasks page is open; nothing while the PC is locked or the display
is off.

## Keys on the phone that act on the island

`poni.exe --accion <name>` hands an action to the running island and leaves
(`WM_APP_PHONEBOX`; exit code 0 sent, 1 unknown action, 2 no island).

| Action | What the island does |
| --- | --- |
| `render` | Opens the Render page |
| `tareas` | Opens the Tasks page |
| `nota` | Opens a quick note for Atrio's Notas (as Ctrl+Alt+N) |
| `enfoque` | Opens Focus and starts the timer |

In PhoneBox: Settings > Shortcuts > add one per action, with the command
`%LOCALAPPDATA%\Programs\DynamicAtrio\poni.exe` and the arguments
`--accion render` (and so on); then a Shortcut grid or Big button widget on a
page.

## A page and a rule to start from

1. **Pages** > new page "Atrio": a Pushed value widget for each key above
   (list style for `atrio-tareas` and `atrio-horas`, gauge style for
   `atrio-render`), a Notifications widget, and a Shortcut grid with the four
   actions.
2. **Rules** > when *a pushed value is on* `atrio-renderizando` → *show a
   page* (a page with `atrio-render` big), **only while it lasts**. The phone
   goes there while 3ds Max renders and back afterwards.

## Cost

Download: a few KB of code, no new crate. At rest: nothing new (one thread
asleep on a channel while the switch is on). On every frame: nothing. Network:
one local request per changed value, and Atrio's task list every 10 minutes
while the PC is in use, only with the switch on.

## Turning the PC on from Atrio

Atrio's "Encender la PC" (Social-manage `docs/despertador.md`) wakes the PC through a phone at home. Two island pieces
go with it:

- **PC on:** when the island starts within 15 minutes of Windows starting (`isla_phonebox::BOOT_WINDOW_S`), the Atrio
  worker posts `/api/despertar/pc-encendida` once, locked or not, retrying every 30 s while the network comes up (20
  tries). Atrio then marks the turn-on as done and tells the phone.
- **Bloquear al encender** (Settings > General > Encender la PC, off by default): for a PC that signs in by itself
  (Microsoft's Autologon), the island calls `LockWorkStation` when it starts within that window. Everything keeps
  running behind the lock; the PIN is only needed to use the screen.
- **Apagar desde Atrio** (Settings > General > Encender la PC, off by default; `isla_power`, `services/pc_power.rs`): the island
  keeps one WebSocket to Atrio (`/api/despertar/pc`, with its own sign-in), locked or not, since its job is the time nobody is
  at the PC. Atrio knows the PC is on while it is open (and tells the person after a turn-on), and sends orders down it after
  the person's fingerprint in Atrio's "Tu PC" sheet: `off` and `restart` run Windows' `shutdown /s|/r /t 0` (programs are asked
  to close, nothing is forced), `lock` calls `LockWorkStation`. Cost: one thread asleep on the receive and a "ping" every 50 s
  that Atrio's runtime answers without waking anything; Atrio's 401/404 waits 30 minutes before trying again.
