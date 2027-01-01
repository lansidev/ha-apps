# listyeet

Home Assistant add-on that shows one CalDAV todo list (VTODO) in the sidebar, sorted by your own rules:

- **Categories** are the tabs, in your order.
- **Items** have a name and a regex that is matched against the todo title (case-insensitive). The item list is ordered: the first matching regex wins.
- Every category has its own ordered **subcategories**, and every subcategory its own ordered list of items. Todos are shown under their subcategory heading, ordered by item; todos without a match (or whose item is in no category) appear at the bottom under "Other".

Example: categories are supermarkets (Aldi, DM, Rewe), subcategories are their departments ("Vegetables", "Dairy") in walking-route order, and items are products in shelf order. The item "Tomatoes" with regex `tomat` catches "cherry tomatoes" and "vine tomatoes". If the item "Quark" is in both Aldi and Rewe, the arrow button next to the todo moves it to the next category carrying that item (Aldi → Rewe → Aldi), e.g. when it is sold out.

Checking a todo off marks it completed on the CalDAV server. The UI and the option labels follow the Home Assistant language (English or German).

## Installation

Add-on Store → ⋮ → Repositories → add `https://github.com/lansidev/ha-apps`, then install **listyeet**.

The Supervisor builds the image on the host (Rust compile, takes a few minutes).

## Options

