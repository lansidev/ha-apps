# listyeet

Home Assistant add-on that shows one CalDAV todo list (VTODO) in the sidebar, sorted by your own rules:

- **Categories** are the tabs, in your order.
- **Subcategories** have a name and a regex that is matched against the item title (case-insensitive). The subcategory list is ordered: the first matching regex wins.
- Every category has its own ordered list of subcategories. Items are shown grouped by subcategory in that order; items without a match (or whose subcategory is in no category) appear at the bottom under "Other".

Example: categories are supermarkets (Aldi, DM, Rewe), subcategories are product groups ordered along each supermarket's walking route. "Tomatoes" with regex `tomat` catches "cherry tomatoes" and "vine tomatoes". If "Quark" exists in both Aldi and Rewe, the arrow button next to the item moves it to the next category carrying that subcategory (Aldi → Rewe → Aldi), e.g. when it is sold out.

Checking an item off marks it completed on the CalDAV server. The UI and the option labels follow the Home Assistant language (English or German).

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

Open **listyeet** in the sidebar, then the gear icon (top right) to edit categories and subcategories. Rules are stored in `/data/listyeet.json`. The list is synced every 15 seconds.

### Notes label

listyeet writes the placement into the first line of each sorted item's notes (VTODO `DESCRIPTION`, "Notes" in Apple Reminders) as `Category > Subcategory`. Other note lines are kept below it. This line decides which category an item is in:

- Editing the category name in that line (e.g. on the phone) to another category carrying the subcategory moves the item.
- An invalid label is reset on the next sync; unsorted items get no label.
- Renaming a category resets the items moved there to their first category.
- A first note line containing ` > ` is always treated as the label and gets overwritten.

### Order on the server

The list on the CalDAV server is ordered like listyeet (category order, then subcategory order, then "Other") via `X-APPLE-SORT-ORDER`. In Apple Reminders, set the list to sort "Manual". Manual reordering in other clients is overwritten on the next sync.

## Updating

Bump `version` in `config.yaml`, push, then Add-on Store → ⋮ → "Check for updates" → Update.
