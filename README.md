# tracker-rs

Find satellites in telescope images, name them from a catalogue and draw their orbits.

**Status:** `tracker-image` reads FITS images. There is no window yet. See [the plan](docs/plan.md).

## Commands

```bash
cargo test                        # tests that need no images
cargo test -- --include-ignored   # also the tests that use local images
cargo run -p tracker-app
```

## Local images

The images are not part of this repository. Tests read them from `../tracker-data/images`.
To use a different folder, set `TRACKER_IMAGES`.

The local tests compare each image with answers from astropy. Write them before the first run, and
again when the images change. This needs [uv](https://docs.astral.sh/uv/).

```bash
uv run --locked --script tools/reference.py ../tracker-data/images ../tracker-data/reference
```

The answers come from the real images, so they stay outside this repository. To use a different
folder for them, set `TRACKER_REFERENCE`.

## Catalogue

The app needs a [Space-Track](https://www.space-track.org) account. It reads the login from
`SPACETRACK_USER` and `SPACETRACK_PASSWORD`. Do not commit them.

## Licence

MIT or Apache-2.0, at your choice.
