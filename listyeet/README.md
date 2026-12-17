# listyeet

Home Assistant add-on that shows one CalDAV todo list (VTODO) in the sidebar, sorted by your own rules:

- **Categories** are the tabs, in your order.
- **Items** have a name and a regex that is matched against the todo title (case-insensitive). The item list is ordered: the first matching regex wins.
- Every category has its own ordered **subcategories**, and every subcategory its own ordered list of items. Todos are shown under their subcategory heading, ordered by item; todos without a match (or whose item is in no category) appear at the bottom under "Other".

Example: categories are supermarkets (Aldi, DM, Rewe), subcategories are their departments ("Vegetables", "Dairy") in walking-route order, and items are products in shelf order. The item "Tomatoes" with regex `tomat` catches "cherry tomatoes" and "vine tomatoes". If the item "Quark" is in both Aldi and Rewe, the arrow button next to the todo moves it to the next category carrying that item (Aldi → Rewe → Aldi), e.g. when it is sold out.

Checking a todo off marks it completed on the CalDAV server. The UI and the option labels follow the Home Assistant language (English or German).

## Installation

Add-on Store → ⋮ → Repositories → add `https://github.com/lansidev/listyeet`, then install **listyeet**.
Alternatively copy the folder `listyeet/` to `/addons/listyeet` on the Home Assistant host and install it from "Local add-ons".

The Supervisor builds the image on the host (Rust compile, takes a few minutes).

## Options

| Option | Meaning |
|---|---|
| `caldav_url` | URL of the CalDAV todo collection, ending with `/`, e.g. `https://cloud.example.com/caldav/<user>/<list-id>/` |
| `username` | CalDAV username |
| `password` | CalDAV password or app token |

## Usage

Open **listyeet** in the sidebar, then the gear icon (top right) to edit categories, their subcategories and the items. Picking an item in a subcategory that already sits in another subcategory of the same category moves it. Rules are stored in `/data/listyeet.json`. The list is synced every 15 seconds.

### Notes label

listyeet writes the placement into the first line of each sorted todo's notes (VTODO `DESCRIPTION`, "Notes" in Apple Reminders) as `Category > Subcategory`. Other note lines are kept below it. This line decides which category a todo is in:

- Editing the category name in that line (e.g. on the phone) to another category carrying the item moves the todo.
- An invalid label is reset on the next sync; unsorted todos get no label.
- Renaming a category resets the todos moved there to their first category.
- A first note line containing ` > ` is always treated as the label and gets overwritten.

### Order on the server

The list on the CalDAV server is ordered like listyeet (category, subcategory and item order, then "Other") via `X-APPLE-SORT-ORDER`. In Apple Reminders, set the list to sort "Manual". Manual reordering in other clients is overwritten on the next sync.

## Updating

Bump `version` in `config.yaml`, push, then Add-on Store → ⋮ → "Check for updates" → Update.

Rules from 0.1.0 (categories holding subcategories with regexes directly) are converted on start: those subcategories become items, and each category gets one subcategory named like the category, holding them in the previous order. Rename it and split it in the settings.
