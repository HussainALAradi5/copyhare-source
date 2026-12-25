/** Every keyboard shortcut, one place, by where it works; F1 lists them. */
export const SHORTCUT_GROUPS: readonly { place: string; shortcuts: readonly { keys: string; does: string }[] }[] = [
  {
    place: "Everywhere",
    shortcuts: [
      { keys: "Ctrl+N", does: "New transfer" },
      { keys: "Ctrl+,", does: "Settings" },
      { keys: "F1", does: "This list" },
      { keys: "Esc", does: "Close what is open" },
    ],
  },
  {
    place: "Browse",
    shortcuts: [
      { keys: "Ctrl+C", does: "Copy the selected files" },
      { keys: "Ctrl+V", does: "Paste files here" },
      { keys: "F5", does: "Copy to the other side" },
      { keys: "F2", does: "Rename" },
      { keys: "Delete", does: "Delete" },
      { keys: "Ctrl+Shift+N", does: "New folder" },
      { keys: "Ctrl+A", does: "Select everything" },
      { keys: "Backspace", does: "Up one folder" },
      { keys: "Ctrl+L", does: "Type a path" },
      { keys: "Ctrl+D", does: "Bookmark this folder" },
      { keys: "Ctrl+H", does: "Show or hide hidden files" },
      { keys: "Ctrl+R", does: "Refresh" },
      { keys: "Ctrl+Left, Ctrl+Right", does: "Go to the other side" },
    ],
  },
  {
    place: "A copy, and the copy window",
    shortcuts: [
      { keys: "Space", does: "Pause or resume" },
      { keys: "Esc", does: "Cancel (asks first)" },
    ],
  },
  {
    place: "History",
    shortcuts: [
      { keys: "Ctrl+F", does: "Search" },
      { keys: "Up, Down", does: "Go from copy to copy" },
      { keys: "Delete", does: "Remove from history" },
    ],
  },
];
