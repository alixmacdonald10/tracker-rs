# tracker-rs

Find satellites in telescope images, name them from a catalogue and draw their orbits.

**Status:** the window opens a folder, groups the images, shows them beside a globe, finds the
streaks of a moving object, names it from a catalogue and fits an orbit of its own. See
[the plan](docs/plan.md). It is tried only on macOS.

## Use

Start the app and press **Open folder** (⌘O). It reads every `.fit`, `.fits` and `.fts` file in
the folder and its subfolders. It does not follow linked folders. Choose a group with ↑ and ↓,
and an image with ← and →.

Press **Analyse** (A) to find the streaks of a group. The app measures its first, middle and last
image. Each of those then shows the box of the model with its confidence, and the measured streak.

The app then looks for the streaks in the [catalogue](#catalogue) records of that day. The list
under the picture holds the objects within a degree of the streaks. The **match** is the nearest
one that is within the limits of position and motion. With no match, the object is unknown. For a
match, the globe shows its catalogue orbit, and every image of the group shows where the
catalogue puts it at the start and the end of the exposure.

The app also fits a circular orbit to the streaks, with or without a match. The globe draws it as
a dashed line, over the solid catalogue orbit. Under the globe are the distance from the
telescope with a plus or minus, and the tilt. On made-up round orbits, twice the plus or minus
holds the true distance about 95 times in 100 when each end of a streak is off on its own by the
expected amount. It holds it less often when the errors are larger, or when both ends are off
the same way. With both orbits, the time bar says how far apart they
look from the telescope. With neither, the globe shows a made-up sample orbit.

On the globe, drag to turn and scroll to zoom. The slider moves the time up to 24 hours each way
from the start of the chosen group.

| Key | Action |
|-----|--------|
| `a` | Analyse the group |
| `d` | Download the catalogue records that the group needs |
| `b`, `s` and `c` | Show or hide the box, the streak or the catalogue position |
| Space | Play or pause |
| `,` and `.` | Back or on by 10 minutes |
| `0` | Back to the time of the images |
| Shift with an arrow | Turn the globe |
| `=` and `-` | Zoom in or out |

## What the images must have

- Sky coordinates in the FITS header (a plate solution with a `CD` matrix).
- A telescope that follows the stars, so that the object leaves a streak.
- One moving object in each group.
- A high orbit.

## The model and the settings

The analysis needs the streak model, an ONNX file that is not part of this repository
([why](docs/adr/0002-the-thesis-model-finds-streaks.md)). Without it the app shows the images
and says that it cannot analyse them.

The settings are optional. Put a `tracker.toml` in the folder that you run the app from:

```toml
# The least confidence of a box, above 0 and no more than 1.
confidence = 0.3
# The model file. A relative path starts at the folder of this file.
model = "../tracker-data/model/thesis-streak.onnx"
# The folder of the catalogue records. A relative path starts at the folder of this file.
catalogue = "../tracker-data/catalogue"
# How far a match can be from the streaks, in arcminutes: above 0 and no more than 60.
match_arcmin = 5.0
# How much the motion of a match can differ, in percent: above 0 and no more than 100.
match_percent = 10.0
# The app warns when the catalogue orbit of a match is more stretched than this (its
# eccentricity), because our orbit is a circle: above 0 and no more than 1.
eccentricity = 0.01
```

## Commands

```bash
cargo test                        # tests that need no images
cargo test -- --include-ignored   # also the tests that use local images
cargo run -p tracker-app
```

## Local images

The images are not part of this repository. Tests read them from `../tracker-data/images`, with
one group in each subfolder. To use a different folder, set `TRACKER_IMAGES`.

The catalogue test needs the [records](#catalogue) of the days of your images. Download them in
the app first. It looks for them in `../tracker-data/catalogue`, or in `TRACKER_CATALOGUE`.

The local tests compare each image with answers from astropy. Write them before the first run, and
again when the images change. This needs [uv](https://docs.astral.sh/uv/).

```bash
uv run --locked --script tools/reference.py ../tracker-data/images ../tracker-data/reference
```

The local streak test also needs the model (`TRACKER_MODEL`) and the answers of the Python
prototype, which is not part of this repository:

```bash
uv run --locked --script tools/streak_reference.py ../tracker-data/prototype/orbit_probe.py \
    ../tracker-data/images ../tracker-data/reference
```

The answers come from the real images, so they stay outside this repository. To use a different
folder for them, set `TRACKER_REFERENCE`.

## Catalogue

The app needs a [Space-Track](https://www.space-track.org) account to download records. It reads
the login from `SPACETRACK_USER` and `SPACETRACK_PASSWORD`, so set them in the terminal that
starts the app. In zsh, typing them this way keeps the password out of your shell history:

```bash
read -r "SPACETRACK_USER?User: " && read -rs "SPACETRACK_PASSWORD?Password: "
export SPACETRACK_USER SPACETRACK_PASSWORD
cargo run -p tracker-app
```

When a group has no records for its day, **Download catalogue** gets the elements from 5 days
before to 5 days after, of each object that turns less than four times a day. The app saves them
in one file for each day and does not ask for them again. To get them again, delete the file.
Space-Track limits how often you can ask, and its terms can forbid sharing what you download, so
keep the files out of this repository.

## Licence

MIT or Apache-2.0, at your choice. The coastlines are from
[Natural Earth](https://www.naturalearthdata.com), which is in the public domain.
