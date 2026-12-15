# Phantom Learned Playbook (ACE — Agentic Context Engineering)
# Automatically refined after runs via incremental Reflector + Curator deltas.
# Format: [id] helpful=N harmful=M :: actionable strategy

## GENERAL
[gen-001] helpful=1 harmful=0 :: When clicking an element does not change the screen, check if it is loading or try a keyboard shortcut instead of repeating the same click.
[gen-002] helpful=1 harmful=0 :: For multi-page research or writing tasks, use read_page on key pages and store key facts via memory.add_note so they persist across app switches.

## CHROME
[chr-001] helpful=1 harmful=0 :: After opening a new tab with ctrl+t, use atomic type_text with the Address and search bar id and press_enter:true to navigate in one step.
[chr-002] helpful=1 harmful=0 :: On download pages with countdowns or link generators, wait for the countdown, click the final download button, then wait 2-3s for any Save or Download Manager dialog before returning done.

## WORD
[wrd-001] helpful=1 harmful=0 :: In Microsoft Word, use fast styling shortcuts: Ctrl+Alt+1 (Heading 1), Ctrl+Alt+2 (Heading 2), Ctrl+B (Bold), Ctrl+E (Center), Ctrl+Enter (Page Break), Ctrl+S (Save).
[wrd-002] helpful=1 harmful=0 :: When writing long paragraphs or full sections into Word, use type_text with paste:true (or >60 chars) so text inserts instantly instead of slowly character-by-character.
