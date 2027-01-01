# User guide

How to set up the app and use it. For what happens inside, see [How it works](how-it-works.md).
The [glossary](../GLOSSARY.md) defines words such as group and match.

- [Which images work](#which-images-work)
- [Put the model in place](#put-the-model-in-place)
- [Start the app](#start-the-app)
- [The path through the window](#the-path-through-the-window)
- [Open a folder](#open-a-folder)
- [Analyse a group](#analyse-a-group)
- [Name the object](#name-the-object)
- [The globe and the time](#the-globe-and-the-time)
- [Keys](#keys)
- [Settings](#settings)
- [Messages and what to do](#messages-and-what-to-do)
- [Tests](#tests)

## Which images work

An image is one FITS file (`.fit`, `.fits` or `.fts`) from a telescope. It needs:

- **Sky coordinates in the header**, also called a plate solution: a `TAN` or `TPV` projection
  with a `CD` matrix. Plate-solving software writes these.
- **The site** of the telescope: latitude, longitude (east is positive) and altitude.
- **The start time** (`DATE-OBS`, in UTC) and the **exposure** (`EXPTIME`).
- **Two-dimensional, unsigned 16-bit pixels**, at most 16,384 on a side.

The [exact header cards](how-it-works.md#1-read-an-image) are in "How it works".

The images must also suit the method:

- The telescope **follows the stars**, so the stars are points and a satellite is a line.
- Each group shows **one moving object**.
- The object is in a **high orbit**. The method is not checked on low ones.
- A group needs **three images or more**, with a pause of no more than a minute between one and
  the next.
- The exposure is long enough to draw a streak of at least **1/160 of the longer side** of the
  image. A shorter one is taken for a star.

## Put the model in place

The analysis needs the streak model, an ONNX file. It is not part of this repository
([why](adr/0002-the-thesis-model-finds-streaks.md)).

The app looks for it at `../tracker-data/model/thesis-streak.onnx`, counted from the folder that
you start the app in. From the repository folder, that is a `tracker-data` folder beside it:

```text
some-folder/
├── tracker-rs/          <- you start the app here
└── tracker-data/
    ├── model/
    │   └── thesis-streak.onnx
    └── catalogue/       <- the app saves downloads here
```

To keep the model somewhere else, set `model` in the [settings](#settings).

A different model works if it is a one-class YOLOv7 export to ONNX, without non-maximum
suppression, that reads a 640 by 640 picture.

## Start the app

```bash
cargo run -p tracker-app
```

To [download catalogue records](#name-the-object), set your Space-Track login in the same
terminal first.

The app loads the streak model in the background when it starts. If it cannot, it says why when
you press **Analyse**.

## The path through the window

```mermaid
flowchart TD
    O["Open folder"] --> G["Choose a group"]
    G --> N{"3 images<br/>or more?"}
    N -->|no| X["Analyse is greyed out"]
    N -->|yes| A["Press Analyse"]
    A --> S{"Streaks<br/>found?"}
    S -->|no| NS["No streak found"]
    S -->|yes| GL["The globe slides out"]
    GL --> C{"Catalogue saved<br/>for that day?"}
    C -->|no| D["Press Download catalogue"]
    D --> C
    C -->|yes| M{"An object within<br/>the limits?"}
    M -->|yes| MM["Match: both orbits<br/>on the globe"]
    M -->|no| U["Unknown object: only<br/>the fitted orbit"]
```

The app fits its own orbit from the streaks alone, so you see it even before you download a
catalogue.

## Open a folder

Press **Open folder** (⌘O). The app reads each FITS file in the folder and its subfolders, and
sorts the images into **groups**: images of one object from one telescope, taken one after
another. [How it decides](how-it-works.md#2-group-the-images).

- It skips files and folders whose names start with a dot.
- It does not follow a linked folder.
- It stops if the folder holds more than 10,000 files and folders.

Anything that it could not read is listed under **Not read**, with the reason. The other images
still show.

Choose a group with ↑ and ↓, and an image with ← and →.

## Analyse a group

Press **Analyse** (A). The app uses three images: the **first, the middle and the last**. A long
time between images says more about the orbit than many images close together. Other images are
marked "Not used in the analysis".

You can start one analysis at a time, and look at other groups while it runs. Opening another
folder drops all results.

The picture can show these marks. The **Box**, **Streak** and **Catalogue** buttons under it show
or hide each one:

| Mark | Meaning | Key |
|------|---------|-----|
| Yellow box with a number | The box that the model found for the moving object, and its confidence from 0 to 1 | `b` |
| Teal line | The measured streak | `s` |
| Pink rings | Where the catalogue puts the object at the start and the end of the exposure | `c` |

Other boxes from the model are not shown. With no streak found, there is no box.

**"Filled in, not detected"** means that the model missed the object in this image. The app knew
from the other images where to look, and measured a line there.

## Name the object

The app names an object by looking for it in the Space-Track catalogue records of the day of the
images. It saves one file of records for each day.

### Log in

You need a [Space-Track](https://www.space-track.org) account. The app reads the login from two
variables. In zsh, this keeps the password out of your shell history:

```bash
read -r "SPACETRACK_USER?User: " && read -rs "SPACETRACK_PASSWORD?Password: "
export SPACETRACK_USER SPACETRACK_PASSWORD
cargo run -p tracker-app
```

### Download

When there are no records for the day, press **Download catalogue** (D). The app gets the records
from 5 days before to 5 days after, for each object that turns less than four times a day. Then it
searches again.

- Nothing downloads on its own.
- One download runs at a time. You cannot cancel it. Each of its two requests gives up after
  2 minutes.
- The app does not ask for a saved day again. To get it again, delete the file
  (`YYYY-MM-DD.tle` in the catalogue folder), press **Analyse** again, then **Download
  catalogue**.
- Space-Track limits how often you can ask, and its terms can forbid sharing what you download.
  Keep the files out of git.

### Read the candidates

The list under the picture holds the **candidates**: catalogue objects within 1 degree of the
streaks. It shows up to 5, and more when more than 5 are within the limits.

Each row shows the name, the catalogue number, the **offset** (the difference in position in
arcminutes: ′, a sixtieth of a degree) and whether the motion agrees.

The **match** is the nearest object that is within both limits, 5′ in position and 10% in motion.
Its name is at the top of the list, and its row has a pink ring. With no match, the window says
**Unknown object**. In a low window the list shows two rows at a time: scroll to see the rest.

## The globe and the time

The app starts with no globe and no time bar. Both come out the first time that the group on
screen has streaks, and the globe slides in from the right. After that they stay out. A group that
you have not analysed shows the Earth with no orbit.

**Hide globe**, at the top right, or `g`, puts both away. **Show globe** brings them back. While
they are away, play stops, and the keys of the globe and the time do nothing. A new analysis does
not bring them back. Opening another folder leaves them as they are.

| Line on the globe | Meaning |
|-------------------|---------|
| Solid pink, with a dot | The orbit that the catalogue publishes for the match |
| Dashed green, with a ring | The circular orbit that the app fitted to the streaks |

The part of an orbit behind the Earth is faint. The orbit stays still and the Earth turns under
it.

Under the globe:

- **Distance from the telescope at the images**, with a ±, and the **tilt** of the orbit from
  the equator. [What the ± covers](how-it-works.md#how-sure-is-it).
- **"Another circle also fits"**: a short arc can fit two orbits. Both are listed.
- **"The catalogue orbit is stretched"**: our orbit is always a circle, so it can be far off.

Under the time bar, **"Our orbit and the catalogue orbit differ by …"** is the angle between
them as the telescope sees it, at the time of the slider. Move the time and watch how fast the gap
grows.

The slider goes 24 hours each way from the start of the group. **Play** moves one hour each
second. Drag the globe to turn it, and scroll to zoom.

## Keys

| Key | Action |
|-----|--------|
| ⌘O | Open a folder |
| ⌘Q | Quit |
| ↑ ↓ | Previous or next group |
| ← → | Previous or next image |
| `a` | Analyse the group |
| `d` | Download the catalogue records that the group needs |
| `b` `s` `c` | Show or hide the box, the streak, the catalogue position |
| `g` | Hide or show the globe and the time bar |
| Space | Play or pause |
| `,` `.` | Back or on by 10 minutes |
| `0` | Back to the time of the images |
| Shift with an arrow | Turn the globe |
| `=` `-` | Zoom in or out |

Space, `,`, `.`, `0`, Shift with an arrow, `=` and `-` work only while the globe is out.

## Settings

Settings are optional. Put a `tracker.toml` in the folder that you start the app in. The app
reads it when it starts, and each time you press **Analyse** or **Download catalogue**. A relative
path in it starts at the folder of the file. A new `model` path, or a changed model file, is loaded
at the next **Analyse**.

```toml
confidence = 0.3
model = "../tracker-data/model/thesis-streak.onnx"
catalogue = "../tracker-data/catalogue"
match_arcmin = 5.0
match_percent = 10.0
eccentricity = 0.01
```

| Setting | What it does | Allowed |
|---------|--------------|---------|
| `confidence` | The least confidence of a box from the model | above 0, up to 1 |
| `model` | Where the model file is | a path |
| `catalogue` | The folder of the saved records | a path |
| `match_arcmin` | How far a match can be from the streaks, in arcminutes | above 0, up to 60 |
| `match_percent` | How much the motion of a match can differ, in percent | above 0, up to 100 |
| `eccentricity` | Warn when the orbit of the match is more stretched than this | above 0, up to 1 |

The app refuses a setting that it does not know, and a file over 64 KiB.

## Messages and what to do

### Opening a folder

A message in the middle of the window is about the whole folder. The other messages are listed
under **Not read**, one for each file or folder.

| Message | What to do |
|---------|------------|
| No .fit, .fits or .fts files in this folder | Choose the folder that holds the images |
| No image could be read | The reasons are under **Not read** |
| the folder holds more than 10000 files and folders | Choose a smaller folder |
| cannot read the folder | Check the permissions of the folder |
| no sky coordinates in the header | Plate-solve the image first |
| the header has no CD matrix | Plate-solve it with software that writes a `CD` matrix |
| the header has no … keyword | Add the card. See [the cards](how-it-works.md#1-read-an-image) |
| the … keyword has a bad value | Fix the card that it names |
| only two-dimensional unsigned 16-bit images are supported | Save the image in that form, at most 16,384 pixels on a side |
| unsupported projection or distortion | Plate-solve it as plain `TAN`, or `TPV` with no term above `PV1_10` and `PV2_10` |
| not a readable FITS file / the file ends before the last pixel | The file is damaged. Copy it again |
| cannot open it | Check the permissions of the file |
| a linked folder is not read | Open that folder itself |

### Analysis

| Message | What to do |
|---------|------------|
| Needs 3 images | The group is too small to analyse |
| cannot use the model file … | [Put the model in place](#put-the-model-in-place) |
| cannot read image … again | The file changed or moved. Open the folder again |
| cannot read the settings file / the settings file is not valid | Fix `tracker.toml`. The message says what is wrong |
| No streak found | The model must find the object in at least two of the three images, moving steadily in a straight line, and the app must measure a line in two. Try a lower `confidence` in `tracker.toml`. A [very short streak](#which-images-work) is also rejected |
| Image …: nothing was measured | The other images still count |
| No orbit fits these streaks | Fewer than 3 streak ends are on the images, or no circle passes near them |

### Catalogue

| Message | What to do |
|---------|------------|
| No catalogue for … | Press **Download catalogue** |
| no Space-Track login | Set the two variables, then start the app again |
| Space-Track refused the login | Check the user name and password |
| Space-Track answered with status … | The rest of the line says why |
| cannot get a reply from Space-Track | Check the network, then press the button again |
| Space-Track has no records around … | There is nothing to match for that day |
| … is too large or holds no element sets | Press **Download catalogue** to replace the file |
| the reply from Space-Track is too large or holds no element sets | Try again later |
| cannot read or write the saved records | Check the permissions of the catalogue folder |
| Nothing in the catalogue is near the streaks | The object is not in the records |
| … objects are within the limits | Objects sit close together. The match can be a neighbour |

A download that fails is also printed in the terminal, so you can copy it. It is not tried again
on its own.

## Tests

```bash
cargo test                        # tests that need no local files
cargo test -- --include-ignored   # also the tests that use local images
```

The tests that use local images fail when the files are not there. They are for a machine that
has the images, the model and downloaded records. By default they read these folders beside the
repository. A variable changes each one:

| Variable | Default | Holds |
|----------|---------|-------|
| `TRACKER_IMAGES` | `../tracker-data/images` | One group in each subfolder |
| `TRACKER_MODEL` | `../tracker-data/model/thesis-streak.onnx` | The model |
| `TRACKER_CATALOGUE` | `../tracker-data/catalogue` | Records that you downloaded in the app |
| `TRACKER_REFERENCE` | `../tracker-data/reference` | Answers from the scripts below |

The test that reads images compares them with answers from [astropy](https://www.astropy.org).
Write the answers before the first run, and again when the images change. This needs [uv](https://docs.astral.sh/uv/).

```bash
uv run --locked --script tools/reference.py ../tracker-data/images ../tracker-data/reference
```

The streak test also needs the answers of the author's Python prototype, which is not part of
this repository:

```bash
uv run --locked --script tools/streak_reference.py ../tracker-data/prototype/orbit_probe.py \
    ../tracker-data/images ../tracker-data/reference
```

Keep these answers out of git: they come from the real images.

Before a pull request, run these. `cargo audit` and `cargo deny` need
`cargo install cargo-audit cargo-deny` once.

```bash
cargo fmt
cargo clippy --all-targets --all-features -- -D warnings
cargo audit
cargo deny check licenses sources
cargo test
```

### What CI checks

```mermaid
flowchart LR
    P["Pull request"] --> C["security, lint, test"]
    M["Push to main,<br/>or a run by hand"] --> C & B["build-macos"]
    W["Each Monday"] --> S["security alone"]
    C -->|"a push to main,<br/>all pass"| G["tag"]
```

The checks run side by side.

- **security**: no commit of any branch adds a telescope image, model or catalogue file, or a
  binary file such as a picture or an archive, even if a later commit deletes it. The one
  exception is a PNG screenshot in `docs/screenshots/`.
  [gitleaks](https://github.com/gitleaks/gitleaks) finds no secret in the history. `cargo audit`
  finds no known vulnerability. `cargo deny` accepts the licence and the source of each crate:
  `deny.toml` lists them. Each check runs when another one fails.
- **lint**: `cargo fmt` and `cargo clippy`, on Linux.
- **test**: `cargo test`, on Linux. It builds with no optimisation, to be quick.
- **build-macos**: a release build of the app. It does not open the window. A pull request does
  not run it, because a macOS job can wait a long time for a runner.

`main` requires `security`, `lint` and `test`: a pull request cannot merge while one of them
fails. An admin of the repository can override this, and can push directly.

CI runs only after a push, and this repository is public. It cannot stop a file from becoming
public.

### Tags

A push to `main` that passes the three checks gets a tag.
[git-cliff](https://git-cliff.org) reads the commits since the last tag and gives the number, as
[`cliff.toml`](../cliff.toml) sets. The first tag is `v0.1.0`.

- A breaking change raises the middle number: `v0.1.4` becomes `v0.2.0`. Mark it with `!`, as in
  `feat!: change the settings file`, or with a `BREAKING CHANGE:` footer. The footer counts only
  when the title starts with a type, such as `feat:` or `fix:`.
- Each other push raises the last number: `v0.1.4` becomes `v0.1.5`.
- With a squash merge, make sure that the title of the new commit has the `!`. For a pull
  request with one commit, GitHub takes that title from the commit, not from the pull request.
- Do not use `[skip ci]`. Such a commit gets no tag until the next push. A pull request that ends
  with one cannot merge without an override, because the required checks never run.
- This rule holds while the version starts with `0`. From `1.0.0`, `!` raises the first number
  and `feat` the middle one. No push goes to `1.0.0` on its own: make that tag by hand.

A tag does not change the version in `Cargo.toml`, and it builds no release files.