| Option | Meaning |
|---|---|
| `caldav_url` | URL of the CalDAV todo collection, ending with `/`, e.g. `https://cloud.example.com/caldav/<user>/<list-id>/` |
| `caldav_metadata_url` | Optional: URL of a second CalDAV todo collection, ending with `/`, shown as a plain checklist (see [Metadata list](#metadata-list)). Uses the same username and password |
| `username` | CalDAV username |
| `password` | CalDAV password or app token |

## Usage

The input bar at the bottom adds a todo: type it and press Enter (Return on the iPhone). It is merged, labeled and sorted like a todo added in any other app. If it ends up on another category than the tab on screen (its rules point there, or it was merged into a todo there), a toast above the input bar says where, e.g. `Zusammengefasst mit „2 Äpfel“ auf Rewe`; tapping it opens that tab.

Tapping the title of a todo edits it: Enter (Return on the iPhone) or tapping elsewhere saves, Escape cancels. The new title is merged, labeled and sorted like an added todo, with the same toast if the todo ends up on another category. The checkbox at the left checks a todo off.

A todo whose title contains `?` (e.g. `Hafermilch?`: not sure whether there is some at home) is shown in red. The check mark at the right of its row (left of the arrow) removes every `?` from the title: it is needed after all.

**Show completed** in the ⋮ menu (top right) also shows the completed todos, greyed out and struck through after the open ones of their subcategory; unchecking one (or tapping its title) makes it open again. **Hide completed** in the same menu hides them again. listyeet always starts with them hidden.

**Delete completed** in the ⋮ menu removes every completed todo from the CalDAV list for good, also when they are hidden. It asks first and names how many; it is greyed out when there are none. A todo reopened on another device in the meantime is kept.

Swiping left over the list goes to the next tab, swiping right to the previous one; in the settings too.

Open **listyeet** in the sidebar, then **Settings** in the ⋮ menu (top right). The settings have five tabs: **General** (the title of the [metadata list](#metadata-list)), **Categories** (categories and their subcategories), **Items**, **Amounts** (units, see [Merging amounts](#merging-amounts)) and **Import / export**. Categories, subcategories and items (in a subcategory and in the **Items** tab) are reordered by dragging their grip (the dotted handle at the left of the row; ↑/↓ while it has the keyboard focus). Picking an item in a subcategory that already sits in another subcategory of the same category moves it. The **Items** tab starts with **Suggestions**: the todos no regex matches yet, without amount and `?`. Pick the subcategories one is available in (one per category), optionally with a regex (default: its name), then **Save**: every suggestion with a subcategory becomes an item and its todo is sorted right away. `+` adds a suggestion as an item at once, also without subcategories. `✕` hides a suggestion until the settings are opened again. Rules are stored in `/data/listyeet.json`. The list is synced every 15 seconds.

### Metadata list

With `caldav_metadata_url` set, **Metadata** in the ⋮ menu (above **Settings**) opens that second list. Its title in the menu and above the list is set in **Settings → General** (empty: "Metadata", "Metadaten" in German); it is stored with the rules and part of Import / export. The list is one plain list of checkable todos with their title and, below it, their notes (VTODO `DESCRIPTION`). There are no categories, rules, merging, labels or sort order rewrites: listyeet shows it as it is on the server (open ones first, in the server's `X-APPLE-SORT-ORDER`, then by title) and syncs it every 15 seconds like the main list. The checkbox checks a todo off or reopens it, the input bar adds a todo to it while it is open, and **Show completed** / **Hide completed** apply to it too. The arrow at the top left goes back to the categories. Without `caldav_metadata_url` the menu entry is greyed out.

### Notes label

listyeet writes the placement into the first line of each sorted todo's notes (VTODO `DESCRIPTION`, "Notes" in Apple Reminders) as `Category > Subcategory`. Other note lines are kept below it. This line decides which category a todo is in:

- Editing the category name in that line (e.g. on the phone) to another category carrying the item moves the todo.
- An invalid label is reset on the next sync; unsorted todos get no label.
- Renaming a category resets the todos moved there to their first category.
- A first note line containing ` > ` is always treated as the label and gets overwritten.

### Order on the server

The list on the CalDAV server is ordered like listyeet (category, subcategory and item order, then "Other") via `X-APPLE-SORT-ORDER`. In Apple Reminders, set the list to sort "Manual". listyeet only rewrites the sort order of todos that are out of order: checking a todo off rewrites no other todo, and an added or moved todo usually only itself (rewriting a todo while Apple Reminders checks it off makes Reminders undo the check-off). Manual reordering in other clients is overwritten on the next sync.

### Import / export

The settings tab **Import / export** shows the rules as JSON (the content of `/data/listyeet.json`, items and categories with numeric IDs, the units and `metadata_title`). Copy it, edit it in any editor and paste it back: **Import** validates it, replaces all categories, subcategories, items, units and the metadata title and saves immediately.

### Merging amounts

Open todos naming the same thing are merged on the server: one of them gets the summed amount, the others are deleted and their extra note lines are kept in the remaining todo. "Same thing" means the same text after the amount (case-insensitive) and the same kind of unit: pieces (`5 Milch`, `2x Brot`; no amount counts as 1), mass (`g`, `kg`), volume (`ml`, `l`) or one of the units in the settings tab **Amounts**.

Each unit there is its own kind with a singular and an optional plural, e.g. `Glas`/`Gläser` and `Pck` (the defaults). They match case-insensitively after the number, with or without a space and with an optional `.` (`2Gläser`, `1 pck.`). The merged title uses the singular for exactly 1, otherwise the plural. Suggestions drop the unit too (`2 Gläser Sauerkirschen` → `Sauerkirschen`).

- `200g Mandeln` + `350g Mandeln` → `550g Mandeln`
- `500g Karotten` + `1kg Karotten` → `1,5kg Karotten`
- `Milch` + `2 Milch` → `3 Milch`
- `3 Tomaten` + `Tomaten?` → `4 Tomaten?`: a `?` is ignored when comparing and kept in the merged title.
- `1 Glas Sauerkirschen` + `2 Gläser Sauerkirschen` → `3 Gläser Sauerkirschen`
- `1 Pck Bourbon Vanille` + `1 Pck Bourbon Vanille` → `2 Pck Bourbon Vanille`
- `500g Rispentomaten` and `500g Strauchtomaten` stay separate, as do `200g Mandeln` and `2 Mandeln`, and `1 Glas Sauerkirschen` and `2 Sauerkirschen`.

## Updating

Every change on `main` raises `version` in `config.yaml` (GitHub workflow `bump-version`). Then Add-on Store → ⋮ → "Check for updates" → Update.

Rules from 0.1.0 (categories holding subcategories with regexes directly) are converted on start: those subcategories become items, and each category gets one subcategory named like the category, holding them in the previous order. Rename it and split it in the settings.
