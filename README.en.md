# RCP UI

[简体中文](./README.md)

<img src="assets/rcp-ui.png" alt="RCP UI app icon" width="112" height="112">

RCP UI opens an SFTP file panel for the current directory in a remote Rex terminal. Press **Ctrl + Shift + J** to browse, upload, and download files and folders, and follow directory changes in the terminal.

![File selection and the download queue in the light theme](./assets/rcp-ui-demo.gif)

## Install

RCP UI supports Windows and macOS. Download the installer for your system from [GitHub Releases](https://github.com/Liripo/rcp-ui/releases).

## Open the file panel

1. On first use, open RCP UI, select the gear in the upper right, and choose **Enable Rex shortcut** in settings.
2. Connect to the host through **Remote Hosts** in Rex.
3. Focus the remote terminal pane and press the shortcut shown in the file panel.

The shortcut opens the file panel only from a remote terminal connected through **Remote Hosts**. In local terminals, Rex shows a message asking you to connect to a remote host.

Select the gear on the right side of the title bar to open settings. Select the RCP UI logo on the left for the version and project link. Under **Language**, choose **System**, **简体中文**, or **English**. By default, RCP UI uses the first supported language in your system's preferred list and falls back to Simplified Chinese. The setting applies immediately and persists across launches.

## Browse, upload, and download

| Task | Steps |
| --- | --- |
| Select files or folders | Click to select. Hold **Cmd** on macOS or **Ctrl** on Windows to add items, or hold **Shift** to select a range. When the list has focus, press **Cmd + A** on macOS or **Ctrl + A** on Windows to select all items. |
| Open a folder | Double-click the folder or select it and press **Enter**. |
| Go up a folder | Double-click **..** at the top of the list or select it and press **Enter**. |
| Browse by path | Select any folder in the path bar to see its immediate subfolders, then choose a destination. |
| Copy, paste, or enter a path | Double-click the path bar or press **Cmd/Ctrl + L**. Use the standard copy and paste shortcuts. Press **Enter** to navigate, or click outside the field or press **Esc** to exit. |
| Search the current folder | Select the search icon or press **Cmd/Ctrl + F**, then enter part of a file or folder name. Results update as you type. Press **Esc** in the search box to exit. |
| Sync once | Choose **Sync once** to open the current Rex terminal directory. |
| Follow the terminal | Choose **Follow terminal** to open the current directory and follow subsequent `cd` commands. Choose **Stop following** to return to manual syncing. |
| Refresh the folder | Select the refresh button on the right of the toolbar. |
| See the full filename | Hover over the filename. |
| Upload files or folders | Choose files or folders from the **Upload** menu, or drag them onto the file list. |
| Download a file | Right-click the file and choose **Download**, or select it and use **Download** in the toolbar. Confirm the destination and filename in the save dialog. |
| Download a folder | Right-click the folder, choose **Download**, and select a local parent folder. |
| Download multiple items | Select the items, choose **Download**, and pick a single destination. You can also right-click any selected item. |
| Delete multiple items | Select the items, then press **Delete** or choose **Delete** from the toolbar or context menu. Check the selection in the confirmation dialog. |
| Copy multiple paths | Right-click any selected item and choose **Copy path**. Each path is copied on its own line. |
| Rename | Right-click an item and choose **Rename**. Enter the new name and choose **Save**. An existing item with that name is kept. |
| View properties | Right-click an item and choose **Properties** to see the metadata available over the connection, such as size, modification time, permissions, or link target. |
| Pause or resume a transfer | Choose **Pause** or **Resume** next to a running SFTP transfer. |
| Cancel or retry a transfer | Cancel queued jobs or active SFTP transfers. A retry uses the original host and path. Choose **Transfer details** to see both paths. |

## Development

[Development guide (Chinese)](./DEVELOPMENT.md)

## Credits

- [NSH](https://nsh.dev) powers the desktop interface.
- The SFTP implementation draws on [NyaTerm](https://github.com/nyakang/nyaterm).
- RCP UI integrates with [Rex](https://www.superlogical.com/rex).
