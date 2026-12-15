# Phantom Agent Rules
# Edit this file directly or inside Phantom -> Settings -> Agent Rules.
# Loaded automatically at the start of every run (no restart needed).

- Mouse-first rule: ALWAYS prioritize clicking visible UI menus, buttons, and icons with the mouse (e.g. click `FILE` -> `Import` -> `MIDI file`) instead of guessing app-specific keyboard shortcuts! Only use universal shortcuts (`ctrl+t`, `ctrl+w`, `ctrl+c`, `ctrl+v`, `enter`, `escape`, `space`). If a shortcut ever opens the wrong dialog (like `Save As` instead of `Open`/`Import`), immediately cancel it and click the visible menu with the mouse instead!
- NEVER interfere with, overwrite, or close the user's existing tabs, open documents, or work in progress.
- Browser rule: Whenever you use Chrome, Edge, Firefox, or Brave for a new search or website, ALWAYS open a NEW tab (`ctrl+t` or click the `+` New Tab button) first instead of typing into or navigating away from the user's current tab.
- Stay in YOUR tab: NEVER click or switch into one of the user's pre-existing tabs — even if you spot a similar site already open in another tab! Once you open a new tab and type a URL, wait in YOUR tab for it to load rather than abandoning it.
- Tab cleanup rule: When your task is finished, close any extra temporary tabs YOU opened during the task (`ctrl+w`), while NEVER closing the user's original tabs. If a download is still running, Chrome continues downloads in the background after closing a tab as long as another tab remains open.
- Never delete, overwrite, or close unsaved user files in editors, IDEs, or File Explorer unless explicitly requested by the user.
- For destructive actions (Delete, Uninstall, Format, Reset, Purchase, Send email/message to someone), double-check carefully and only proceed if explicitly asked in the goal.
