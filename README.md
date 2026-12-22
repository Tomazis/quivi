# Quivi

Quivi is a Windows image viewer and comic reader written in Rust. Browse a folder as a zoomable canvas, open a page for a closer look, then return to the same spot. The file list stays available in both views.

[Руководство на русском](RUST.md) · [Feature checklist](PARITY.md) · [MIT License](LICENSE.txt)

## Install on Windows

Run **Quivi-Setup.exe** to install for the current user. Setup adds a Start menu shortcut and registers Quivi with **Open with**. Choose file associations in Windows Settings → Apps → Default apps. You can also run **Quivi.exe** directly without installing it.

To update, close Quivi and run the new installer. To uninstall, use Windows Settings → Apps → Installed apps. Personal preferences remain in `%APPDATA%\Quivi`. Portable mode stores settings beside the executable.

## Browse and read

| Action | Default control |
| --- | --- |
| Open files | Ctrl+O |
| Previous or next image | Left or Right |
| Switch between viewer and canvas | C |
| Open an image on the canvas | Double-click |
| Return to the canvas | Click × or double-click the open image |
| Zoom around the pointer | Mouse wheel |
| Pan | Drag with the left or middle mouse button |
| Drag a file into another app | Ctrl-drag the image, or drag its file list entry |
| Toggle two-page view | Ctrl+E |
| Play or pause animation | P |
| Toggle metadata | M |
| Toggle full screen | F11 |
| Open settings | F4 |

The canvas and viewer toolbar fades when the pointer leaves it. Use **View → Quick toolbar** to hide it. For a single scan containing two pages, use **View → Fit half of wide pages**. Reading options include right-to-left navigation, bookmarks, and scaling without enlarging small images.

Folders are scanned and sorted in the background. The counter shows how many images were found, then how many are still being added or decoded for the current view. The canvas keeps images in place as the list grows. Scroll to the bottom to follow new entries, or scroll up to keep your place. Changing folders cancels the previous scan.

## Organize and edit

- Browse folders and archives, toggle hidden items and thumbnails, and sort by name, size, or modification date.
- Use Ctrl-click to toggle individual items, Shift-click to select a range, and Ctrl+A to select the entire list, including folders and archives. Ctrl+Shift+N creates a folder. Delete shows the selected paths before removal.
- Find exact pixel duplicates or visually similar images. Inspect metadata, including generation parameters and ComfyUI workflows.
- Drag images into **Combine & split** to snap them to any side of another image. Export a transparent PNG or save the pieces as separate files.
- Customize keyboard and mouse controls, the interface language, theme, and canvas cache in **File → Settings**.

## Formats

Quivi reads JPEG (including JIF and JFIF), PNG, GIF, WebP, BMP, TIFF, ICO, TGA, PNM, HDR, Farbfeld, and supported DDS variants. GIF, animated WebP, and APNG play in the viewer. The canvas uses still previews.

ZIP and CBZ work out of the box. RAR and CBR require 7-Zip in its standard Windows installation directory. Password-protected archives are unsupported. Extracted pages are temporary. Move or delete the archive as a whole from the File menu.

## Build from source

Use stable Rust with the Windows MSVC toolchain, Visual Studio C++ Build Tools, and the Windows SDK. If the SDK is installed in a custom location, set `RC` to the path of `rc.exe`.

```powershell
cargo test --release --locked
cargo build --release --locked
.\target\release\quivi.exe "D:\Pictures"
```

To build the per-user installer, install NSIS 3 and run `makensis installer.nsi` from the repository root after building the release executable. The installer is written to `target\Quivi-Setup.exe`.

