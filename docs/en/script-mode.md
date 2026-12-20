[简体中文](../script-mode.md) · [English](script-mode.md) · [日本語](../ja/script-mode.md)

# Script

Script cuts long text into lines and sends them one at a time. The editor always holds the next line to say, with the lines after it listed underneath; once you send, the next line loads into the editor.

Script is a switch of its own, separate from the input mode: it works with both Compose & send and Live mirror.

Use it for prepared openings, announcements, readings, and subtitles that should appear line by line.

## Start a script

1. Click the **+** atop the card stack at the top right of the composer and choose **Script** to add the script card (also in **Settings › General › Script**).
2. Without a script, the import form opens. Paste the text, or click **Open file…** to read a `.txt` / `.md` file.
3. **Preview** on the right shows the lines as they are cut. Lines longer than 60 characters are marked; the display may need to turn pages for them.
4. Click **Start script**. Line 1 loads into the editor, ready to send.

You can also import from the sidebar's **Script outline** panel and turn Script on later.

### Where lines end

A full stop `。` always ends a line. These can be switched in the import form:

| Option | Default | Notes |
| --- | --- | --- |
| Question and exclamation marks | On | `？` `！` and runs such as `？！` |
| Ellipses | Off | `……`, `...` |
| Blank lines | On | A blank line also starts a paragraph, spaced apart in the outline |
| Every line break | Off | For scripts written one line per sentence |
| Latin . ! ? | On | Not when a letter or digit follows; not after `3.14`, `Mr.` or `e.g.` |
| Long lines again at a comma | Off | A line already 60 characters long is cut at its next comma |

Closing quotes and brackets after the end mark (`」` `”` `）` …) stay with their line.

### Markup

Scripts may use [markup](markup.md). Single tags such as `[wait=500]` or `[se=coin]` stay where they were written. When a paired tag such as `[b]…[/b]` spans lines, it is closed at the end of one line and opened again at the start of the next, so each line keeps its look when sent on its own.

## Read it line by line

- **Send** (Enter by default) sends the line in the editor and loads the next.
- **Change, then send**: the loaded line can be edited; what goes out is your edit, and the script's text stays as it was.
- **Say something else**: empty the editor and type; that line is sent without moving through the script, and the current line loads again afterwards.
- **Fill in this line**: when the editor holds something other than the current line (say, an aside you gave up on), the fill-in button on the script card puts the current line back in its place.
- **Previous / skip**: the ↑ ↓ buttons on the script card, or **Alt+PageUp** / **Alt+PageDown** (change them in **Settings › Hotkeys**). Going back does not take back what was already shown.
- **Jump to a line**: click any line in the Next list or the script outline.

Sending works as usual: the playback queue, chat sync and Twitch sending all apply. If a send is refused, the script does not move on.

### With Live mirror

While mirroring, a line loaded into the editor does not go on screen, so viewers do not see the next line before you say it. Sent as it is, it plays at typewriter pace, as in Compose & send; once you start editing it, it is mirrored from then on and a send commits it in place.

After the last line, the editor area says the script is finished; choose **Read again from the start** or **Close the script**.

## The script card

Click the script card to open its full panel, which holds:

- **Read again from the start**: back to line 1, read marks cleared.
- **Edit the text…**: reopens the import form with the current text and options; starting again reads the new cut from line 1.
- **Import a new script…**: replaces the current script.
- **Close the script**: deletes it and turns Script off; the input mode stays as it is.
- **Open Script Window**: shows the whole script in a window of its own.
- **Remove card**: only turns Script off; the script is kept, and adding the card again with **+** picks up where you were.

## Saving and resuming

The script and how far you have read are saved only on this computer, in the configuration folder (`script.json`), and resume after a restart. Switching characters does not switch scripts, and settings exports do not include them.

With Script off, the script stays in the sidebar outline. An untouched line in the editor is cleared; anything you changed or typed stays. Changing the input mode leaves the script alone.

## Voice input

Voice input still works with Script on, but recognised text is appended to the current line: good for adding a word, not for reading along. Reading along (sending the next line as soon as you start saying it, for live subtitles) comes in a later version.
