# tracker-rs

Find satellites in telescope images, name them from a catalogue and draw their orbits.

**Status:** the workspace is empty. See [the plan](docs/plan.md).

## Commands

```bash
cargo test                        # tests that need no images
cargo test -- --include-ignored   # also the tests that use local images
cargo run -p tracker-app
```

## Local images

The images are not part of this repository. Tests read them from `../tracker-data/images`.
To use a different folder, set `TRACKER_IMAGES`.

## Catalogue

The app needs a [Space-Track](https://www.space-track.org) account. It reads the login from
`SPACETRACK_USER` and `SPACETRACK_PASSWORD`. Do not commit them.

## Licence

MIT or Apache-2.0, at your choice.