**Help → Check for updates** checks [GitHub releases](https://github.com/Tomazis/quivi/releases) for stable version tags with a matching installer asset. Daily checks are opt-in.

## Credits and license

This Rust edition builds on [Quivi](https://quivi.sourceforge.net/) by Conrado Porto Lopes Gouvea and [Quivi-64](https://github.com/qazmlpok/quivi) by qazmlpok. It retains the original artwork and translation catalogs.

Quivi is distributed under the [MIT License](LICENSE.txt). Third-party dependencies retain their own licenses.

## Reading and previews

Use **Reading → Webtoon** for a continuous strip. Scroll to read, drag to pan, and hold Ctrl while scrolling to zoom. **Manga** places the first page on the right and **Comics** on the left. Both advance by two pages. Use **Reverse spread** on the viewer toolbar to swap sides.

**Transparency grid** shows a checkerboard behind transparent pixels. Select a single image outside an archive and press **F2** to rename it while keeping its extension.

In **Settings → Viewing**, set **Canvas columns** to 0 for automatic layout or choose 1–256 columns. Zooming out prioritizes previews near the pointer by default. A 320 × 320 preview uses 400 KiB of pixel data. Previews and navigation thumbnails share a separate budget (8–8192 MiB, default 128 MiB). Full textures have a 512 MiB budget. Loading a full image also creates its preview if needed. For 10,000 square previews at 320 px plus their navigation thumbnails, allow 4096 MiB of pixel storage. Visible images can exceed these budgets. **Tools → Performance** reports process memory, CPU, I/O, texture usage, pending work and cache hits. Process I/O includes cached reads.

The file list and canvas share navigation thumbnails. After a larger texture is evicted, a thumbnail remains visible while the sharper image reloads. These thumbnails use up to half of **Preview cache**, with a maximum of 16,384 entries. **Tools → Performance → Thumbnails** shows their count and memory use.

**Settings → Viewing → Full resolution from** sets the canvas zoom threshold (150% by default). At or above it, visible cells request full textures. Below it, the canvas uses previews and can reuse list thumbnails directly at 50% or less. When visible cells are ready, Quivi preloads nearby previews within the cache budget.

**View → Minimap** toggles the overview above the column slider. Click to center the canvas or drag the blue frame to pan. Gray cells indicate missing previews. The overview uses cached pixels only.

## Tabs, comparison and export

Use **+** or **Ctrl+T** to open a tab. The menu next to **+** opens multiple files or folders in separate tabs. Middle-click a file or folder in Files, or choose **Open in new tab**. **Ctrl+Tab** and **Ctrl+Shift+Tab** cycle tabs. Hover over a tab to show ×, or middle-click it to close. **Ctrl+F4** quits Quivi. Drag along the strip to reorder tabs. Drop over the left, right, top or bottom of the canvas to split the view. Drop in the center to return to one pane. Press Esc to cancel. Drop outside Quivi to detach a tab, or onto another window running the same executable to transfer it. Moving the last tab closes its source window after acknowledgment.

On the canvas, Ctrl-click toggles an image, Shift-click selects a range and Shift-drag draws a selection box. Ctrl+A selects images only when the canvas has focus. Right-click two selected images and choose **Compare** to open them side by side. The original canvas stays open.

In **Combine & split**, enter a **Base name** or leave it empty to use each source name. **Save pieces…** starts in the source folder and adds numbered suffixes like `scan-001.png`. Name collisions produce numbered copies such as `scan-001 (2).png`.

## Viewer controls and comparison

- Drag an image from Files or Ctrl-drag it from the canvas onto the tab strip. Use the same strip for files dropped from Explorer.
- Zoom controls are on the left. Previous and next are at the bottom of the viewer. Set **Settings → Viewing → Hide controls after** to 0 to keep controls visible, or choose 1–120 seconds. The default is 3 seconds.
- Drag the separator between two views and double-click it to restore equal sizes. **Single view** keeps the focused pane and leaves both tabs open. In **Combine & split**, drag the yellow line before applying the cut.
- **Compare pixels** highlights matching pixels in green and different pixels in red. Tolerance is the largest permitted difference per channel (0–255) in premultiplied RGBA. The percentage uses every pixel in the shared top-left area at source resolution. Animation comparison uses the first frame. The overlay groups pixels in large images to fit a 2048 px texture.
- Use the GIF controls to pause, resume, step, restart, or change speed. **Frames…** opens the frame picker. Select the desired frames and use **Save frames…** to export full-size PNGs.
- Folder and archive sorting is independent from image sorting. **Type** groups folders and file extensions. Use the refresh button or F5 to rescan. Similarity search keeps the original visible, and deleting a result keeps the search window open.

## Multiple canvases

Drop folders or comic archives from Explorer or the sidebar onto the canvas. Each appears to the right in its own grid. Click a grid, including its empty space, to activate it. The file list and commands follow the active grid. Other grids reuse cached previews and show filenames for uncached images.

Choose **Arrange canvases** in the quick toolbar to see the whole group. Drag a grid near the middle of any side of another grid to snap it into place. Press **Esc** or **Done** to return. The padlock above a grid prevents dragging and closing. The × removes the grid from the workspace without deleting files.

Japanese labels use Windows fonts such as Meiryo and Noto Sans JP. Install Japanese supplemental fonts if no compatible font is available.

Browse folders in the sidebar without replacing the current canvas. **Open canvas** displays the listed folder or focuses its existing grid. Double-clicking an image opens it explicitly. **Open folders** at the top left lets you jump to a grid or collapse and expand it with − and +.

Drag the title above a grid to move it, or drag anywhere on the grid in **Arrange canvases**. Grids can overlap. Hold Shift to bypass snapping. **Settings → Viewing → Switch canvas from** sets the zoom at which an image under the center of the viewport activates its grid (default 200%). Collapsed grids are skipped.
