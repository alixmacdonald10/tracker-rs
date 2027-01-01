# tracker-rs

A desktop app that finds satellites in telescope images, names them from a catalogue and works
out their orbits. It shows a trained YOLOv7 streak detector at work.

![The window: an image with its measured streak, the matching catalogue object, and two orbits on a globe](docs/screenshots/match.png)

*Made-up images and a made-up catalogue, read by the real model. The numbers are not results.*

## What it does

A satellite that crosses the view of a telescope leaves a short line on the image: a **streak**.
Give the app a folder of images. For three or more images of one object, it:

1. finds the streak in three of them: the first, the middle and the last,
2. measures where each streak starts and ends on the sky,
3. looks in the Space-Track catalogue for an object that was there and moved that way,
4. fits a circular orbit of its own to the streaks,
5. slides out a globe with both orbits. You can turn it, and move through time with a slider.

```mermaid
flowchart LR
    A["Folder of images"] --> B["Groups of images<br/>of one object"]
    B --> C["Streaks"]
    C --> D["Catalogue match"]
    C --> E["Fitted orbit"]
    D --> F["Globe"]
    E --> F
```

## Before you try it

- **macOS.** CI tests the code on Linux and builds the app on macOS. The window has never run on
  Linux.
- **Rust 1.101 or later.**
- **The streak model.** It is not in this repository
  ([why](docs/adr/0002-the-thesis-model-finds-streaks.md)). Without it, the app opens and shows
  images but cannot analyse them.
- **Your own images.** They need sky coordinates in the header, a telescope that follows the
  stars, one moving object in each group, and an object in a high orbit. See
  [which images work](docs/usage.md#which-images-work).
- **A [Space-Track](https://www.space-track.org) account**, to name objects.

## Quick start

```bash
git clone https://github.com/alixmacdonald10/tracker-rs
cd tracker-rs
cargo run -p tracker-app
```

The first build takes a few minutes. Before you analyse,
[put the model in place](docs/usage.md#put-the-model-in-place). Then press **Open folder** (⌘O), choose a group and press **Analyse** (A).

## Documentation

- [User guide](docs/usage.md): set up the model and the login, use the window, and what each
  message means.
- [How it works](docs/how-it-works.md): from pixels to orbit.
- [Glossary](GLOSSARY.md): the words that this project uses.
- [Completed plans](docs/completed-plans/) and [decisions](docs/adr/).

## Licence

MIT or Apache-2.0, at your choice. The coastlines are from
[Natural Earth](https://www.naturalearthdata.com), which is in the public domain.
