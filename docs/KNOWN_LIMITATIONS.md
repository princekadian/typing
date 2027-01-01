# Known limitations

**Timing.** Key presses get their time when the window system hands them over. Keys that arrive
within one frame are spread over that frame, so a single interval can be off by up to one frame (16
ms at 60 Hz). Averages are hardly affected.

**Fingers.** Finger statistics are estimates from the assignment in the settings.

**Keyboard layouts.** The layout in the settings must match the one in the operating system. The
application does not change or detect it. Characters typed through dead keys or AltGr count, but the
keyboard picture shows only the base and Shift levels.

**Input methods.** Text committed by an input method is accepted. The text being composed is not
displayed in place, so Chinese, Japanese and Korean are not practical to train. Right-to-left
scripts are not supported.

**Languages.** The interface is English. Word lists exist for English, Spanish, French and German.
The bundled sentences, paragraphs and advanced words are English.

**Typing font.** Lines are split by the width of single characters. Ligatures and kerning of unusual
fonts can make a line a little wider or narrower. Changing the weight needs a variable font or a
system font with a bold style.

**Long histories.** Deleting a session recalculates all statistics of the profile. See
[the measurements](BENCHMARKS.md). Typing stays possible meanwhile.

**Memory.** The idle application needs about 50 MB, more than the 40 MB aimed for. An empty window with
the same libraries already takes 36 MB. See [the measurements](BENCHMARKS.md).

**Vertical sync** and the window mode of a new session take effect at the next start.

**Packages.** The Windows files are not code-signed. Linux and macOS have no package. The tests run
on Linux and Windows. macOS should build but has not been tested.
