# tracker-rs

Find satellites in telescope images, name them from a catalogue and draw their orbits.

**Status:** the window opens a folder, groups the images, shows them beside a globe and finds
the streaks of a moving object. It does not name the object or fit an orbit yet, so the orbit on
the globe is a made-up sample. See [the plan](docs/plan.md). It is built and tried only on macOS.

## Use

Start the app and press **Open folder** (⌘O). It reads every `.fit`, `.fits` and `.fts` file in
the folder and its subfolders. It does not follow linked folders. Choose a group with ↑ and ↓,
and an image with ← and →.

Press **Analyse** (A) to find the streaks of a group. Each image then shows the box of the model
with its confidence, and the measured streak.

On the globe, drag to turn and scroll to zoom. The slider moves the time up to 24 hours each way
from the start of the chosen group.

| Key | Action |
|-----|--------|
| `a` | Analyse the group |
| `b` and `s` | Show or hide the box, or the streak |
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

The app needs a [Space-Track](https://www.space-track.org) account. It reads the login from
`SPACETRACK_USER` and `SPACETRACK_PASSWORD`. Do not commit them.

## Licence

MIT or Apache-2.0, at your choice. The coastlines are from
[Natural Earth](https://www.naturalearthdata.com), which is in the public domain.
